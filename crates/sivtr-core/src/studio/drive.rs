//! Drive operations: per-session replication policy, policy-aware sync,
//! retention/offload, remote version history, and protected garbage
//! collection.
//!
//! # Wiring
//!
//! `studio::execute` routes `drive_*` requests here. All side-effecting
//! operations share [`policy::effective`] as their single decision point:
//! upload, automatic sync, attachment stripping, retention, and offload read
//! the same effective policy.
//!
//! [`execute`] resolves `cloud.toml` and the library key for a `file://`
//! remote. Adapters that own an S3-compatible backend should call
//! [`execute_with_env`] with a [`DriveEnv`], so core never grows a dependency
//! on the cloud transport crate.
//!
//! # Requests
//!
//! ```json
//! {"op":"drive_policy","session":"<canonical-id>|provider/native-id"}
//! {"op":"drive_policy_set","session":"...","expected":0,
//!  "policy":{"sync":"encrypted-cloud","placement":"evictable",
//!            "auto_sync":true,"retention":"days:30","versioning":true,
//!            "attachments":"strip"}}
//! {"op":"drive_policies","limit":100}
//! {"op":"drive_status","session":"..."}          // filter optional
//! {"op":"drive_push","mode":"auto|all"}
//! {"op":"drive_pull","mode":"auto|all","sessions":["..."]}
//! {"op":"drive_retention","apply":false,"days":30}
//! {"op":"drive_offload","session":"..."}
//! {"op":"drive_restore","session":"..."}
//! {"op":"drive_versions","session":"..."}
//! {"op":"drive_restore_version","session":"...","version":"<hash>","expected":"<hash|0>"}
//! {"op":"drive_gc","grace_hours":24,"apply":false}
//! ```
//!
//! `drive_retention` and `drive_gc` default to a dry run. Policy writes use
//! compare-and-swap on `expected` (0 creates); a stale revision fails with the
//! current revision in the error. Version restores use the head returned by
//! `drive_versions` as `expected` and materialize a new branch instead of
//! overwriting the current session.
//!
//! # User-facing choices
//!
//! | choice | policy |
//! | --- | --- |
//! | local-only | `sync: local-only` (never uploads) |
//! | sync | `sync: encrypted-cloud`, `placement: keep` to prevent offload |
//! | cloud | `sync: encrypted-cloud`, `placement: evictable`, optional `retention: days:<n>` |
//! | offline pin | `placement: pinned` (never offloaded) |
//!
//! Attachments are a privacy floor: an account-level `strip` always wins over
//! a session-level `include`. Under `strip`, an attachment-free text session
//! may be offloaded after the cloud copy verifies; any local attachment
//! reference (including zero-byte or dangling payloads) stays local.
//!
//! # Failure semantics
//!
//! - Unknown `op`, unknown fields, and invalid enum values fail with the
//!   operation name and the accepted forms.
//! - `drive_policy_set` fails on a stale `expected` and reports the current
//!   revision; the row is not modified.
//! - Cloud operations fail when `cloud.toml` is missing or the remote is not a
//!   `file://` path for [`execute`]; callers can inject a backend instead.
//! - `drive_pull` reports conflicts in `pull.conflicts` and never replaces
//!   diverged local content.
//! - `drive_restore_version` fails when `expected` no longer matches the head
//!   and reports the current head.
//! - `drive_retention` / `drive_offload` refuse local-only, pinned,
//!   non-evictable, `retention: forever`, attachment-bearing stripped,
//!   unuploaded, or unverifiable copies.
//! - `drive_gc` aborts when a published version object is unreadable instead
//!   of deleting chunks an old version may need.
//!
//! # Known limits
//!
//! - Switching an already-synced session to `local-only` stops future uploads
//!   but does not remove the existing remote copy; status reports both facts.
//! - `execute` can build a `file://` backend only. S3-compatible remotes need
//!   an adapter that calls [`execute_with_env`].
//! - `team:<id>` is stored and treated as encrypted-cloud upload; team
//!   capability publication stays with the share flow.
//! - Tag/workspace policy layers are not resolved yet; only session overrides
//!   and account defaults participate.
//! - `retention: forever` blocks explicit offload, retention day overrides,
//!   reclaim, and prune in addition to protecting published GC versions.
//! - Library rekey does not rewrite published version objects, so an old
//!   version may need to be re-published after a rekey.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};

pub mod history;
pub mod policy;
pub mod syncops;

use super::{parse_fields, split_request};
use crate::cloud::{self, CloudBackend, CloudSettings, LocalDirBackend};
use policy::{AccountPolicy, Attachments, Target};

/// Backend, key, and account context for one drive request.
///
/// Fields are public so the cloud adapter can construct it without another
/// intermediate type; core never builds an S3 backend itself.
pub struct DriveEnv<'a> {
    pub backend: &'a dyn CloudBackend,
    pub key: [u8; 32],
    pub device_id: String,
    pub remote: String,
    /// Account default; the attachment `strip` value is a privacy floor.
    pub account_attachments: Attachments,
    /// Sessions hydrated from an incoming capability. They are never pushed
    /// back to the library remote.
    pub excluded_sessions: BTreeSet<(String, String)>,
}

struct ResolvedEnv {
    backend: Box<dyn CloudBackend>,
    key: [u8; 32],
    device_id: String,
    remote: String,
    excluded_sessions: BTreeSet<(String, String)>,
}

impl ResolvedEnv {
    fn from_settings(settings: CloudSettings) -> Result<Self> {
        let path = settings.remote.strip_prefix("file://").with_context(|| {
            "studio drive `execute` only builds a file:// backend; call \
             `execute_with_env` from the cloud adapter for other remotes"
        })?;
        anyhow::ensure!(!path.is_empty(), "cloud remote `file://` has no path");
        Ok(Self {
            backend: Box::new(LocalDirBackend::new(PathBuf::from(path))),
            key: cloud::load_library_key(&settings.key_file)?,
            device_id: cloud::device_id()?,
            remote: settings.remote,
            excluded_sessions: crate::share::attached::load_sessions()?,
        })
    }

    fn env<'a>(&'a self, account_attachments: Attachments) -> DriveEnv<'a> {
        DriveEnv {
            backend: self.backend.as_ref(),
            key: self.key,
            device_id: self.device_id.clone(),
            remote: self.remote.clone(),
            account_attachments,
            excluded_sessions: self.excluded_sessions.clone(),
        }
    }
}

fn settings_account(settings: Option<&CloudSettings>) -> AccountPolicy {
    AccountPolicy::from_include_attachments(
        settings.is_none_or(|settings| settings.include_attachments),
    )
}

/// Entry point wired by `studio::execute`.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let request = parse_request(request)?;
    let settings = cloud::load_settings()?;
    let account = settings_account(settings.as_ref());
    if request.needs_cloud() {
        let settings = settings.context(
            "cloud sync is not initialized; run `sivtr sync init` or call \
             `execute_with_env` with a backend",
        )?;
        let resolved = ResolvedEnv::from_settings(settings)?;
        dispatch(
            conn,
            Some(&resolved.env(account.attachments)),
            account,
            request,
        )
    } else if matches!(&request, Request::Status(_)) {
        match settings {
            Some(settings) => {
                let resolved = ResolvedEnv::from_settings(settings)?;
                dispatch(
                    conn,
                    Some(&resolved.env(account.attachments)),
                    account,
                    request,
                )
            }
            None => dispatch(conn, None, account, request),
        }
    } else {
        dispatch(conn, None, account, request)
    }
}

/// Entry point for adapters that own the cloud backend (including tests).
pub fn execute_with_env(conn: &Connection, env: &DriveEnv<'_>, request: Value) -> Result<Value> {
    let request = parse_request(request)?;
    let account = AccountPolicy {
        attachments: env.account_attachments,
    };
    dispatch(conn, Some(env), account, request)
}

fn dispatch(
    conn: &Connection,
    env: Option<&DriveEnv<'_>>,
    account: AccountPolicy,
    request: Request,
) -> Result<Value> {
    match request {
        Request::Policy(request) => handle_policy(conn, account, request),
        Request::PolicySet(request) => handle_policy_set(conn, account, request),
        Request::Policies(request) => handle_policies(conn, account, request),
        Request::Status(request) => handle_status(conn, env, account, request),
        Request::Push(request) => {
            let env = require_env(env, "drive_push")?;
            let view = syncops::push(conn, env, request.mode)?;
            to_value(&view)
        }
        Request::Pull(request) => {
            let env = require_env(env, "drive_pull")?;
            let view = syncops::pull(conn, env, request.mode, request.sessions.as_deref())?;
            to_value(&view)
        }
        Request::Retention(request) => {
            let env = require_env(env, "drive_retention")?;
            if let Some(days) = request.days {
                anyhow::ensure!(days > 0, "retention days must be positive");
            }
            let view = syncops::retention(conn, env, request.days, request.apply.unwrap_or(false))?;
            to_value(&view)
        }
        Request::Offload(request) => {
            let env = require_env(env, "drive_offload")?;
            let target = policy::resolve(conn, &request.session)?;
            let view = syncops::offload(conn, env, &target)?;
            to_value(&view)
        }
        Request::Restore(request) => {
            let env = require_env(env, "drive_restore")?;
            let target = policy::resolve(conn, &request.session)?;
            let view = syncops::restore(conn, env, &target)?;
            to_value(&view)
        }
        Request::Versions(request) => {
            let env = require_env(env, "drive_versions")?;
            let target = syncops::resolve_for_remote(conn, env, &request.session)?;
            let view = history::versions(conn, env.backend, &env.key, &target)?;
            to_value(&view)
        }
        Request::RestoreVersion(request) => {
            let env = require_env(env, "drive_restore_version")?;
            let target = syncops::resolve_for_remote(conn, env, &request.session)?;
            let branch = history::restore_branch(
                conn,
                env.backend,
                &env.key,
                &target,
                &request.version,
                &request.expected,
            )?;
            to_value(&branch)
        }
        Request::Gc(request) => {
            let env = require_env(env, "drive_gc")?;
            let report = syncops::gc(
                env,
                request.grace_hours.unwrap_or(24),
                request.apply.unwrap_or(false),
            )?;
            to_value(&report)
        }
    }
}

fn require_env<'a, 'b>(env: Option<&'a DriveEnv<'b>>, op: &str) -> Result<&'a DriveEnv<'b>> {
    env.with_context(|| format!("`{op}` requires a cloud backend"))
}

fn to_value<T: serde::Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).context("failed to serialize the drive response")
}

fn handle_policy(
    conn: &Connection,
    account: AccountPolicy,
    request: PolicyRequest,
) -> Result<Value> {
    policy::ensure_schema(conn)?;
    let target = policy::resolve(conn, &request.session)?;
    let (stored, effective) = policy::effective(conn, &target.canonical_id, account)?;
    Ok(json!({
        "canonical_id": target.canonical_id,
        "provider": target.provider,
        "session_id": target.session_id,
        "local": target.local,
        "offloaded": target.offloaded,
        "stored": stored.as_ref().map(|stored| &stored.fields),
        "revision": stored.as_ref().map_or(0, |stored| stored.revision),
        "policy": effective,
    }))
}

fn handle_policy_set(
    conn: &Connection,
    account: AccountPolicy,
    request: PolicySetRequest,
) -> Result<Value> {
    policy::ensure_schema(conn)?;
    let target = policy::resolve(conn, &request.session)?;
    let stored = policy::save(conn, &target, request.policy, request.expected)?;
    let (_, effective) = policy::effective(conn, &target.canonical_id, account)?;
    Ok(json!({
        "canonical_id": target.canonical_id,
        "provider": target.provider,
        "session_id": target.session_id,
        "stored": stored.fields,
        "revision": stored.revision,
        "policy": effective,
    }))
}

fn handle_policies(
    conn: &Connection,
    account: AccountPolicy,
    request: PoliciesRequest,
) -> Result<Value> {
    policy::ensure_schema(conn)?;
    let limit = request.limit.unwrap_or(100);
    anyhow::ensure!(limit > 0, "policy limit must be positive");
    let limit = limit.min(1000);
    let mut policies = Vec::new();
    for stored in policy::list_stored(conn, limit)? {
        let effective = policy::resolve_stored(Some(&stored), account);
        policies.push(json!({
            "canonical_id": stored.canonical_id,
            "provider": stored.provider,
            "session_id": stored.session_id,
            "stored": stored.fields,
            "revision": stored.revision,
            "policy": effective,
        }));
    }
    Ok(json!({ "policies": policies }))
}

fn handle_status(
    conn: &Connection,
    env: Option<&DriveEnv<'_>>,
    account: AccountPolicy,
    request: StatusRequest,
) -> Result<Value> {
    let filter: Option<Target> = match request.session.as_deref() {
        Some(reference) => Some(match env {
            Some(env) => syncops::resolve_for_remote(conn, env, reference)?,
            None => policy::resolve(conn, reference)?,
        }),
        None => None,
    };
    let report = syncops::status(conn, env, account, filter.as_ref())?;
    to_value(&report)
}

fn parse_request(value: Value) -> Result<Request> {
    let (op, fields) = split_request(value)?;
    Ok(match op.as_str() {
        "drive_policy" => Request::Policy(parse_fields(fields, &op)?),
        "drive_policy_set" => Request::PolicySet(parse_fields(fields, &op)?),
        "drive_policies" => Request::Policies(parse_fields(fields, &op)?),
        "drive_status" => Request::Status(parse_fields(fields, &op)?),
        "drive_push" => Request::Push(parse_fields(fields, &op)?),
        "drive_pull" => Request::Pull(parse_fields(fields, &op)?),
        "drive_retention" => Request::Retention(parse_fields(fields, &op)?),
        "drive_offload" => Request::Offload(parse_fields(fields, &op)?),
        "drive_restore" => Request::Restore(parse_fields(fields, &op)?),
        "drive_versions" => Request::Versions(parse_fields(fields, &op)?),
        "drive_restore_version" => Request::RestoreVersion(parse_fields(fields, &op)?),
        "drive_gc" => Request::Gc(parse_fields(fields, &op)?),
        other => bail!(
            "unknown drive operation `{other}`; expected drive_policy, drive_policy_set, \
             drive_policies, drive_status, drive_push, drive_pull, drive_retention, \
             drive_offload, drive_restore, drive_versions, drive_restore_version, or drive_gc"
        ),
    })
}

enum Request {
    Policy(PolicyRequest),
    PolicySet(PolicySetRequest),
    Policies(PoliciesRequest),
    Status(StatusRequest),
    Push(PushRequest),
    Pull(PullRequest),
    Retention(RetentionRequest),
    Offload(SessionRequest),
    Restore(SessionRequest),
    Versions(SessionRequest),
    RestoreVersion(RestoreVersionRequest),
    Gc(GcRequest),
}

impl Request {
    fn needs_cloud(&self) -> bool {
        !matches!(
            self,
            Self::Policy(_) | Self::PolicySet(_) | Self::Policies(_) | Self::Status(_)
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyRequest {
    session: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicySetRequest {
    session: String,
    expected: u64,
    policy: policy::PolicyFields,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PoliciesRequest {
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusRequest {
    #[serde(default)]
    session: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PushRequest {
    #[serde(default)]
    mode: syncops::PushMode,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PullRequest {
    #[serde(default)]
    mode: syncops::PushMode,
    #[serde(default)]
    sessions: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetentionRequest {
    #[serde(default)]
    apply: Option<bool>,
    #[serde(default)]
    days: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionRequest {
    session: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreVersionRequest {
    session: String,
    version: String,
    expected: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GcRequest {
    #[serde(default)]
    grace_hours: Option<u64>,
    #[serde(default)]
    apply: Option<bool>,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use anyhow::Result;
    use rusqlite::Connection;
    use serde_json::{json, Value};

    use crate::archive::schema::init_schema;
    use crate::archive::store::SessionUpsert;
    use crate::cloud::{self, CloudBackend, CloudObject, SessionEntry};
    use crate::record::{global_session_id_for, MessageRole};
    use crate::test_fixtures::terminal_record;

    use super::policy::{Attachments, Placement, Retention, SyncMode};
    use super::{execute_with_env, DriveEnv};

    struct MemoryBackend {
        objects: std::sync::Mutex<BTreeMap<String, Vec<u8>>>,
    }

    impl MemoryBackend {
        fn new() -> Self {
            Self {
                objects: std::sync::Mutex::new(BTreeMap::new()),
            }
        }
    }

    impl CloudBackend for MemoryBackend {
        fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
            self.objects
                .lock()
                .expect("mutex poisoned")
                .insert(key.to_string(), bytes.to_vec());
            Ok(())
        }

        fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
            let mut objects = self.objects.lock().expect("mutex poisoned");
            if objects.contains_key(key) {
                return Ok(false);
            }
            objects.insert(key.to_string(), bytes.to_vec());
            Ok(true)
        }

        fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
            Ok(self
                .objects
                .lock()
                .expect("mutex poisoned")
                .get(key)
                .cloned())
        }

        fn delete(&self, key: &str) -> Result<()> {
            self.objects.lock().expect("mutex poisoned").remove(key);
            Ok(())
        }

        fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
            Ok(self
                .objects
                .lock()
                .expect("mutex poisoned")
                .iter()
                .filter(|(key, _)| key.starts_with(prefix))
                .map(|(key, bytes)| CloudObject {
                    key: key.clone(),
                    modified: None,
                    size: bytes.len() as u64,
                })
                .collect())
        }
    }

    const KEY: [u8; 32] = [41_u8; 32];

    fn seed_session(conn: &Connection, session_id: &str, payload: &str) {
        let records = vec![terminal_record(session_id, 1, session_id, payload)];
        crate::archive::store::upsert_session(
            conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new(&format!("memory://{session_id}")),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 1),
                fingerprint: 1,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("seed session");
    }

    fn seed_attachment_session(conn: &Connection, session_id: &str, bytes: &[u8]) {
        let id = crate::session::SessionId::new(session_id).expect("session id");
        let hash = crate::session::attachment_hash(bytes);
        let mut session = crate::session::Session::from_events(
            id.clone(),
            "claude",
            vec![
                crate::session::SessionEvent::Message {
                    role: MessageRole::User,
                    text: "attachment".into(),
                    at: None,
                },
                crate::session::SessionEvent::Attachment {
                    media_type: "image/png".into(),
                    name: Some("drive.png".into()),
                    at: None,
                    hash: hash.clone(),
                    bytes: bytes.len() as u64,
                },
            ],
        );
        session.attachments.insert(hash, bytes.to_vec());
        crate::archive::session_store::ingest(
            conn,
            &session,
            Some(&crate::session::NativeLink {
                session_id: id,
                provider: "claude".into(),
                native_id: session_id.into(),
                path: None,
            }),
            crate::archive::SessionOrigin::Native,
        )
        .expect("seed attachment session");
    }

    fn env<'a>(backend: &'a MemoryBackend) -> DriveEnv<'a> {
        DriveEnv {
            backend,
            key: KEY,
            device_id: "device".to_string(),
            remote: String::new(),
            account_attachments: Attachments::Include,
            excluded_sessions: Default::default(),
        }
    }

    fn run(conn: &Connection, env: &DriveEnv<'_>, request: Value) -> Value {
        execute_with_env(conn, env, request).expect("drive request")
    }

    fn run_err(conn: &Connection, env: &DriveEnv<'_>, request: Value) -> String {
        format!(
            "{:#}",
            execute_with_env(conn, env, request).expect_err("drive request must fail")
        )
    }

    fn canonical(session_id: &str) -> String {
        global_session_id_for("terminal", session_id)
    }

    fn set_policy(
        conn: &Connection,
        env: &DriveEnv<'_>,
        session: &str,
        expected: u64,
        policy: Value,
    ) -> Value {
        run(
            conn,
            env,
            json!({"op":"drive_policy_set","session":session,"expected":expected,"policy":policy}),
        )
    }

    fn catalog_entry<'a>(catalog: &'a cloud::Catalog, session_id: &str) -> &'a SessionEntry {
        catalog
            .sessions
            .iter()
            .find(|entry| entry.session_id == session_id)
            .expect("catalog entry")
    }

    #[test]
    fn policy_set_uses_cas_and_resolves_by_canonical_id() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "policy", "policy payload");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        let canonical_id = canonical("policy");

        let created = set_policy(
            &conn,
            &env,
            "terminal/policy",
            0,
            json!({"sync":"local-only","placement":"pinned"}),
        );
        assert_eq!(created["revision"].as_u64(), Some(1));
        assert_eq!(
            created["canonical_id"].as_str(),
            Some(canonical_id.as_str())
        );

        let stale = run_err(
            &conn,
            &env,
            json!({"op":"drive_policy_set","session":"terminal/policy","expected":0,
                   "policy":{"auto_sync":false}}),
        );
        assert!(stale.contains("expected 0, current 1"), "{stale}");

        let read = run(
            &conn,
            &env,
            json!({"op":"drive_policy","session":canonical_id}),
        );
        assert_eq!(read["policy"]["sync"], "local-only");
        assert_eq!(read["policy"]["placement"], "pinned");
        assert_eq!(read["revision"].as_u64(), Some(1));
    }

    #[test]
    fn status_and_push_do_not_reuse_hash_cache_across_attachment_modes() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_attachment_session(&conn, "mode", b"mode attachment bytes");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "claude/mode",
            0,
            json!({"attachments":"strip"}),
        );
        let stripped = run(&conn, &env, json!({"op":"drive_push"}));
        assert_eq!(stripped["push"]["sessions_written"].as_u64(), Some(1));
        let catalog = cloud::read_catalog(&backend, &KEY).expect("catalog");
        assert!(catalog_entry(&catalog, "mode").attachments.is_empty());
        let synced = run(
            &conn,
            &env,
            json!({"op":"drive_status","session":"claude/mode"}),
        );
        assert_eq!(synced["sessions"][0]["state"], "synced");

        set_policy(
            &conn,
            &env,
            "claude/mode",
            1,
            json!({"attachments":"include"}),
        );
        let changed = run(
            &conn,
            &env,
            json!({"op":"drive_status","session":"claude/mode"}),
        );
        assert_eq!(
            changed["sessions"][0]["state"], "local_changes",
            "strip-mode cached hash must not make include-mode status look synced"
        );
        let included = run(&conn, &env, json!({"op":"drive_push"}));
        assert_eq!(included["push"]["sessions_written"].as_u64(), Some(1));
        let catalog = cloud::read_catalog(&backend, &KEY).expect("catalog");
        assert!(!catalog_entry(&catalog, "mode").attachments.is_empty());
        let synced = run(
            &conn,
            &env,
            json!({"op":"drive_status","session":"claude/mode"}),
        );
        assert_eq!(synced["sessions"][0]["state"], "synced");
    }

    #[test]
    fn restore_and_pull_keep_tombstone_and_head_when_conflicted() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "victim", "victim payload");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        run(&conn, &env, json!({"op":"drive_push"}));
        let canonical_id = canonical("victim");
        let remote_hash = catalog_entry(
            &cloud::read_catalog(&backend, &KEY).expect("catalog"),
            "victim",
        )
        .content_hash
        .clone();
        run(
            &conn,
            &env,
            json!({"op":"drive_offload","session":"terminal/victim"}),
        );
        assert!(
            crate::archive::store::is_offloaded(&conn, "terminal", "victim").expect("tombstone")
        );

        let records = vec![terminal_record(
            "intruder",
            1,
            "intruder",
            "colliding payload",
        )];
        crate::archive::store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "intruder",
                source_path: Path::new("memory://victim"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 1),
                fingerprint: 1,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("seed path collider");
        let sentinel = "c".repeat(64);
        super::policy::set_head(&conn, &canonical_id, &sentinel).expect("sentinel head");

        let restore_error = run_err(
            &conn,
            &env,
            json!({"op":"drive_restore","session":"terminal/victim"}),
        );
        assert!(restore_error.contains("not restored"), "{restore_error}");
        assert!(
            crate::archive::store::is_offloaded(&conn, "terminal", "victim").expect("tombstone")
        );
        assert!(
            crate::archive::store::session_row_by_key(&conn, "terminal", "victim")
                .expect("row")
                .is_none()
        );
        assert_eq!(
            super::policy::head(&conn, &canonical_id)
                .expect("head")
                .map(|(hash, _)| hash),
            Some(sentinel.clone())
        );

        let pulled = run(
            &conn,
            &env,
            json!({"op":"drive_pull","mode":"all","sessions":["terminal/victim"]}),
        );
        assert_eq!(
            pulled["pull"]["conflicts"]
                .as_array()
                .expect("conflicts")
                .len(),
            1
        );
        assert!(pulled["restored_offloaded"]
            .as_array()
            .expect("restored")
            .is_empty());
        assert!(
            crate::archive::store::is_offloaded(&conn, "terminal", "victim").expect("tombstone")
        );
        assert_eq!(
            super::policy::head(&conn, &canonical_id)
                .expect("head")
                .map(|(hash, _)| hash),
            Some(sentinel.clone())
        );

        conn.execute(
            "UPDATE sessions SET source_path = 'memory://intruder'
             WHERE id IN (SELECT id FROM sessions_native
                          WHERE provider = 'terminal' AND session_id = 'intruder')",
            [],
        )
        .expect("move collider out of the way");
        let restored = run(
            &conn,
            &env,
            json!({"op":"drive_restore","session":"terminal/victim"}),
        );
        assert_eq!(restored["report"]["sessions_added"].as_u64(), Some(1));
        assert!(
            !crate::archive::store::is_offloaded(&conn, "terminal", "victim").expect("tombstone")
        );
        assert!(
            crate::archive::store::session_row_by_key(&conn, "terminal", "victim")
                .expect("row")
                .is_some()
        );
        assert_eq!(restored["head"], json!(remote_hash));

        run(
            &conn,
            &env,
            json!({"op":"drive_offload","session":"terminal/victim"}),
        );
        assert!(
            crate::archive::store::is_offloaded(&conn, "terminal", "victim").expect("tombstone")
        );
        super::policy::set_head(&conn, &canonical_id, &sentinel).expect("sentinel head");
        let pulled = run(
            &conn,
            &env,
            json!({"op":"drive_pull","mode":"all","sessions":["terminal/victim"]}),
        );
        assert!(pulled["pull"]["conflicts"]
            .as_array()
            .expect("conflicts")
            .is_empty());
        assert_eq!(pulled["pull"]["sessions_added"].as_u64(), Some(1));
        assert_eq!(pulled["restored_offloaded"], json!([canonical_id.clone()]));
        assert!(
            !crate::archive::store::is_offloaded(&conn, "terminal", "victim").expect("tombstone")
        );
        assert_eq!(
            super::policy::head(&conn, &canonical_id)
                .expect("head")
                .map(|(hash, _)| hash),
            Some(remote_hash)
        );
    }

    #[test]
    fn push_skips_local_only_and_strips_attachments() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "local", "local payload");
        seed_session(&conn, "cloud", "cloud payload");
        seed_attachment_session(&conn, "stripped", b"private image bytes");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "terminal/local",
            0,
            json!({"sync":"local-only"}),
        );
        set_policy(
            &conn,
            &env,
            "claude/stripped",
            0,
            json!({"attachments":"strip"}),
        );

        let pushed = run(&conn, &env, json!({"op":"drive_push"}));
        let catalog = cloud::read_catalog(&backend, &KEY).expect("catalog");
        assert!(catalog_entry(&catalog, "cloud").attachments.is_empty());
        assert!(catalog_entry(&catalog, "stripped").attachments.is_empty());
        assert!(
            !catalog
                .sessions
                .iter()
                .any(|entry| entry.session_id == "local"),
            "local-only session must not be uploaded"
        );
        let skipped = pushed["skipped"].as_array().expect("skipped list");
        assert!(skipped.iter().any(|item| item["reason"] == "local-only"));

        let local = crate::archive::store::session_row_by_key(&conn, "claude", "stripped")
            .expect("session row")
            .expect("stripped session");
        assert!(
            crate::archive::session_log::session_attachment_bytes(&conn, local.row_id)
                .expect("attachments")
                > 0
        );
        assert_eq!(
            crate::archive::session_log::session_attachment_bytes(&conn, local.row_id)
                .expect("attachments"),
            b"private image bytes".len() as u64
        );
    }

    #[test]
    fn policy_strip_cannot_offload_away_local_attachments() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_attachment_session(&conn, "stripped", b"private image bytes");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "claude/stripped",
            0,
            json!({"placement":"evictable","attachments":"strip","retention":"days:1"}),
        );
        run(&conn, &env, json!({"op":"drive_push"}));
        let error = run_err(
            &conn,
            &env,
            json!({"op":"drive_offload","session":"claude/stripped"}),
        );
        assert!(error.contains("attachments"), "{error}");
        assert!(
            crate::archive::store::session_row_by_key(&conn, "claude", "stripped")
                .expect("session row")
                .is_some()
        );
    }

    #[test]
    fn push_does_not_resurrect_a_deleted_session() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "deleted", "first payload");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        run(&conn, &env, json!({"op":"drive_push"}));
        assert!(
            cloud::delete_remote_session(&conn, &backend, &KEY, "terminal", "deleted")
                .expect("delete")
        );

        seed_session(&conn, "deleted", "changed after delete");
        let pushed = run(&conn, &env, json!({"op":"drive_push"}));
        let catalog = cloud::read_catalog(&backend, &KEY).expect("catalog");
        assert!(catalog.sessions.is_empty());
        assert!(catalog
            .tombstones
            .iter()
            .any(|tombstone| tombstone.session_id == "deleted"));
        assert!(pushed["skipped"]
            .as_array()
            .expect("skipped")
            .iter()
            .any(|item| item["reason"] == "deleted in cloud"));
    }

    #[test]
    fn retention_forever_blocks_explicit_offload_and_day_overrides() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "forever", "forever payload");
        conn.execute(
            "UPDATE sessions SET ended_at = '2020-01-01T00:00:00Z' WHERE provider = 'terminal'",
            [],
        )
        .expect("age session");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "terminal/forever",
            0,
            json!({"placement":"evictable","retention":"forever"}),
        );
        run(&conn, &env, json!({"op":"drive_push"}));

        let error = run_err(
            &conn,
            &env,
            json!({"op":"drive_offload","session":"terminal/forever"}),
        );
        assert!(error.contains("forever"), "{error}");
        let dry = run(
            &conn,
            &env,
            json!({"op":"drive_retention","days":1,"apply":false}),
        );
        assert_eq!(dry["candidates"].as_u64(), Some(0), "{dry}");
        let applied = run(
            &conn,
            &env,
            json!({"op":"drive_retention","days":1,"apply":true}),
        );
        assert_eq!(applied["candidates"].as_u64(), Some(0), "{applied}");
        assert_eq!(applied["offloaded"].as_u64(), Some(0), "{applied}");
        assert!(
            crate::archive::store::session_row_by_key(&conn, "terminal", "forever")
                .expect("row")
                .is_some(),
            "retention forever must keep the local row"
        );
    }

    #[test]
    fn account_strip_allows_verified_text_offload_but_keeps_attachment_sessions() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "text-only", "text payload");
        seed_attachment_session(&conn, "image", b"private image bytes");
        let backend = MemoryBackend::new();
        let mut env = env(&backend);
        env.account_attachments = Attachments::Strip;
        let pushed = run(&conn, &env, json!({"op":"drive_push"}));
        assert_eq!(pushed["push"]["sessions_written"].as_u64(), Some(2));
        let catalog = cloud::read_catalog(&backend, &KEY).expect("catalog");
        assert!(catalog_entry(&catalog, "text-only").attachments.is_empty());
        assert!(catalog_entry(&catalog, "image").attachments.is_empty());

        let offloaded = run(
            &conn,
            &env,
            json!({"op":"drive_offload","session":"terminal/text-only"}),
        );
        assert_eq!(offloaded["already_offloaded"].as_bool(), Some(false));
        assert!(
            crate::archive::store::offloaded_session(&conn, "terminal", "text-only")
                .expect("tombstone")
                .is_some()
        );

        let error = run_err(
            &conn,
            &env,
            json!({"op":"drive_offload","session":"claude/image"}),
        );
        assert!(error.contains("attachments"), "{error}");
        assert!(
            crate::archive::store::session_row_by_key(&conn, "claude", "image")
                .expect("row")
                .is_some()
        );
    }

    #[test]
    fn zero_byte_and_dangling_attachment_references_block_offload_and_retention() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_attachment_session(&conn, "zero", b"");
        seed_session(&conn, "dangling", "dangling payload");
        let dangling_row: i64 = conn
            .query_row(
                "SELECT id FROM sessions_native WHERE provider = 'terminal' AND session_id = 'dangling'",
                [],
                |row| row.get(0),
            )
            .expect("dangling row");
        conn.execute(
            "INSERT INTO session_attachments (session_row, hash, seq, name, at)
             VALUES (?1, 'missingblobhash', 1, 'missing.png', NULL)",
            [dangling_row],
        )
        .expect("insert dangling attachment reference");
        conn.execute(
            "UPDATE sessions SET ended_at = '2020-01-01T00:00:00Z' WHERE provider = 'terminal'",
            [],
        )
        .expect("age session");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "claude/zero",
            0,
            json!({"placement":"evictable","attachments":"strip","retention":"days:1"}),
        );
        set_policy(
            &conn,
            &env,
            "terminal/dangling",
            0,
            json!({"placement":"evictable","attachments":"include","retention":"days:1"}),
        );
        run(&conn, &env, json!({"op":"drive_push"}));

        for session in ["claude/zero", "terminal/dangling"] {
            let error = run_err(&conn, &env, json!({"op":"drive_offload","session":session}));
            assert!(error.contains("attachment"), "{session}: {error}");
            let retention = run(&conn, &env, json!({"op":"drive_retention","apply":true}));
            assert_eq!(retention["offloaded"].as_u64(), Some(0), "{retention}");
        }
        assert!(
            crate::archive::store::session_row_by_key(&conn, "claude", "zero")
                .expect("row")
                .is_some()
        );
        assert!(
            crate::archive::store::session_row_by_key(&conn, "terminal", "dangling")
                .expect("row")
                .is_some()
        );
    }

    #[test]
    fn pinned_session_is_never_offloaded() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "pinned", "pinned payload");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "terminal/pinned",
            0,
            json!({"placement":"pinned","retention":"days:1"}),
        );
        run(&conn, &env, json!({"op":"drive_push"}));
        let error = run_err(
            &conn,
            &env,
            json!({"op":"drive_offload","session":"terminal/pinned"}),
        );
        assert!(error.contains("offline-pinned"), "{error}");
        assert!(
            crate::archive::store::session_row_by_key(&conn, "terminal", "pinned")
                .expect("row")
                .is_some()
        );
    }

    #[test]
    fn retention_dry_run_then_offload_and_restore() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "retained", "retained payload");
        conn.execute(
            "UPDATE sessions SET ended_at = '2020-01-01T00:00:00Z' WHERE provider = 'terminal'",
            [],
        )
        .expect("age session");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "terminal/retained",
            0,
            json!({"placement":"evictable","retention":"days:1"}),
        );
        let pushed = run(&conn, &env, json!({"op":"drive_push"}));
        assert_eq!(pushed["push"]["sessions_written"].as_u64(), Some(1));

        let dry = run(&conn, &env, json!({"op":"drive_retention"}));
        assert_eq!(dry["candidates"].as_u64(), Some(1));
        assert_eq!(dry["offloaded"].as_u64(), Some(0));
        assert!(
            crate::archive::store::session_row_by_key(&conn, "terminal", "retained")
                .expect("row")
                .is_some()
        );

        let applied = run(&conn, &env, json!({"op":"drive_retention","apply":true}));
        assert_eq!(applied["offloaded"].as_u64(), Some(1));
        assert!(
            crate::archive::store::is_offloaded(&conn, "terminal", "retained").expect("tombstone")
        );
        assert!(
            crate::archive::store::session_row_by_key(&conn, "terminal", "retained")
                .expect("row")
                .is_none()
        );

        let restored = run(
            &conn,
            &env,
            json!({"op":"drive_restore","session":"terminal/retained"}),
        );
        assert_eq!(restored["report"]["sessions_added"].as_u64(), Some(1));
        assert!(
            !crate::archive::store::is_offloaded(&conn, "terminal", "retained").expect("tombstone")
        );
    }

    #[test]
    fn concurrent_edit_cannot_overwrite_a_new_cloud_head() {
        let a = Connection::open_in_memory().expect("device a");
        let b = Connection::open_in_memory().expect("device b");
        init_schema(&a).expect("schema a");
        init_schema(&b).expect("schema b");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        seed_session(&a, "both", "base");
        run(&a, &env, json!({"op":"drive_push"}));
        run(&b, &env, json!({"op":"drive_pull"}));
        seed_session(&a, "both", "first writer");
        seed_session(&b, "both", "second writer");
        run(&a, &env, json!({"op":"drive_push"}));
        let before = cloud::read_catalog(&backend, &KEY).expect("first head");
        let result = run(&b, &env, json!({"op":"drive_push"}));
        assert_eq!(
            result["skipped"][0]["reason"],
            "unpublished local difference"
        );
        let after = cloud::read_catalog(&backend, &KEY).expect("current head");
        assert_eq!(
            catalog_entry(&before, "both").content_hash,
            catalog_entry(&after, "both").content_hash
        );
        let report = run(&b, &env, json!({"op":"drive_pull"}));
        assert_eq!(
            report["pull"]["conflicts"]
                .as_array()
                .expect("conflicts")
                .len(),
            1
        );
    }

    #[test]
    fn version_history_restores_a_new_branch_with_cas() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "branch", "version one");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "terminal/branch",
            0,
            json!({"versioning":true}),
        );
        let first = run(&conn, &env, json!({"op":"drive_push"}));
        assert_eq!(first["versions_published"].as_u64(), Some(1));

        seed_session(&conn, "branch", "version two");
        let second = run(&conn, &env, json!({"op":"drive_push"}));
        assert_eq!(second["versions_published"].as_u64(), Some(1));

        let canonical_id = canonical("branch");
        let versions = run(
            &conn,
            &env,
            json!({"op":"drive_versions","session":canonical_id}),
        );
        let listed = versions["versions"].as_array().expect("versions");
        assert_eq!(listed.len(), 2);
        let first_version = listed[0]["content_hash"]
            .as_str()
            .expect("first hash")
            .to_string();
        let second_version = listed[1]["content_hash"]
            .as_str()
            .expect("second hash")
            .to_string();
        let cas = versions["cas_head"].as_str().expect("cas head").to_string();
        assert_eq!(cas, second_version);

        let stale = run_err(
            &conn,
            &env,
            json!({"op":"drive_restore_version","session":canonical_id,
                   "version":first_version,"expected":"0"}),
        );
        assert!(stale.contains("version head changed"), "{stale}");

        let branch = run(
            &conn,
            &env,
            json!({"op":"drive_restore_version","session":canonical_id,
                   "version":first_version,"expected":cas}),
        );
        let branch_canonical = branch["canonical_id"].as_str().expect("branch id");
        assert_ne!(branch_canonical, canonical_id.as_str());
        assert_eq!(
            branch["parent_canonical_id"].as_str(),
            Some(canonical_id.as_str())
        );
        let records = crate::archive::store::load_records_by_key(
            &conn,
            "terminal",
            branch["session_id"].as_str().expect("branch session id"),
            crate::archive::store::BlobMode::Full,
        )
        .expect("records")
        .expect("branch records");
        let text = records
            .iter()
            .map(|record| record.combined_text())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("version one"));
        let original = crate::archive::store::session_row_by_key(&conn, "terminal", "branch")
            .expect("row")
            .expect("original row");
        assert_eq!(original.global_id, canonical_id);

        let branch_policy = run(
            &conn,
            &env,
            json!({"op":"drive_policy","session":branch_canonical}),
        );
        assert_eq!(branch_policy["policy"]["sync"], "local-only");
        assert_eq!(branch_policy["policy"]["versioning"].as_bool(), Some(false));
        assert_eq!(branch_policy["revision"].as_u64(), Some(1));
        assert!(
            branch_policy["stored"].get("versioning").is_none(),
            "restored branches must not inherit the parent's storage policy"
        );
        let pushed = run(&conn, &env, json!({"op":"drive_push","mode":"all"}));
        assert!(
            pushed["skipped"]
                .as_array()
                .expect("skipped")
                .iter()
                .any(|item| item["canonical_id"] == branch_canonical
                    && item["reason"] == "local-only")
        );
        let catalog = cloud::read_catalog(&backend, &KEY).expect("catalog");
        assert!(!catalog.sessions.iter().any(
            |entry| entry.session_id == branch["session_id"].as_str().expect("branch session")
        ));
    }

    #[test]
    fn restored_version_keeps_binary_attachments_and_ignores_stale_device_head() {
        let conn = Connection::open_in_memory().expect("archive");
        init_schema(&conn).expect("schema");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        seed_attachment_session(&conn, "images", b"original image");
        set_policy(&conn, &env, "claude/images", 0, json!({"versioning":true}));
        run(&conn, &env, json!({"op":"drive_push"}));
        let first = run(
            &conn,
            &env,
            json!({"op":"drive_versions","session":"claude/images"}),
        );
        let id = first["canonical_id"].as_str().expect("canonical id");
        super::policy::set_head(&conn, id, &"a".repeat(64)).expect("simulate stale head");
        let view = run(
            &conn,
            &env,
            json!({"op":"drive_versions","session":"claude/images"}),
        );
        assert_eq!(view["cas_head"], first["remote_current"]);
        let restored = run(
            &conn,
            &env,
            json!({"op":"drive_restore_version","session":id,"version":view["cas_head"],"expected":view["cas_head"]}),
        );
        let frozen = crate::studio::execute(
            &conn,
            json!({"op":"capture","source":restored["canonical_id"]}),
        )
        .expect("capture restored session");
        let list = crate::studio::execute(
            &conn,
            json!({"op":"attachment_list","revision":frozen["revision"]}),
        )
        .expect("list restored blobs");
        assert_eq!(
            list["attachments"][0]["hash"],
            crate::session::attachment_hash(b"original image")
        );
        let branch_policy = run(
            &conn,
            &env,
            json!({"op":"drive_policy","session":restored["canonical_id"]}),
        );
        assert_eq!(branch_policy["policy"]["sync"], "local-only");
        assert_eq!(branch_policy["policy"]["attachments"], "include");
    }

    #[test]
    fn gc_protects_old_version_chunks() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "protected", "protected version one");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        set_policy(
            &conn,
            &env,
            "terminal/protected",
            0,
            json!({"versioning":true}),
        );
        run(&conn, &env, json!({"op":"drive_push"}));
        let canonical_id = canonical("protected");
        let versions = run(
            &conn,
            &env,
            json!({"op":"drive_versions","session":canonical_id}),
        );
        let first_hash = versions["versions"][0]["content_hash"]
            .as_str()
            .expect("first hash")
            .to_string();

        seed_session(&conn, "protected", "protected version two");
        run(&conn, &env, json!({"op":"drive_push"}));

        let collected = run(
            &conn,
            &env,
            json!({"op":"drive_gc","grace_hours":0,"apply":true}),
        );
        assert!(collected["deleted"].is_number());
        let loaded = cloud::load_version(&backend, &KEY, &canonical_id, &first_hash)
            .expect("old version survives gc");
        assert_eq!(loaded.manifest.entry.session_id, "protected");
    }

    #[test]
    fn pull_reports_conflicts_and_respects_local_only() {
        let source = Connection::open_in_memory().expect("source archive");
        init_schema(&source).expect("archive");
        seed_session(&source, "conflict", "remote payload");
        seed_session(&source, "local-only", "remote local-only payload");
        let backend = MemoryBackend::new();
        let source_env = env(&backend);
        run(&source, &source_env, json!({"op":"drive_push"}));

        let target = Connection::open_in_memory().expect("target archive");
        init_schema(&target).expect("archive");
        seed_session(&target, "conflict", "local divergence");
        let target_env = env(&backend);
        set_policy(
            &target,
            &target_env,
            "terminal/local-only",
            0,
            json!({"sync":"local-only"}),
        );
        let pulled = run(&target, &target_env, json!({"op":"drive_pull"}));
        assert_eq!(
            pulled["pull"]["conflicts"]
                .as_array()
                .expect("conflicts")
                .len(),
            1
        );
        assert!(!pulled["requested"]
            .as_array()
            .expect("requested")
            .iter()
            .any(|value| value == &json!(canonical("local-only"))));
        let rows = crate::archive::store::load_records_by_key(
            &target,
            "terminal",
            "conflict",
            crate::archive::store::BlobMode::Full,
        )
        .expect("records")
        .expect("records");
        let text = rows
            .iter()
            .map(|record| record.combined_text())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("local divergence"));
    }

    #[test]
    fn unknown_operations_and_fields_are_rejected() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        let unknown_op = run_err(&conn, &env, json!({"op":"drive_everything"}));
        assert!(
            unknown_op.contains("unknown drive operation"),
            "{unknown_op}"
        );
        let unknown_field = run_err(
            &conn,
            &env,
            json!({"op":"drive_policies","limit":1,"verbose":true}),
        );
        assert!(unknown_field.contains("unknown field"), "{unknown_field}");
    }

    #[test]
    fn policy_attachment_floor_and_defaults_are_visible() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "floor", "floor payload");
        let backend = MemoryBackend::new();
        let mut env = env(&backend);
        env.account_attachments = Attachments::Strip;
        set_policy(
            &conn,
            &env,
            "terminal/floor",
            0,
            json!({"attachments":"include"}),
        );
        let policy = run(
            &conn,
            &env,
            json!({"op":"drive_policy","session":"terminal/floor"}),
        );
        assert_eq!(policy["policy"]["attachments"], "strip");
        assert!(!policy["policy"]["reasons"]
            .as_array()
            .expect("reasons")
            .is_empty());
        assert_eq!(policy["policy"]["placement"], "evictable");
        assert_eq!(policy["policy"]["retention"], "keep");
        assert_eq!(policy["policy"]["versioning"].as_bool(), Some(false));
    }

    #[test]
    fn status_reports_policy_state_per_session() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_session(&conn, "status", "status payload");
        let backend = MemoryBackend::new();
        let env = env(&backend);
        run(&conn, &env, json!({"op":"drive_push"}));
        let status = run(&conn, &env, json!({"op":"drive_status"}));
        let sessions = status["sessions"].as_array().expect("sessions");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0]["state"], "synced");
        assert_eq!(sessions[0]["policy"]["sync"], "encrypted-cloud");
        assert_eq!(status["counts"]["synced"].as_u64(), Some(1));

        set_policy(
            &conn,
            &env,
            &canonical("status"),
            0,
            json!({"placement":"evictable","retention":"days:3"}),
        );
        let filtered = run(
            &conn,
            &env,
            json!({"op":"drive_status","session":canonical("status")}),
        );
        assert_eq!(filtered["sessions"][0]["policy"]["placement"], "evictable");
        assert_eq!(filtered["sessions"][0]["policy"]["retention"], "days:3");
    }

    #[test]
    fn policy_types_parse_expected_forms() {
        assert_eq!(
            "local-only".parse::<SyncMode>().expect("mode"),
            SyncMode::LocalOnly
        );
        assert_eq!(
            "team:research".parse::<SyncMode>().expect("mode"),
            SyncMode::Team("research".into())
        );
        assert_eq!(
            "days:30".parse::<Retention>().expect("retention"),
            Retention::Days(30)
        );
        assert!("days:0".parse::<Retention>().is_err());
        assert_eq!(
            "pinned".parse::<Placement>().expect("placement"),
            Placement::Pinned
        );
        assert!("loose".parse::<Attachments>().is_err());
    }
}
