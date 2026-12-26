//! Restricted local bridge for desktop Studio cloud drive and organization sync.
//!
//! The desktop console reaches this bridge through the daemon's local control
//! listener only (`LocalRequest::StudioCloud`), never through the generic
//! `interactive` Studio allowlist, MCP, or the peer wire protocol. The bridge
//! reuses the configured cloud runtime (`cloud.toml` + library key) and
//! forwards only an explicit operation allowlist; remote URLs, credential
//! profiles, filesystem paths, and commands are never read from the request.
//! GC, retention, offload, snapshots, and full-library pushes stay on the
//! trusted CLI surface.

use std::collections::BTreeSet;

use anyhow::{bail, ensure, Context, Result};
use rusqlite::Connection;
use serde_json::Value;
use sivtr_core::cloud::{self, CloudBackend, CloudSettings};
use sivtr_core::studio::drive::policy::Attachments;
use sivtr_core::studio::drive::{self, DriveEnv};
use sivtr_core::studio::replica::{self, ReplicaEnv};

/// Operations the web bridge may execute. Every operation still enforces its
/// own field validation, confirmation, CAS, and privacy rules in core.
const ALLOWED_OPS: &[&str] = &[
    "drive_policy",
    "drive_policy_set",
    "drive_policies",
    "drive_status",
    "drive_pull",
    "drive_versions",
    "drive_restore_version",
    "replica_status",
    "replica_list",
    "replica_push",
    "replica_pull",
    "replica_org_enable",
    "replica_org_status",
    "replica_org_preview",
    "replica_org_push",
    "replica_org_pull",
    "replica_org_resolve",
];

/// Drive operations that work without a configured cloud backend.
const LOCAL_DRIVE_OPS: &[&str] = &[
    "drive_policy",
    "drive_policy_set",
    "drive_policies",
    "drive_status",
];

fn validate_request(request: &Value) -> Result<&str> {
    let Some(object) = request.as_object() else {
        bail!("cloud bridge request must be a JSON object");
    };
    let Some(op) = object.get("op").and_then(Value::as_str) else {
        bail!("cloud bridge request is missing a string `op`");
    };
    ensure!(
        ALLOWED_OPS.contains(&op),
        "operation `{op}` is not available through the web cloud bridge"
    );
    Ok(op)
}

/// Run one restricted web cloud request against the configured cloud runtime.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let op = validate_request(&request)?;
    let settings = cloud::load_settings()?;
    if let Some(settings) = settings {
        let runtime = sivtr_cloud::CloudRuntime::new(settings)
            .context("failed to open the configured cloud backend")?;
        let key = runtime
            .library_key()
            .context("failed to load the cloud library key")?;
        let device_id = cloud::device_id()?;
        let excluded = sivtr_core::share::attached::load_sessions()?;
        return execute_with_cloud(
            conn,
            runtime.backend(),
            &runtime.settings,
            &key,
            &device_id,
            &excluded,
            request,
        );
    }
    if LOCAL_DRIVE_OPS.contains(&op) {
        // The core drive dispatcher runs locally without a cloud backend
        // for policy reads/writes and reports `cloud.configured = false`
        // on status instead of pretending a remote exists.
        let mut value = sivtr_core::studio::execute(conn, request)?;
        sivtr_core::studio::project_local_paths(&mut value);
        return Ok(value);
    }
    bail!(
        "cloud sync is not configured; configure a remote with `sivtr sync init` \
         before using cloud drive or organization sync"
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_with_cloud(
    conn: &Connection,
    backend: &dyn CloudBackend,
    settings: &CloudSettings,
    key: &[u8; 32],
    device_id: &str,
    excluded_sessions: &BTreeSet<(String, String)>,
    request: Value,
) -> Result<Value> {
    let op = validate_request(&request)?;
    if op == "replica_org_resolve" {
        sivtr_core::studio::replica::validate_web_org_resolve(conn, &request)
            .context("organization conflict resolution rejected by the cloud bridge")?;
    }
    if op.starts_with("drive_") {
        let env = DriveEnv {
            backend,
            key: *key,
            device_id: device_id.to_string(),
            remote: settings.remote.clone(),
            account_attachments: Attachments::from_include(settings.include_attachments),
            excluded_sessions: excluded_sessions.clone(),
        };
        let mut value = drive::execute_with_env(conn, &env, request)?;
        sivtr_core::studio::project_local_paths(&mut value);
        Ok(value)
    } else {
        let env = ReplicaEnv {
            backend,
            key: *key,
            device_id: device_id.to_string(),
            remote: settings.remote.clone(),
            include_attachments: settings.include_attachments,
        };
        if op == "replica_org_resolve" {
            let mut value = replica::resolve_web_org(conn, &env, request)?;
            sivtr_core::studio::project_local_paths(&mut value);
            return Ok(value);
        }
        let mut value = replica::execute_with_env(conn, &env, request)?;
        sivtr_core::studio::project_local_paths(&mut value);
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use rusqlite::Connection;
    use serde_json::{json, Value};

    use super::*;
    use sivtr_core::archive::{schema, session_store, SessionOrigin};
    use sivtr_core::record::MessageRole;
    use sivtr_core::session::{Session, SessionEvent, SessionId};

    fn seed(conn: &Connection, text: &str) -> String {
        let mut session = Session::from_events(
            SessionId::new("demo").expect("id"),
            "claude",
            vec![
                SessionEvent::Message {
                    role: MessageRole::User,
                    text: text.into(),
                    at: None,
                },
                SessionEvent::Message {
                    role: MessageRole::Assistant,
                    text: "answer".into(),
                    at: None,
                },
            ],
        );
        session.source_path = Some("demo.jsonl".into());
        session_store::ingest(conn, &session, None, SessionOrigin::Native)
            .expect("seed demo")
            .to_string()
    }

    struct Fixture {
        _root: tempfile::TempDir,
        settings: CloudSettings,
        runtime: sivtr_cloud::CloudRuntime,
        key: [u8; 32],
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("temp root");
            let cloud_dir = root.path().join("cloud");
            fs::create_dir_all(&cloud_dir).expect("cloud dir");
            let key_file = root.path().join("cloud.key");
            fs::write(&key_file, [7u8; 32]).expect("key file");
            let remote = sivtr_cloud::normalize_remote(&format!(
                "file://{}",
                cloud_dir.to_string_lossy().replace('\\', "/")
            ))
            .expect("normalize remote");
            let settings = CloudSettings {
                remote,
                key_file,
                credential_profile: None,
                s3_region: None,
                s3_endpoint: None,
                include_attachments: true,
            };
            let runtime = sivtr_cloud::CloudRuntime::new(settings.clone()).expect("runtime");
            let key = runtime.library_key().expect("key");
            Self {
                _root: root,
                settings,
                runtime,
                key,
            }
        }

        fn open(&self, name: &str) -> Connection {
            let home: PathBuf = self._root.path().join(name);
            fs::create_dir_all(&home).expect("home");
            schema::open_at(&schema::db_path_in(&home)).expect("open archive")
        }

        fn run(
            &self,
            conn: &Connection,
            device: &str,
            excluded: &BTreeSet<(String, String)>,
            request: Value,
        ) -> Value {
            execute_with_cloud(
                conn,
                self.runtime.backend(),
                &self.settings,
                &self.key,
                device,
                excluded,
                request,
            )
            .expect("cloud bridge request")
        }

        fn try_run(
            &self,
            conn: &Connection,
            device: &str,
            excluded: &BTreeSet<(String, String)>,
            request: Value,
        ) -> Result<Value> {
            execute_with_cloud(
                conn,
                self.runtime.backend(),
                &self.settings,
                &self.key,
                device,
                excluded,
                request,
            )
        }
    }

    fn empty() -> BTreeSet<(String, String)> {
        BTreeSet::new()
    }

    fn enabled_policy() -> Value {
        json!({
            "sync": "encrypted-cloud",
            "placement": "keep",
            "auto_sync": true,
            "retention": "keep",
            "versioning": true,
            "attachments": "include"
        })
    }

    #[test]
    fn local_protocol_keeps_the_cloud_bridge_on_the_local_envelope() {
        let request: crate::remote::protocol::LocalRequest =
            serde_json::from_value(json!({"StudioCloud": {"request": {"op": "drive_status"}}}))
                .expect("local StudioCloud envelope");
        assert!(matches!(
            request,
            crate::remote::protocol::LocalRequest::StudioCloud { .. }
        ));
    }

    #[test]
    fn rejects_operations_outside_the_web_allowlist() {
        let fixture = Fixture::new();
        let conn = fixture.open("home-a");
        // Validation runs before the cloud backend is touched.
        for request in [
            json!({"op": "drive_gc", "apply": true}),
            json!({"op": "drive_retention", "apply": true}),
            json!({"op": "drive_offload", "session": "claude/demo"}),
            json!({"op": "drive_restore", "session": "claude/demo"}),
            json!({"op": "drive_push", "mode": "all"}),
            json!({"op": "drive_policy_rules"}),
            json!({"op": "drive_policy_rule_set", "scope": "tag", "subject": "work",
                   "expected": 0, "policy": {"sync": "local-only"}}),
            json!({"op": "drive_policy_rule_delete", "scope": "tag", "subject": "work",
                   "expected": 1}),
            json!({"op": "replica_snapshot", "revision": "a".repeat(64)}),
            json!({"op": "replica_restore", "snapshot": "a".repeat(64), "apply": true}),
            json!({"op": "workspace_restore"}),
            json!({"op": "drive_status", "remote": "s3://evil"}),
            json!(["not", "an", "object"]),
            json!({"remote": "s3://evil"}),
        ] {
            let error = fixture
                .try_run(&conn, "device-a", &empty(), request)
                .expect_err("disallowed request");
            let message = format!("{error:#}");
            assert!(
                message.contains("not available")
                    || message.contains("must be")
                    || message.contains("missing")
                    || message.contains("unknown field"),
                "unexpected error: {message}"
            );
        }
        let unknown_fields = fixture
            .try_run(
                &conn,
                "device-a",
                &empty(),
                json!({"op": "replica_org_status", "remote": "s3://evil"}),
            )
            .expect_err("unknown fields must be rejected by core");
        assert!(
            format!("{unknown_fields:#}").contains("unknown field"),
            "{unknown_fields:#}"
        );
    }

    #[test]
    fn replica_roundtrip_uses_the_temp_file_backend_and_protects_local_only() {
        let fixture = Fixture::new();
        let a = fixture.open("home-a");
        let b = fixture.open("home-b");
        let source = seed(&a, "frozen question");
        let captured = sivtr_core::studio::execute(
            &a,
            json!({"op": "capture", "source": source, "name": "work"}),
        )
        .expect("capture");
        let revision = captured["revision"].as_str().expect("revision").to_string();

        let plan = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_push", "revisions": [revision], "confirm": false}),
        );
        assert_eq!(plan["results"][0]["status"], "pending-confirmation");
        assert!(fixture
            .runtime
            .backend()
            .list("replica/v1/")
            .expect("list replicas")
            .is_empty());

        let uploaded = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_push", "revisions": [revision], "confirm": true}),
        );
        assert_eq!(uploaded["uploaded"], 1);
        assert_eq!(uploaded["results"][0]["status"], "uploaded");
        let listed = fixture.run(&a, "device-a", &empty(), json!({"op": "replica_list"}));
        assert_eq!(listed["count"], 1);
        assert_eq!(listed["replicas"][0]["revision"], revision);
        assert_eq!(listed["replicas"][0]["local"], true);

        let pulled = fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_pull", "revisions": [revision]}),
        );
        assert_eq!(pulled["imported"], 1);
        let shown = sivtr_core::studio::execute(&b, json!({"op": "show", "revision": revision}))
            .expect("show pulled revision");
        assert_eq!(shown, captured);

        let again = fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_pull", "revisions": [revision]}),
        );
        assert_eq!(again["already_local"], 1);

        // A local-only session's revision is refused before any remote write.
        let private = sivtr_core::studio::execute(
            &a,
            json!({"op": "edit", "revision": revision, "edits": [{"action": "mask", "index": 1, "path": "/text"}]}),
        )
        .expect("private edit");
        let private_rev = private["revision"].as_str().expect("revision").to_string();
        fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({
                "op": "drive_policy_set",
                "session": source,
                "expected": 0,
                "policy": {"sync": "local-only", "attachments": "include"}
            }),
        );
        let refused = fixture
            .try_run(
                &a,
                "device-a",
                &empty(),
                json!({"op": "replica_push", "revisions": [private_rev], "confirm": true}),
            )
            .expect_err("local-only revision must not upload");
        assert!(format!("{refused:#}").contains("local-only"), "{refused:#}");
        assert_eq!(
            fixture
                .runtime
                .backend()
                .list("replica/v1/")
                .expect("list replicas")
                .len(),
            1
        );
    }

    #[test]
    fn drive_policy_versions_pull_and_restore_roundtrip() {
        let fixture = Fixture::new();
        let a = fixture.open("home-a");
        let source = seed(&a, "drive question");
        let canonical = source.clone();
        sivtr_core::studio::execute(
            &a,
            json!({"op": "capture", "source": source, "name": "work"}),
        )
        .expect("capture");

        let status = fixture.run(&a, "device-a", &empty(), json!({"op": "drive_status"}));
        assert_eq!(status["cloud"]["configured"], true);
        assert_eq!(status["sessions"][0]["state"], "not_uploaded");
        assert_eq!(status["sessions"][0]["stored_revision"], Value::Null);

        let saved = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({
                "op": "drive_policy_set",
                "session": canonical,
                "expected": 0,
                "policy": enabled_policy()
            }),
        );
        assert_eq!(saved["revision"], 1);
        assert_eq!(saved["policy"]["sync"], "encrypted-cloud");
        let stale = fixture
            .try_run(
                &a,
                "device-a",
                &empty(),
                json!({
                    "op": "drive_policy_set",
                    "session": canonical,
                    "expected": 0,
                    "policy": enabled_policy()
                }),
            )
            .expect_err("stale policy revision");
        assert!(
            format!("{stale:#}").contains("policy revision conflict"),
            "{stale:#}"
        );

        // A trusted CLI push seeds a cloud copy and a frozen version.
        let pushed = sivtr_core::cloud::drive_with_conn(
            &a,
            &fixture.settings,
            fixture.runtime.backend(),
            &fixture.key,
            json!({"op": "drive_push", "mode": "auto"}),
        )
        .expect("seed cloud push");
        assert_eq!(pushed["versions_published"], 1, "{pushed}");

        let versions = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "drive_versions", "session": canonical}),
        );
        assert_eq!(versions["versions"].as_array().expect("versions").len(), 1);
        let version_hash = versions["versions"][0]["content_hash"]
            .as_str()
            .expect("version hash")
            .to_string();
        assert_eq!(version_hash.len(), 64);
        let cas_head = versions["cas_head"].as_str().expect("cas head").to_string();
        assert_eq!(cas_head, version_hash);

        let stale_restore = fixture
            .try_run(
                &a,
                "device-a",
                &empty(),
                json!({"op": "drive_restore_version", "session": canonical, "version": version_hash, "expected": "0"}),
            )
            .expect_err("stale restore head");
        assert!(
            format!("{stale_restore:#}").contains("version head changed"),
            "{stale_restore:#}"
        );

        let restored = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "drive_restore_version", "session": canonical, "version": version_hash, "expected": cas_head}),
        );
        let branch = restored["canonical_id"].as_str().expect("branch id");
        assert_ne!(branch, canonical);
        assert_eq!(restored["content_hash"], version_hash);
        assert_eq!(restored["parent_canonical_id"], canonical);

        let policy = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "drive_policy", "session": branch}),
        );
        assert_eq!(policy["policy"]["sync"], "local-only");

        let after = fixture.run(&a, "device-a", &empty(), json!({"op": "drive_status"}));
        let branch_row = after["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .find(|row| row["canonical_id"] == branch)
            .expect("restored branch status");
        assert_eq!(branch_row["state"], "local_only");
        let parent_row = after["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .find(|row| row["canonical_id"] == canonical)
            .expect("parent status");
        assert_eq!(parent_row["state"], "synced");

        let pulled = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "drive_pull", "mode": "auto", "sessions": [canonical]}),
        );
        assert_eq!(pulled["requested"][0], canonical);

        let missing = fixture
            .try_run(
                &a,
                "device-a",
                &empty(),
                json!({"op": "drive_pull", "mode": "auto", "sessions": ["00000000-0000-4000-8000-000000000000"]}),
            )
            .expect_err("unknown session pull");
        assert!(!format!("{missing:#}").is_empty());
    }

    #[test]
    fn organization_sync_hides_comments_by_default_and_resolves_conflicts() {
        let fixture = Fixture::new();
        let a = fixture.open("home-a");
        let b = fixture.open("home-b");
        let source = seed(&a, "org question");
        let captured = sivtr_core::studio::execute(
            &a,
            json!({"op": "capture", "source": source, "name": "work"}),
        )
        .expect("capture");
        let revision = captured["revision"].as_str().expect("revision").to_string();
        let base = captured["revision"].as_str().expect("base").to_string();
        sivtr_core::studio::execute(
            &a,
            json!({"op": "checkpoint", "name": "cp1", "revision": revision}),
        )
        .expect("checkpoint");
        sivtr_core::studio::execute(
            &a,
            json!({"op": "mark", "revision": revision, "index": 1, "kind": "pin", "label": ""}),
        )
        .expect("pin");
        sivtr_core::studio::execute(
            &a,
            json!({"op": "mark", "revision": revision, "index": 1, "kind": "comment", "label": "private note"}),
        )
        .expect("comment");
        fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({
                "op": "drive_policy_set",
                "session": source,
                "expected": 0,
                "policy": enabled_policy()
            }),
        );

        let status = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_org_status"}),
        );
        assert_eq!(status["enabled"], false);
        assert_eq!(status["include_comments"], false);
        assert!(status["withheld"]["comments"].as_u64().unwrap_or(0) >= 1);

        let preview = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_org_preview", "direction": "sync"}),
        );
        assert_eq!(preview["preview"], true);
        assert_eq!(preview["writes"], false);
        assert!(preview["withheld"]["comments"].as_u64().unwrap_or(0) >= 1);
        assert!(!preview["revisions"]["to_upload"]
            .as_array()
            .expect("to_upload")
            .is_empty());
        let local_changes = preview["local_changes"].as_array().expect("local changes");
        assert!(local_changes
            .iter()
            .all(|change| change["key"] != json!(format!("mark:{revision}:1:comment"))));

        // Comment-only resolution is rejected while comments stay private.
        let comment_denied = fixture
            .try_run(
                &a,
                "device-a",
                &empty(),
                json!({"op": "replica_org_resolve", "key": format!("mark:{revision}:1:comment"), "action": "delete"}),
            )
            .expect_err("private comment resolution");
        assert!(
            format!("{comment_denied:#}").contains("private comments are excluded"),
            "{comment_denied:#}"
        );

        let plan = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_org_enable", "enabled": true, "include_comments": false, "confirm": false}),
        );
        assert_eq!(plan["confirmed"], false);
        assert_eq!(plan["would_change"], true);
        let enabled = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_org_enable", "enabled": true, "include_comments": false, "confirm": true}),
        );
        assert_eq!(enabled["enabled"], true);
        assert_eq!(enabled["include_comments"], false);

        let pushed = fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert_eq!(pushed["writes"], true);
        assert_eq!(pushed["objects"]["written"], 1);
        assert!(pushed["withheld"]["comments"].as_u64().unwrap_or(0) >= 1);
        assert_eq!(
            fixture
                .runtime
                .backend()
                .list("replica/v1/")
                .expect("list replicas")
                .len(),
            1
        );

        fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_org_enable", "enabled": true, "include_comments": false, "confirm": true}),
        );
        let pulled = fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(pulled["merged"]["applied"].as_u64().unwrap_or(0) >= 1);
        let views = sivtr_core::studio::execute(&b, json!({"op": "views"})).expect("views");
        assert!(views
            .as_array()
            .expect("views")
            .iter()
            .any(|view| view["name"] == "work"));
        let checkpoints =
            sivtr_core::studio::execute(&b, json!({"op": "checkpoints"})).expect("checkpoints");
        assert!(checkpoints
            .as_array()
            .expect("checkpoints")
            .iter()
            .any(|checkpoint| checkpoint["name"] == "cp1"));
        let shown = sivtr_core::studio::execute(&b, json!({"op": "show", "revision": revision}))
            .expect("pulled view revision");
        assert_eq!(shown["revision"], revision);
        let marks = sivtr_core::studio::execute(&b, json!({"op": "marks", "revision": revision}))
            .expect("marks");
        assert!(marks
            .as_array()
            .expect("marks")
            .iter()
            .any(|mark| mark["kind"] == "pin"));
        assert!(!marks
            .as_array()
            .expect("marks")
            .iter()
            .any(|mark| mark["kind"] == "comment"));

        // Concurrent edits on both devices become a conflict with candidates.
        let a_edit = sivtr_core::studio::execute(
            &a,
            json!({
                "op": "edit",
                "revision": base,
                "edits": [{"action": "mask", "index": 1, "path": "/text"}],
                "name": "work",
                "expected": base
            }),
        )
        .expect("device a edit");
        let a_rev = a_edit["revision"]
            .as_str()
            .expect("device a revision")
            .to_string();
        let b_edit = sivtr_core::studio::execute(
            &b,
            json!({
                "op": "edit",
                "revision": base,
                "edits": [{"action": "mask", "index": 2, "path": "/text"}],
                "name": "work",
                "expected": base
            }),
        )
        .expect("device b edit");
        let b_rev = b_edit["revision"]
            .as_str()
            .expect("device b revision")
            .to_string();
        assert_ne!(a_rev, b_rev);
        fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let conflict_preview = fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_org_preview", "direction": "sync"}),
        );
        let conflicts = conflict_preview["conflicts"].as_array().expect("conflicts");
        let conflict = conflicts
            .iter()
            .find(|conflict| conflict["key"] == "view:work")
            .expect("view conflict");
        let candidates = conflict["candidates"].as_array().expect("candidates");
        assert_eq!(candidates.len(), 2);
        // Choose device B's local candidate so its referenced revision exists
        // locally; a candidate referencing a remote-only revision must be
        // pulled before resolving.
        let chosen = candidates
            .iter()
            .find(|candidate| {
                candidate["value"]["revisions"]
                    .as_array()
                    .is_some_and(|revisions| revisions.iter().any(|entry| entry == &b_rev))
            })
            .and_then(|candidate| candidate["op"].as_str())
            .expect("local candidate op")
            .to_string();

        let merged = fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert!(merged["conflicts"]
            .as_array()
            .expect("merged conflicts")
            .iter()
            .any(|conflict| conflict["key"] == "view:work"));

        let status = fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_org_status"}),
        );
        assert!(status["conflicts"]
            .as_array()
            .expect("status conflicts")
            .iter()
            .any(|conflict| conflict["key"] == "view:work"));

        let resolved = fixture.run(
            &b,
            "device-b",
            &empty(),
            json!({"op": "replica_org_resolve", "key": "view:work", "choose": chosen}),
        );
        assert_eq!(resolved["resolved"], true);
        assert!(resolved["conflicts"]
            .as_array()
            .expect("resolved conflicts")
            .iter()
            .all(|conflict| conflict["key"] != "view:work"));
    }

    #[test]
    fn bridge_rejects_arbitrary_or_disabled_organization_resolution() {
        let fixture = Fixture::new();
        let a = fixture.open("home-a");
        for request in [
            json!({"op": "replica_org_resolve", "key": "view:work", "action": "delete"}),
            json!({"op": "replica_org_resolve", "key": "view:work", "action": "set", "value": {"name": "work", "revisions": ["a".repeat(64)], "head": 1}}),
            json!({"op": "replica_org_resolve", "key": "view:work", "choose": "delete"}),
        ] {
            let error = fixture
                .try_run(&a, "device-a", &empty(), request.clone())
                .expect_err("disabled or conflict-free resolution must fail");
            let message = format!("{error:#}");
            assert!(
                message.contains("disabled")
                    || message.contains("conflict")
                    || message.contains("candidate"),
                "{request}: {message}"
            );
        }

        fixture.run(
            &a,
            "device-a",
            &empty(),
            json!({"op": "replica_org_enable", "enabled": true, "include_comments": false, "confirm": true}),
        );
        for request in [
            json!({"op": "replica_org_resolve", "key": "view:work", "action": "delete"}),
            json!({"op": "replica_org_resolve", "key": "view:work", "action": "set", "value": {"name": "work", "revisions": ["a".repeat(64)], "head": 1}}),
            json!({"op": "replica_org_resolve", "key": "view:work", "choose": "delete"}),
            json!({"op": "replica_org_resolve", "key": "view:work", "choose": "a:1"}),
        ] {
            let error = fixture
                .try_run(&a, "device-a", &empty(), request.clone())
                .expect_err("conflict-free or sentinel resolution must fail");
            let message = format!("{error:#}");
            assert!(
                message.contains("conflict") || message.contains("candidate"),
                "{request}: {message}"
            );
        }
    }

    #[test]
    fn web_bridge_redacts_policy_explanation_paths_and_keeps_business_ids() {
        let fixture = Fixture::new();
        let conn = fixture.open("home-redact");
        let mut session = Session::from_events(
            SessionId::new("alpha").expect("session id"),
            "claude",
            vec![SessionEvent::Message {
                role: MessageRole::User,
                text: "private".into(),
                at: None,
            }],
        );
        session.source_path = Some("/repo/secret/alpha.jsonl".into());
        session.cwd = Some("/repo/secret".into());
        session_store::ingest(&conn, &session, None, SessionOrigin::Native).expect("seed alpha");
        let preview = sivtr_core::studio::execute(
            &conn,
            json!({
                "op": "drive_policy_rule_set",
                "scope": "workspace",
                "subject": "/repo/secret",
                "expected": 0,
                "policy": {"sync": "local-only"},
            }),
        )
        .expect("workspace rule preview");
        let digest = preview["digest"].as_str().expect("digest").to_string();
        sivtr_core::studio::execute(
            &conn,
            json!({
                "op": "drive_policy_rule_set",
                "scope": "workspace",
                "subject": "/repo/secret",
                "expected": 0,
                "policy": {"sync": "local-only"},
                "apply": true,
                "preview": digest,
            }),
        )
        .expect("workspace rule apply");

        let policy = fixture.run(
            &conn,
            "device-a",
            &empty(),
            json!({"op": "drive_policy", "session": "claude/alpha"}),
        );
        let text = policy.to_string();
        assert!(!text.contains("/repo/secret"), "{text}");
        assert!(text.contains("[REDACTED]"), "{text}");
        assert_eq!(policy["provider"], json!("claude"));
        assert_eq!(policy["session_id"], json!("alpha"));
        let canonical = policy["canonical_id"].as_str().expect("canonical id");
        assert!(!canonical.is_empty() && !canonical.contains("REDACTED"));
        assert_eq!(policy["policy"]["sync"], json!("local-only"));
        assert_eq!(
            policy["policy"]["explanation"]["fields"]["sync"]["source"],
            json!("workspace:[REDACTED]")
        );
        assert_eq!(
            policy["policy"]["explanation"]["matched"][0]["scope"],
            json!("workspace")
        );
    }
}
