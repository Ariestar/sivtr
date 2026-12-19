//! Explicit, encrypted cloud replicas of immutable studio revisions.
//!
//! # Scope
//!
//! A replica is one frozen studio revision (an [`Item`] list). It is not a
//! session archive, a named view, or a full disaster-recovery copy: uploading a
//! trimmed or masked revision copies exactly that projection and never claims
//! to be the original session. The source archive remains the authority for
//! session bodies and attachments.
//!
//! # Format and trust boundary
//!
//! The payload is a portable session package (format
//! `sivtr.portable.session`) used verbatim as the encryption plaintext; this
//! module does not introduce another file format. The package is encrypted
//! with the library key using AES-256-GCM, and the associated data binds the
//! ciphertext to an opaque object id derived from the revision hash. The
//! object key is `replica/v1/<object-id>.enc`, so the hosted side sees only
//! object count, ciphertext sizes, and opaque ids: no item text, sources,
//! attachment names, or revision hashes. Decryption happens only on the
//! requesting device. A pull re-verifies the portable checksum, the declared
//! revision, the object-id binding, and the revision computed by the local
//! import before reporting success.
//!
//! # Access rules
//!
//! - Every operation names its revisions; there is no bulk or implicit sync,
//!   and listing is a separate explicit request.
//! - `replica_push` writes only with `"confirm": true`; without it the request
//!   returns the upload plan and writes nothing.
//! - Upload refuses revisions sourced from a `local-only` session and refuses
//!   attachment payloads covered by an attachment `strip` policy.
//! - Pull never replaces a local revision: an existing valid revision is
//!   reported as `local` and left untouched, and a corrupt local revision
//!   aborts the pull instead of being repaired from untrusted remote bytes.
//! - Remote objects are written with `put_if_absent` and verified when one
//!   already exists; this module never overwrites or deletes a remote object.
//!
//! Inbound `source` values are provenance labels, never local identity: policy
//! checks only consult locally stored policy rows. Planning the whole batch
//! happens before the first write, so a policy or packaging failure uploads
//! nothing; a backend failure mid-batch leaves earlier per-revision uploads in
//! place.
//!
//! Requests (the outer `op` stays in the envelope):
//!
//! ```json
//! {"op":"replica_status"}
//! {"op":"replica_list"}
//! {"op":"replica_push","revisions":["<sha256>"],"confirm":false}
//! {"op":"replica_pull","revisions":["<sha256>"]}
//! ```
//!
//! [`execute`] resolves the `file://` remote from `cloud.toml`; adapters that
//! own an S3-compatible backend call [`execute_with_env`] with a
//! [`ReplicaEnv`], mirroring `studio::drive`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{bail, ensure, Context, Result};
pub(crate) mod org;
pub(crate) mod snapshot;
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::drive::policy::{self, AccountPolicy, Attachments};
use super::edit::{validate_items, Item};
use super::portable;
use super::require_sha256;
use super::store;
use crate::cloud::{self, CloudBackend, LocalDirBackend};
use crate::record::global_session_id_for;
use crate::session::attachment_hash;

/// Object-key prefix owned by this module.
pub(crate) const PREFIX: &str = "replica/v1/";
/// Object-key prefix reserved for frozen metadata snapshots.
pub(crate) const SNAPSHOT_PREFIX: &str = "replica/metadata/v1/";
/// Object-key prefix owned by opt-in cross-device organization sync.
pub(crate) const ORG_PREFIX: &str = "replica/org/v1/";

const REPLICA_VERSION: u32 = 1;
const OBJECT_ID_TAG: &[u8] = b"sivtr-replica-object-v1";
const AAD_TAG: &str = "sivtr-replica-v1";
const MAX_REVISIONS_PER_REQUEST: usize = 16;
const MAX_LIST_OBJECTS: usize = 1_000;
const MAX_REPLICA_BYTES: u64 = 96 * 1024 * 1024;

/// Backend, key, and account context for one replica request.
///
/// Fields are public so the cloud adapter can construct it without another
/// intermediate type; core never builds an S3 backend itself.
pub struct ReplicaEnv<'a> {
    pub backend: &'a dyn CloudBackend,
    pub key: [u8; 32],
    pub device_id: String,
    pub remote: String,
    /// Account-level attachment floor. `false` strips payloads, so a revision
    /// that references an attachment cannot be uploaded.
    pub include_attachments: bool,
}

/// Entry point for callers that only have `cloud.toml` (file remotes).
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let settings = cloud::load_settings()?.context(
        "cloud sync is not initialized; run `sivtr sync init` or call \
         `execute_with_env` with a backend",
    )?;
    let path = settings.remote.strip_prefix("file://").with_context(|| {
        "studio replica `execute` only builds a file:// backend; call \
         `execute_with_env` from the cloud adapter for other remotes"
    })?;
    ensure!(!path.is_empty(), "cloud remote `file://` has no path");
    let backend = LocalDirBackend::new(PathBuf::from(path));
    let env = ReplicaEnv {
        backend: &backend,
        key: cloud::load_library_key(&settings.key_file)?,
        device_id: cloud::device_id()?,
        remote: settings.remote.clone(),
        include_attachments: settings.include_attachments,
    };
    execute_with_env(conn, &env, request)
}

/// Entry point for adapters that own the cloud backend (including tests).
pub fn execute_with_env(conn: &Connection, env: &ReplicaEnv<'_>, request: Value) -> Result<Value> {
    store::init(conn).context("failed to initialize the studio revision store")?;
    match parse_request(request)? {
        Request::Snapshot(request) => snapshot::save(conn, env, request),
        Request::Snapshots => snapshot::list(env),
        Request::Restore(request) => snapshot::restore(conn, env, request),
        Request::Status => status(conn, env),
        Request::List => list(conn, env),
        Request::Push(request) => push(conn, env, request),
        Request::Pull(request) => pull(conn, env, request),
        Request::OrgEnable(request) => project_org_response(org::enable(conn, env, request)),
        Request::OrgStatus => project_org_response(org::status(conn, env)),
        Request::OrgPreview(request) => project_org_response(org::preview(conn, env, request)),
        Request::OrgPush(request) => project_org_response(org::push(conn, env, request)),
        Request::OrgPull(request) => project_org_response(org::pull(conn, env, request)),
        Request::OrgResolve(request) => project_org_response(org::resolve(conn, env, request)),
    }
}

fn project_org_response(result: Result<Value>) -> Result<Value> {
    let mut value = result?;
    org::project_org_response(&mut value);
    Ok(value)
}

/// Validate one organization-sync resolution request received by the
/// restricted web cloud bridge. The authoritative check still runs inside the
/// core resolution transaction; this bridge check rejects web-inappropriate
/// arbitrary writes before dispatch.
pub fn validate_web_org_resolve(conn: &Connection, request: &Value) -> Result<()> {
    org::validate_web_org_resolve(conn, request)
}

/// Execute a restricted Web organization resolution with the authoritative
/// web-only restriction re-checked inside the resolution transaction.
pub fn resolve_web_org(conn: &Connection, env: &ReplicaEnv<'_>, request: Value) -> Result<Value> {
    let (op, fields) = super::split_request(request)?;
    ensure!(
        op == "replica_org_resolve",
        "web organization resolution must be `replica_org_resolve`"
    );
    let request: org::Resolve = super::parse_fields(fields, &op)?;
    let mut value = org::resolve_web(conn, env, request)?;
    org::project_org_response(&mut value);
    Ok(value)
}

/// True when this home has opted into cross-device organization sync.
pub fn org_enabled(conn: &Connection) -> Result<bool> {
    org::enabled(conn)
}

/// Automatic push/pull workflow hook: merge remote organization metadata,
/// apply it locally, pull referenced authorized revisions, and publish local
/// changes. Returns `Ok(None)` when organization sync is not enabled.
pub fn org_auto_sync(conn: &Connection, env: &ReplicaEnv<'_>) -> Result<Option<Value>> {
    org::auto_sync(conn, env).map(|result| {
        result.map(|mut value| {
            org::project_org_response(&mut value);
            value
        })
    })
}

/// Automatic pull workflow hook: merge remote organization metadata and pull
/// referenced revisions without publishing local changes.
pub fn org_auto_pull(conn: &Connection, env: &ReplicaEnv<'_>) -> Result<Option<Value>> {
    org::auto_pull(conn, env).map(|result| {
        result.map(|mut value| {
            org::project_org_response(&mut value);
            value
        })
    })
}

enum Request {
    Snapshot(snapshot::Save),
    Snapshots,
    Restore(snapshot::Restore),
    Status,
    List,
    Push(PushRequest),
    Pull(PullRequest),
    OrgEnable(org::Enable),
    OrgStatus,
    OrgPreview(org::PreviewRequest),
    OrgPush(org::OrgPushRequest),
    OrgPull(org::OrgPullRequest),
    OrgResolve(org::Resolve),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PushRequest {
    revisions: Vec<String>,
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PullRequest {
    revisions: Vec<String>,
}

fn parse_request(value: Value) -> Result<Request> {
    let (op, fields) = super::split_request(value)?;
    Ok(match op.as_str() {
        "replica_snapshot" => Request::Snapshot(super::parse_fields(fields, &op)?),
        "replica_snapshots" => {
            reject_extra(&fields, &op)?;
            Request::Snapshots
        }
        "replica_restore" => Request::Restore(super::parse_fields(fields, &op)?),
        "replica_status" => {
            reject_extra(&fields, &op)?;
            Request::Status
        }
        "replica_list" => {
            reject_extra(&fields, &op)?;
            Request::List
        }
        "replica_push" => Request::Push(super::parse_fields(fields, &op)?),
        "replica_pull" => Request::Pull(super::parse_fields(fields, &op)?),
        "replica_org_enable" => Request::OrgEnable(super::parse_fields(fields, &op)?),
        "replica_org_status" => {
            reject_extra(&fields, &op)?;
            Request::OrgStatus
        }
        "replica_org_preview" => Request::OrgPreview(super::parse_fields(fields, &op)?),
        "replica_org_push" => Request::OrgPush(super::parse_fields(fields, &op)?),
        "replica_org_pull" => Request::OrgPull(super::parse_fields(fields, &op)?),
        "replica_org_resolve" => Request::OrgResolve(super::parse_fields(fields, &op)?),
        other => bail!(
            "unknown replica operation `{other}`; expected replica_status, replica_list, \
             replica_push, replica_pull, replica_snapshot, replica_snapshots, replica_restore, \
             replica_org_enable, replica_org_status, replica_org_preview, replica_org_push, \
             replica_org_pull or replica_org_resolve"
        ),
    })
}

fn reject_extra(fields: &Map<String, Value>, op: &str) -> Result<()> {
    if let Some(key) = fields.keys().next() {
        bail!("unknown field `{key}` for `{op}`");
    }
    Ok(())
}

fn status(conn: &Connection, env: &ReplicaEnv<'_>) -> Result<Value> {
    let objects = env.backend.list(PREFIX)?;
    let replica_bytes = objects
        .iter()
        .map(|object| object.size)
        .fold(0u64, u64::saturating_add);
    let local_revisions: i64 = conn
        .query_row("SELECT COUNT(*) FROM studio.revisions", [], |row| {
            row.get(0)
        })
        .context("failed to count local studio revisions")?;
    Ok(json!({
        "op": "replica_status",
        "remote": env.remote,
        "device_id": env.device_id,
        "replica_version": REPLICA_VERSION,
        "encrypted": true,
        "scope": "revision",
        "replicas": objects.len(),
        "replica_bytes": replica_bytes,
        "local_revisions": local_revisions,
        "include_attachments": env.include_attachments,
    }))
}

fn list(conn: &Connection, env: &ReplicaEnv<'_>) -> Result<Value> {
    let mut objects = env.backend.list(PREFIX)?;
    objects.sort_by(|left, right| left.key.cmp(&right.key));
    let truncated = objects.len() > MAX_LIST_OBJECTS;
    objects.truncate(MAX_LIST_OBJECTS);

    let mut replicas = Vec::with_capacity(objects.len());
    let mut bytes = 0u64;
    for object in objects {
        let id = parse_object_id(&object.key)?;
        let ciphertext = env.backend.get(&object.key)?.with_context(|| {
            format!("replica object `{}` disappeared while listing", object.key)
        })?;
        let plaintext = decrypt_object(env, id, &ciphertext)
            .with_context(|| format!("failed to open replica object `{}`", object.key))?;
        let verified = verify_plaintext(conn, &plaintext)?;
        let revision = verified["revision"]
            .as_str()
            .context("replica package declares no revision")?;
        ensure!(
            replica_object_id(&env.key, revision) == id,
            "replica object `{}` declares revision `{revision}` that does not match its object id",
            object.key
        );
        bytes = bytes.saturating_add(object.size);
        replicas.push(json!({
            "revision": revision,
            "object": object.key,
            "bytes": object.size,
            "local": local_exists(conn, revision)?,
            "item_count": verified["item_count"],
            "attachment_count": verified["attachment_count"],
        }));
    }
    Ok(json!({
        "op": "replica_list",
        "remote": env.remote,
        "encrypted": true,
        "scope": "revision",
        "replicas": replicas,
        "count": replicas.len(),
        "bytes": bytes,
        "truncated": truncated,
    }))
}

fn push(conn: &Connection, env: &ReplicaEnv<'_>, request: PushRequest) -> Result<Value> {
    if !request.confirm {
        return push_inner(conn, env, request, None);
    }
    let (lock, _catalog) = cloud::acquire_library_write_lock(env.backend, &env.key, None)?;
    push_inner(conn, env, request, Some(&lock))
}

/// Push with the caller already holding the validated cloud write lock.
pub(super) fn push_locked(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    request: PushRequest,
    lock: &cloud::CloudLock<'_>,
) -> Result<Value> {
    push_inner(conn, env, request, Some(lock))
}

fn push_inner(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    request: PushRequest,
    write_lock: Option<&cloud::CloudLock<'_>>,
) -> Result<Value> {
    let revisions = validate_revisions(request.revisions)?;
    let account = AccountPolicy::from_include_attachments(env.include_attachments);
    let policies = policy::PolicySnapshot::load(conn, account)
        .context("failed to load the drive upload policy snapshot")?;
    let mut plans = Vec::with_capacity(revisions.len());
    let mut format_name = Value::Null;
    let mut format_version = Value::Null;
    for revision in &revisions {
        let items = local_revision(conn, revision)?.with_context(|| {
            format!(
                "revision `{revision}` is not in the local studio store; capture or import it first"
            )
        })?;
        ensure_upload_allowed_with(&policies, &items)?;
        let (package, exported) = export_package(conn, revision)?;
        format_name = exported["format"].clone();
        format_version = exported["version"].clone();
        let id = replica_object_id(&env.key, revision);
        let ciphertext = cloud::encrypt(&package, &env.key, &replica_aad(&id))
            .context("failed to encrypt the replica")?;
        plans.push(PushPlan {
            revision: revision.clone(),
            object_key: format!("{PREFIX}{id}.enc"),
            ciphertext,
            package_bytes: package.len() as u64,
            item_count: exported["item_count"]
                .as_u64()
                .context("portable export returned no item count")?,
            attachment_count: exported["attachment_count"]
                .as_u64()
                .context("portable export returned no attachment count")?,
            sources: exported["sources"].clone(),
        });
    }

    let mut uploaded = 0usize;
    let mut present = 0usize;
    let mut results = Vec::with_capacity(plans.len());
    for plan in plans {
        let status = if !request.confirm {
            "pending-confirmation"
        } else {
            let lock = write_lock.context("confirmed replica push requires a cloud write lock")?;
            cloud::validate_library_write_locked(env.backend, &env.key, None)?;
            lock.ensure_held()?;
            if env
                .backend
                .put_if_absent(&plan.object_key, &plan.ciphertext)
                .with_context(|| format!("failed to upload replica `{}`", plan.revision))?
            {
                uploaded += 1;
                "uploaded"
            } else {
                let existing = env.backend.get(&plan.object_key)?.with_context(|| {
                    format!(
                        "replica object for `{}` disappeared after a write conflict",
                        plan.revision
                    )
                })?;
                open_replica(conn, env, &plan.revision, &existing).with_context(|| {
                    format!(
                        "replica `{}` already exists on the remote but does not verify; refusing to overwrite it",
                        plan.revision
                    )
                })?;
                present += 1;
                "present"
            }
        };
        results.push(json!({
            "revision": plan.revision,
            "status": status,
            "object": plan.object_key,
            "bytes": plan.ciphertext.len(),
            "package_bytes": plan.package_bytes,
            "item_count": plan.item_count,
            "attachment_count": plan.attachment_count,
            "sources": plan.sources,
        }));
    }

    Ok(json!({
        "op": "replica_push",
        "remote": env.remote,
        "confirmed": request.confirm,
        "encrypted": true,
        "scope": "revision",
        "format": format_name,
        "version": format_version,
        "results": results,
        "uploaded": uploaded,
        "present": present,
    }))
}

fn pull(conn: &Connection, env: &ReplicaEnv<'_>, request: PullRequest) -> Result<Value> {
    let revisions = validate_revisions(request.revisions)?;
    let mut imported = 0usize;
    let mut already_local = 0usize;
    let mut results = Vec::with_capacity(revisions.len());
    for revision in &revisions {
        if let Some(items) = local_revision(conn, revision)? {
            already_local += 1;
            results.push(json!({
                "revision": revision,
                "status": "local",
                "item_count": items.len(),
                "attachment_count": items.iter().filter(|item| is_attachment(item)).count(),
            }));
            continue;
        }
        let object_key = replica_object_key(&env.key, revision);
        let ciphertext = env.backend.get(&object_key)?.with_context(|| {
            format!(
                "replica `{revision}` is not on the configured remote; push it from the device \
                 that has it"
            )
        })?;
        let (plaintext, verified) = open_replica(conn, env, revision, &ciphertext)?;
        let package = STANDARD.encode(&plaintext);
        // Import is additive and content addressed: it can only create a new
        // immutable revision, never replace one. A forger who also controls the
        // encryption key can still declare `revision` on different items; the
        // computed-hash check below rejects that request, and the forger's
        // payload may remain as an unreferenced revision, so the response must
        // not claim the import was discarded.
        let imported_value =
            portable::execute(conn, json!({"op":"portable_import","package":package}))
                .with_context(|| format!("failed to import replica `{revision}`"))?;
        let saved = imported_value["revision"]
            .as_str()
            .context("portable import returned no revision")?;
        ensure!(
            saved == revision,
            "remote package for `{revision}` contains different items (they hash to `{saved}`); \
             local revisions and views were not replaced"
        );
        imported += 1;
        results.push(json!({
            "revision": revision,
            "status": "imported",
            "item_count": verified["item_count"],
            "attachment_count": verified["attachment_count"],
        }));
    }
    Ok(json!({
        "op": "replica_pull",
        "remote": env.remote,
        "encrypted": true,
        "scope": "revision",
        "results": results,
        "imported": imported,
        "already_local": already_local,
    }))
}

struct PushPlan {
    revision: String,
    object_key: String,
    ciphertext: Vec<u8>,
    package_bytes: u64,
    item_count: u64,
    attachment_count: u64,
    sources: Value,
}

fn validate_revisions(revisions: Vec<String>) -> Result<Vec<String>> {
    ensure!(
        !revisions.is_empty(),
        "`revisions` must not be empty; name the revisions to replicate"
    );
    ensure!(
        revisions.len() <= MAX_REVISIONS_PER_REQUEST,
        "`revisions` has {} entries, over the {MAX_REVISIONS_PER_REQUEST} revision limit",
        revisions.len()
    );
    let mut seen = BTreeSet::new();
    for revision in &revisions {
        require_sha256(revision, "revision")?;
        ensure!(
            seen.insert(revision.clone()),
            "`revisions` repeats revision `{revision}`"
        );
    }
    Ok(revisions)
}

fn local_exists(conn: &Connection, revision: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM studio.revisions WHERE hash = ?1)",
        [revision],
        |row| row.get(0),
    )
    .context("failed to inspect the local revision store")
}

fn local_revision(conn: &Connection, revision: &str) -> Result<Option<Vec<Item>>> {
    if !local_exists(conn, revision)? {
        return Ok(None);
    }
    let items = store::items(conn, revision).with_context(|| {
        format!(
            "local revision `{revision}` exists but failed its integrity check; refusing to \
             replace it with remote content"
        )
    })?;
    Ok(Some(items))
}

fn export_package(conn: &Connection, revision: &str) -> Result<(Vec<u8>, Value)> {
    let exported = portable::execute(conn, json!({"op":"portable_export","revision":revision}))
        .with_context(|| format!("failed to build the portable package for `{revision}`"))?;
    let package = exported["package"]
        .as_str()
        .context("portable export returned no package")?;
    let bytes = STANDARD
        .decode(package)
        .with_context(|| format!("portable package for `{revision}` is not valid base64"))?;
    ensure!(
        bytes.len() as u64 <= MAX_REPLICA_BYTES,
        "replica `{revision}` is {} bytes, over the {MAX_REPLICA_BYTES} byte limit",
        bytes.len()
    );
    Ok((bytes, exported))
}

fn open_replica(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    revision: &str,
    ciphertext: &[u8],
) -> Result<(Vec<u8>, Value)> {
    let id = replica_object_id(&env.key, revision);
    let plaintext = decrypt_object(env, &id, ciphertext)
        .with_context(|| format!("failed to open replica `{revision}`"))?;
    let verified = verify_plaintext(conn, &plaintext)?;
    let declared = verified["revision"]
        .as_str()
        .context("replica package declares no revision")?;
    ensure!(
        declared == revision,
        "remote object for `{revision}` declares revision `{declared}`; refusing it"
    );
    Ok((plaintext, verified))
}

/// Decrypt and verify one replica object for key rotation. Returns the
/// portable plaintext and its validated revision hash; the object id must be
/// derived from `key` and that revision.
pub(crate) fn decrypt_replica_plaintext(
    key: &[u8; 32],
    id: &str,
    ciphertext: &[u8],
) -> Result<(Vec<u8>, String)> {
    ensure!(
        ciphertext.len() as u64 <= MAX_REPLICA_BYTES + 64 * 1024,
        "replica object is too large"
    );
    let plaintext = cloud::decrypt(ciphertext, key, &replica_aad(id)).context(
        "failed to decrypt a replica object; it is corrupt or was written with another library key",
    )?;
    ensure!(
        plaintext.len() as u64 <= MAX_REPLICA_BYTES,
        "replica payload is {} bytes, over the {MAX_REPLICA_BYTES} byte limit",
        plaintext.len()
    );
    let revision = portable::verify_package_bytes(&plaintext)
        .context("replica payload is not a valid portable package")?;
    ensure!(
        replica_object_id(key, &revision) == id,
        "replica object id does not match its revision under this key"
    );
    Ok((plaintext, revision))
}

/// Encrypt one verified replica plaintext for `key` at its derived object key.
pub(crate) fn encrypt_replica_plaintext(
    key: &[u8; 32],
    revision: &str,
    plaintext: &[u8],
) -> Result<(String, Vec<u8>)> {
    let id = replica_object_id(key, revision);
    let ciphertext = cloud::encrypt(plaintext, key, &replica_aad(&id))
        .context("failed to encrypt the replica")?;
    Ok((format!("{PREFIX}{id}.enc"), ciphertext))
}

fn decrypt_object(env: &ReplicaEnv<'_>, id: &str, ciphertext: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        ciphertext.len() as u64 <= MAX_REPLICA_BYTES + 64 * 1024,
        "replica object is too large"
    );
    let plaintext = cloud::decrypt(ciphertext, &env.key, &replica_aad(id)).context(
        "failed to decrypt a replica object; it is corrupt or was written with another library key",
    )?;
    ensure!(
        plaintext.len() as u64 <= MAX_REPLICA_BYTES,
        "replica payload is {} bytes, over the {MAX_REPLICA_BYTES} byte limit",
        plaintext.len()
    );
    Ok(plaintext)
}

fn verify_plaintext(conn: &Connection, plaintext: &[u8]) -> Result<Value> {
    let package = STANDARD.encode(plaintext);
    let verified = portable::execute(conn, json!({"op":"portable_verify","package":package}))
        .context("replica payload is not a valid portable package")?;
    ensure!(
        verified["valid"].as_bool() == Some(true),
        "replica payload is not a valid portable package"
    );
    Ok(verified)
}

fn ensure_upload_allowed_with(policies: &policy::PolicySnapshot, items: &[Item]) -> Result<()> {
    validate_items(items)?;
    let account = policies.account();
    let mut sources = BTreeSet::new();
    let mut attachment_sources = BTreeSet::new();
    for item in items {
        sources.insert(item.source.as_str());
        if is_attachment(item) {
            attachment_sources.insert(item.source.as_str());
        }
    }
    for source in sources {
        match canonical_label(source) {
            Some(canonical_id) => {
                let effective = policies.resolve(&canonical_id);
                ensure!(
                    effective.may_upload(),
                    "session `{source}` is local-only; its revisions are never uploaded"
                );
                ensure!(
                    !(effective.attachments == Attachments::Strip
                        && attachment_sources.contains(source)),
                    "attachment policy for session `{source}` strips attachments; remove \
                     attachment references from the revision before uploading"
                );
            }
            None => ensure!(
                !(account.attachments == Attachments::Strip && attachment_sources.contains(source)),
                "account attachment policy strips attachments; remove attachment references \
                 from the revision before uploading"
            ),
        }
    }
    Ok(())
}

fn canonical_label(source: &str) -> Option<String> {
    if uuid::Uuid::parse_str(source).is_ok_and(|parsed| parsed.to_string() == source) {
        return Some(source.to_string());
    }
    let (provider, session_id) = source.split_once('/')?;
    if provider.is_empty() || session_id.is_empty() || session_id.contains('/') {
        return None;
    }
    Some(global_session_id_for(provider, session_id))
}

fn is_attachment(item: &Item) -> bool {
    item.value.get("kind").and_then(Value::as_str) == Some("attachment")
}

pub(crate) fn replica_object_id(key: &[u8; 32], revision: &str) -> String {
    let mut material = Vec::with_capacity(OBJECT_ID_TAG.len() + key.len() + 1 + revision.len());
    material.extend_from_slice(OBJECT_ID_TAG);
    material.extend_from_slice(key);
    material.push(0);
    material.extend_from_slice(revision.as_bytes());
    attachment_hash(&material)
}

pub(super) fn replica_object_key(key: &[u8; 32], revision: &str) -> String {
    format!("{PREFIX}{}.enc", replica_object_id(key, revision))
}

pub(crate) fn replica_aad(id: &str) -> String {
    format!("{AAD_TAG}:{id}")
}

pub(crate) fn parse_object_id(object_key: &str) -> Result<&str> {
    let name = object_key
        .strip_prefix(PREFIX)
        .with_context(|| format!("`{object_key}` is not a replica object key"))?;
    let id = name
        .strip_suffix(".enc")
        .with_context(|| format!("replica object `{object_key}` has no .enc suffix"))?;
    require_sha256(id, "replica object id")?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory database");
        store::init(&conn).expect("initialize the studio store");
        conn
    }

    fn hex(byte: u8) -> String {
        format!("{byte:02x}").repeat(32)
    }

    fn message(source: &str, revision: &str, index: u64, text: &str) -> Item {
        Item {
            source: source.to_string(),
            revision: revision.to_string(),
            index,
            kind: "event".to_string(),
            record_ref: None,
            value: json!({
                "kind": "message",
                "role": "user",
                "text": text,
                "at": null,
            }),
        }
    }

    fn attachment_item(source: &str, revision: &str) -> Item {
        Item {
            source: source.to_string(),
            revision: revision.to_string(),
            index: 1,
            kind: "event".to_string(),
            record_ref: None,
            value: json!({
                "kind": "attachment",
                "media_type": "image/png",
                "name": "shot.png",
                "at": null,
                "hash": hex(9),
                "bytes": 4,
            }),
        }
    }

    fn seed(conn: &Connection, items: &[Item]) -> String {
        store::save(conn, items).expect("save the seed revision")
    }

    fn test_env<'a>(backend: &'a LocalDirBackend, remote: String) -> ReplicaEnv<'a> {
        ReplicaEnv {
            backend,
            key: [7_u8; 32],
            device_id: "test-device".to_string(),
            remote,
            include_attachments: true,
        }
    }

    fn run(conn: &Connection, env: &ReplicaEnv<'_>, request: Value) -> Value {
        execute_with_env(conn, env, request).expect("replica request")
    }

    fn run_err(conn: &Connection, env: &ReplicaEnv<'_>, request: Value) -> String {
        format!(
            "{:#}",
            execute_with_env(conn, env, request).expect_err("replica request must fail")
        )
    }

    #[test]
    fn restore_metadata_is_explicit_idempotent_and_preserves_conflicting_views() {
        let home = tempfile::tempdir().expect("remote");
        let backend = LocalDirBackend::new(home.path().to_path_buf());
        let env = test_env(&backend, "fixture".into());
        let from = test_conn();
        let to = test_conn();
        let rev = seed(&from, &[message("claude/example", &hex(1), 1, "draft")]);
        for name in ["alpha", "work"] {
            store::move_head(&from, name, None, Some(&rev), "show").expect("name source");
        }
        crate::studio::execute(
            &from,
            json!({"op":"checkpoint","revision":rev,"name":"start"}),
        )
        .expect("source checkpoint");
        crate::studio::execute(
            &from,
            json!({"op":"mark","revision":rev,"index":1,"kind":"comment","label":"private note"}),
        )
        .expect("source comment");
        let planned = run(&from, &env, json!({"op":"replica_snapshot","revision":rev}));
        assert!(backend.list("replica/").expect("list remote").is_empty());
        let sent = run(
            &from,
            &env,
            json!({"op":"replica_snapshot","revision":rev,"confirm":true}),
        );
        assert_eq!(sent["snapshot"], planned["snapshot"]);
        let listed = run(&to, &env, json!({"op":"replica_snapshots"}));
        assert_eq!(listed["snapshots"][0]["snapshot"], sent["snapshot"]);
        let snapshot = &sent["snapshot"];
        let preview = run(
            &to,
            &env,
            json!({"op":"replica_restore","snapshot":snapshot}),
        );
        assert_eq!(preview["applied"], false);
        assert!(!local_exists(&to, &rev).expect("not downloaded"));
        let other = seed(&to, &[message("claude/local", &hex(2), 1, "local")]);
        store::move_head(&to, "work", None, Some(&other), "show").expect("local name");
        let error = run_err(
            &to,
            &env,
            json!({"op":"replica_restore","snapshot":snapshot,"apply":true}),
        );
        assert!(error.contains("prefix"), "{error}");
        let views = store::list(&to, "views", None).expect("preserved views");
        assert_eq!(views.as_array().expect("views").len(), 1);
        assert_eq!(views[0]["revision"], other);
        let apply =
            json!({"op":"replica_restore","snapshot":snapshot,"prefix":"remote/","apply":true});
        assert_eq!(run(&to, &env, apply.clone())["restored"], 4);
        assert_eq!(run(&to, &env, apply)["restored"], 0);
        assert_eq!(
            crate::studio::marks(&to, &rev).expect("marks")[0]["label"],
            "private note"
        );
        assert_eq!(
            store::list(&to, "checkpoints", None).expect("checkpoints")[0]["name"],
            "remote/start"
        );
    }

    fn rewrite_declared_revision(package: &[u8], revision: &str) -> Vec<u8> {
        let mut envelope: Value = serde_json::from_slice(package).expect("parse the envelope");
        envelope["body"]["revision"] = Value::String(revision.to_string());
        let canonical = serde_json::to_vec(&envelope["body"]).expect("serialize the portable body");
        envelope["checksum"] = Value::String(attachment_hash(&canonical));
        serde_json::to_vec(&envelope).expect("serialize the envelope")
    }

    #[test]
    fn push_plans_then_uploads_and_pull_imports() {
        let source = test_conn();
        let revision = seed(&source, &[message("session-a", &hex(1), 1, "hello")]);
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let env = test_env(&backend, format!("file://{}", directory.path().display()));

        let plan = run(
            &source,
            &env,
            json!({"op":"replica_push","revisions":[revision]}),
        );
        assert_eq!(plan["confirmed"], false);
        assert_eq!(plan["uploaded"], 0);
        assert_eq!(plan["results"][0]["status"], "pending-confirmation");
        assert!(
            backend.list(PREFIX).expect("list objects").is_empty(),
            "a plan must not write to the remote"
        );

        let pushed = run(
            &source,
            &env,
            json!({"op":"replica_push","revisions":[revision],"confirm":true}),
        );
        assert_eq!(pushed["uploaded"], 1);
        assert_eq!(pushed["results"][0]["status"], "uploaded");
        assert_eq!(pushed["results"][0]["revision"], revision);
        let exported =
            portable::execute(&source, json!({"op":"portable_export","revision":revision}))
                .expect("export the same revision");
        assert_eq!(pushed["format"], exported["format"]);
        assert_eq!(pushed["version"], exported["version"]);

        let again = run(
            &source,
            &env,
            json!({"op":"replica_push","revisions":[revision],"confirm":true}),
        );
        assert_eq!(again["uploaded"], 0);
        assert_eq!(again["present"], 1);

        let listed = run(&source, &env, json!({"op":"replica_list"}));
        assert_eq!(listed["count"], 1);
        assert_eq!(listed["replicas"][0]["revision"], revision);
        assert_eq!(listed["replicas"][0]["local"], true);

        let status = run(&source, &env, json!({"op":"replica_status"}));
        assert_eq!(status["replicas"], 1);
        assert_eq!(status["local_revisions"], 1);

        let target = test_conn();
        let pulled = run(
            &target,
            &env,
            json!({"op":"replica_pull","revisions":[revision]}),
        );
        assert_eq!(pulled["imported"], 1);
        assert_eq!(pulled["results"][0]["status"], "imported");
        let items = store::items(&target, &revision).expect("imported revision");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].value["text"], "hello");

        let second = run(
            &target,
            &env,
            json!({"op":"replica_pull","revisions":[revision]}),
        );
        assert_eq!(second["already_local"], 1);
        assert_eq!(second["results"][0]["status"], "local");
    }

    #[test]
    fn local_only_revisions_are_never_uploaded() {
        let conn = test_conn();
        let canonical = global_session_id_for("claude", "private-run");
        let revision = seed(&conn, &[message(&canonical, &hex(2), 1, "secret")]);
        let target = policy::Target {
            canonical_id: canonical.clone(),
            provider: "claude".to_string(),
            session_id: "private-run".to_string(),
            local: true,
            offloaded: false,
        };
        policy::save(
            &conn,
            &target,
            policy::PolicyFields {
                sync: Some(policy::SyncMode::LocalOnly),
                ..policy::PolicyFields::default()
            },
            0,
        )
        .expect("store the local-only policy");

        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let env = test_env(&backend, format!("file://{}", directory.path().display()));
        let error = run_err(
            &conn,
            &env,
            json!({"op":"replica_push","revisions":[revision],"confirm":true}),
        );
        assert!(error.contains("local-only"), "{error}");
        assert!(
            backend.list(PREFIX).expect("list objects").is_empty(),
            "a local-only revision must not reach the backend"
        );
    }

    #[test]
    fn attachment_strip_policy_blocks_upload() {
        let conn = test_conn();
        let revision = seed(&conn, &[attachment_item("session-a", &hex(3))]);
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let mut env = test_env(&backend, format!("file://{}", directory.path().display()));
        env.include_attachments = false;
        let error = run_err(
            &conn,
            &env,
            json!({"op":"replica_push","revisions":[revision],"confirm":true}),
        );
        assert!(error.contains("strips attachments"), "{error}");
        assert!(backend.list(PREFIX).expect("list objects").is_empty());

        let canonical = global_session_id_for("claude", "stripped");
        let revision = seed(&conn, &[attachment_item(&canonical, &hex(4))]);
        let target = policy::Target {
            canonical_id: canonical.clone(),
            provider: "claude".to_string(),
            session_id: "stripped".to_string(),
            local: true,
            offloaded: false,
        };
        policy::save(
            &conn,
            &target,
            policy::PolicyFields {
                attachments: Some(Attachments::Strip),
                ..policy::PolicyFields::default()
            },
            0,
        )
        .expect("store the strip policy");
        let env = test_env(&backend, format!("file://{}", directory.path().display()));
        let error = run_err(
            &conn,
            &env,
            json!({"op":"replica_push","revisions":[revision],"confirm":true}),
        );
        assert!(error.contains("strips attachments"), "{error}");
    }

    #[test]
    fn pull_rejects_tampered_or_forged_objects() {
        let source = test_conn();
        let first = seed(&source, &[message("session-a", &hex(5), 1, "first")]);
        let second = seed(&source, &[message("session-a", &hex(6), 1, "second")]);
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let env = test_env(&backend, format!("file://{}", directory.path().display()));
        for revision in [&first, &second] {
            run(
                &source,
                &env,
                json!({"op":"replica_push","revisions":[revision],"confirm":true}),
            );
        }

        let first_key = replica_object_key(&env.key, &first);
        let second_key = replica_object_key(&env.key, &second);

        backend
            .put(&first_key, b"not an envelope")
            .expect("corrupt the remote object");
        let target = test_conn();
        let error = run_err(
            &target,
            &env,
            json!({"op":"replica_pull","revisions":[first]}),
        );
        assert!(
            error.contains("decrypt") || error.contains("open replica"),
            "{error}"
        );
        assert!(
            store::items(&target, &first).is_err(),
            "tampered content must not create the local revision"
        );

        let second_ciphertext = backend
            .get(&second_key)
            .expect("read the second object")
            .expect("second object");
        let second_package = {
            let id = replica_object_id(&env.key, &second);
            decrypt_object(&env, &id, &second_ciphertext).expect("decrypt the second replica")
        };
        let foreign = cloud::encrypt(
            &second_package,
            &env.key,
            &replica_aad(&replica_object_id(&env.key, &first)),
        )
        .expect("encrypt the foreign payload under the first object id");
        backend.put(&first_key, &foreign).expect("swap the object");
        let error = run_err(
            &target,
            &env,
            json!({"op":"replica_pull","revisions":[first]}),
        );
        assert!(error.contains("declares revision"), "{error}");
        assert!(store::items(&target, &first).is_err());

        let forged = rewrite_declared_revision(&second_package, &first);
        let forged = cloud::encrypt(
            &forged,
            &env.key,
            &replica_aad(&replica_object_id(&env.key, &first)),
        )
        .expect("encrypt the forged payload");
        backend
            .put(&first_key, &forged)
            .expect("install forged payload");
        let error = run_err(
            &target,
            &env,
            json!({"op":"replica_pull","revisions":[first]}),
        );
        assert!(error.contains("different items"), "{error}");
        assert!(
            store::items(&target, &first).is_err(),
            "forged content must not replace or create the local revision"
        );
    }

    #[test]
    fn pull_never_touches_an_existing_local_revision() {
        let conn = test_conn();
        let revision = seed(&conn, &[message("session-a", &hex(7), 1, "local truth")]);
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let env = test_env(&backend, format!("file://{}", directory.path().display()));
        run(
            &conn,
            &env,
            json!({"op":"replica_push","revisions":[revision],"confirm":true}),
        );
        let object_key = replica_object_key(&env.key, &revision);
        backend
            .put(&object_key, b"corrupt remote copy")
            .expect("corrupt the remote object");

        let pulled = run(
            &conn,
            &env,
            json!({"op":"replica_pull","revisions":[revision]}),
        );
        assert_eq!(pulled["already_local"], 1);
        assert_eq!(pulled["results"][0]["status"], "local");
        let items = store::items(&conn, &revision).expect("local revision survives");
        assert_eq!(items[0].value["text"], "local truth");
    }

    #[test]
    fn pull_reports_a_missing_revision_and_rejects_unknown_requests() {
        let conn = test_conn();
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let env = test_env(&backend, format!("file://{}", directory.path().display()));
        let error = run_err(
            &conn,
            &env,
            json!({"op":"replica_pull","revisions":[hex(9)]}),
        );
        assert!(error.contains("not on the configured remote"), "{error}");

        let error = run_err(&conn, &env, json!({"op":"replica_everything"}));
        assert!(error.contains("unknown replica operation"), "{error}");
        let error = run_err(&conn, &env, json!({"op":"replica_list","verbose":true}));
        assert!(error.contains("unknown field"), "{error}");
        let error = run_err(
            &conn,
            &env,
            json!({"op":"replica_push","revisions":[],"confirm":true}),
        );
        assert!(error.contains("must not be empty"), "{error}");
    }
}
