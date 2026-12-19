//! Opt-in cross-device organization sync for Studio views, checkpoints,
//! annotations, and library organization.
//!
//! # Scope
//!
//! Disabled by default. `replica_org_enable` with `confirm: true` stores a
//! local opt-in; automatic cloud push/pull hooks and the explicit
//! `replica_org_push` / `replica_org_pull` operations then synchronize:
//!
//! - named views and their full timeline history (including undo/redo heads);
//! - named checkpoints;
//! - annotations (`pin`, `bookmark`, `fold`, and opt-in `comment`);
//! - library archive/trash states, collections, rules, and explicit members.
//!
//! Revision content referenced by synced metadata is copied through the
//! existing encrypted replica objects, but only when the local drive policy
//! allows it. `local-only` sessions and attachment-stripped revisions are
//! reported as blocked and never uploaded; private comments are withheld
//! unless `include_comments` is enabled.
//!
//! # Conflict model
//!
//! Every change is an immutable operation in a per-instance log with a causal
//! context (version vector) and a monotonic wall clock. Device documents live
//! under `replica/org/v1/<opaque-id>.enc`, encrypted with the library key and
//! bound to the object id with AES-GCM associated data. Merging is idempotent
//! and commutative: operations are unioned by id, concurrent maximal changes
//! to the same key are retained as a conflict with both candidates, and a
//! concurrent delete beats a stale or offline set so an old device cannot
//! resurrect deleted content. A change authored after observing a tombstone
//! (or an explicit `replica_org_resolve`) is causally after it and wins.
//!
//! # Requests
//!
//! ```json
//! {"op":"replica_org_status"}
//! {"op":"replica_org_preview","direction":"sync"}
//! {"op":"replica_org_enable","enabled":true,"include_comments":false,"confirm":true}
//! {"op":"replica_org_push","confirm":true}
//! {"op":"replica_org_pull","confirm":true}
//! {"op":"replica_org_resolve","key":"view:work","choose":"<op-id>"}
//! {"op":"replica_org_resolve","key":"mark:<revision>:1:pin","action":"delete"}
//! ```
//!
//! `replica_org_push` and `replica_org_pull` without `confirm: true` return
//! the same plan as `replica_org_preview` and write nothing. Manual
//! `replica_snapshot` / `replica_restore` backups remain separate operations.
//!
//! # Response contract (CLI `sivtr studio --file` / Web request bridge)
//!
//! ```json
//! {"op":"replica_org_enable","confirmed":true,"enabled":true,
//!  "include_comments":false,"instance_id":"<uuid>","changed":true}
//! {"op":"replica_org_preview","preview":true,"writes":false,
//!  "local_ops":{"pending":3,"total":3},
//!  "local_changes":[{"key":"view:work","action":"set"}],
//!  "would_apply":[{"key":"view:work","action":"set"}],
//!  "conflicts":[],"blocked":[],
//!  "withheld":{"comments":1,"local_only":0},
//!  "revisions":{"to_upload":["<sha256>"],"present":[],"to_download":[],
//!               "missing_remote":[],"blocked":[]},
//!  "document":{"would_write":true}}
//! {"op":"replica_org_push","confirmed":true,"writes":true,
//!  "local_ops":{"created":3,"total":3},"remote_ops":{"loaded":0,"new":0},
//!  "merged":{"keys":3,"applied":0,"conflicts":0},"counts":{
//!    "views":1,"checkpoints":1,"marks":1,"library_states":0,
//!    "collections":0,"collection_members":0},
//!  "blocked":[{"key":"view:secret","reason":"... local-only ...",
//!              "revisions":["<sha256>"]}],
//!  "conflicts":[{"key":"view:work","kind":"concurrent_update",
//!    "effective":{"action":"set","value":{}},
//!    "candidates":[{"op":"<instance>:2","action":"set","value":{}},
//!                  {"op":"<other>:1","action":"set","value":{}}]}],
//!  "revisions":{"uploaded":1,"present":0,"pulled":0,"missing_remote":[],
//!               "blocked":[{"revision":"<sha256>","reason":"..."}]},
//!  "objects":{"remote":1,"written":1,"unchanged":false}}
//! {"op":"replica_org_pull","confirmed":true,"writes":true,
//!  "merged":{"applied":1,"conflicts":0},
//!  "revisions":{"pulled":1},"objects":{"remote":1,"written":0}}
//! {"op":"replica_org_resolve","key":"view:work","resolved":true,
//!  "action":"set","applied":1,"conflicts":[]}
//! ```
//!
//! CLI example:
//! `sivtr studio --file org-push.json` where `org-push.json` contains
//! `{"op":"replica_org_push","confirm":true}`. Conflict resolution can pass
//! a candidate id from `conflicts[].candidates[].op` via `choose`, or
//! `action: "delete"` / `action: "set", value: {...}`. A collection name
//! collision uses `key: "collection_name:<name>"`; resolve it by renaming
//! or deleting one collection key with `action: "set"` / `"delete"`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::super::library::org as library_org;
use super::super::require_sha256;
use super::{cloud, store, ReplicaEnv};
use crate::session::attachment_hash;
use crate::studio::drive::policy::{AccountPolicy, PolicySnapshot};

const DOC_FORMAT: &str = "sivtr.studio.org";
const ORG_VERSION: u32 = 1;
const AAD_TAG: &str = "sivtr-replica-org-v1";
const OBJECT_ID_TAG: &[u8] = b"sivtr-replica-org-instance-v1";
const MAX_DOC_BYTES: usize = 4 * 1024 * 1024;
const MAX_DOC_CIPHERTEXT: usize = MAX_DOC_BYTES + 64 * 1024;
const MAX_OPS_PER_DOC: usize = 20_000;
const MAX_TOTAL_OPS: usize = 50_000;
const MAX_REMOTE_OBJECTS: usize = 1_024;
const MAX_KEY_BYTES: usize = 1_024;
const MAX_LABEL_BYTES: usize = 64 * 1024;
const MAX_VIEW_REVISIONS: usize = 1_024;
const REVISION_BATCH: usize = 16;

const META_ENABLED: &str = "enabled";
const META_INCLUDE_COMMENTS: &str = "include_comments";
const META_INSTANCE: &str = "instance_id";
const META_VECTOR: &str = "seen_vector";
const META_MAX_WALL: &str = "max_wall_ms";
const META_LAST_PUSH_DIGEST: &str = "last_push_digest";
const META_LAST_PUSH: &str = "last_push_at";
const META_LAST_PULL: &str = "last_pull_at";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enable {
    enabled: bool,
    #[serde(default)]
    include_comments: Option<bool>,
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewRequest {
    #[serde(default)]
    direction: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrgPushRequest {
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrgPullRequest {
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resolve {
    key: String,
    #[serde(default)]
    choose: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    value: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OrgAction {
    Set,
    Delete,
}

impl OrgAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Delete => "delete",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OrgOp {
    instance: String,
    seq: u64,
    wall_ms: u64,
    key: String,
    action: OrgAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
    #[serde(default)]
    deps: BTreeMap<String, u64>,
}

impl OrgOp {
    fn id(&self) -> String {
        format!("{}:{}", self.instance, self.seq)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OrgDocument {
    format: String,
    version: u32,
    instance: String,
    device: String,
    updated_ms: u64,
    ops: Vec<OrgOp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewValue {
    name: String,
    revisions: Vec<String>,
    head: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckpointValue {
    name: String,
    revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkValue {
    revision: String,
    index: u64,
    kind: String,
    label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryStateValue {
    session_id: String,
    state: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CollectionValue {
    id: String,
    name: String,
    description: String,
    rules: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CollectionMemberValue {
    collection_id: String,
    session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct BlockedEntry {
    key: String,
    reason: String,
    revisions: Vec<String>,
}

enum KeyKind<'a> {
    View(&'a str),
    Checkpoint(&'a str),
    Mark {
        revision: &'a str,
        index: u64,
        kind: &'a str,
    },
    LibraryState(&'a str),
    Collection(&'a str),
    CollectionMember {
        collection: &'a str,
        session: &'a str,
    },
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn next_wall(last: &mut u64, now: u64) -> u64 {
    let next = now.max(last.saturating_add(1));
    *last = next;
    next
}

fn is_canonical_uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|parsed| parsed.to_string() == value)
}

fn validate_view_name(name: &str, context: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control),
        "{context} name `{name}` is invalid"
    );
    Ok(())
}

fn validate_instance(value: &str, context: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        "{context} `{value}` is invalid"
    );
    Ok(())
}

fn parse_key(key: &str) -> Result<KeyKind<'_>> {
    ensure!(
        !key.is_empty() && key.len() <= MAX_KEY_BYTES,
        "invalid organization sync key"
    );
    if let Some(name) = key.strip_prefix("view:") {
        validate_view_name(name, "view")?;
        return Ok(KeyKind::View(name));
    }
    if let Some(name) = key.strip_prefix("checkpoint:") {
        validate_view_name(name, "checkpoint")?;
        return Ok(KeyKind::Checkpoint(name));
    }
    if let Some(rest) = key.strip_prefix("mark:") {
        let mut parts = rest.splitn(3, ':');
        let revision = parts.next().context("mark key is missing its revision")?;
        let index_text = parts.next().context("mark key is missing its index")?;
        let kind = parts.next().context("mark key is missing its kind")?;
        require_sha256(revision, "mark revision")?;
        let index: u64 = index_text
            .parse()
            .context("mark key index is not a positive integer")?;
        ensure!(index > 0, "mark key index must be positive");
        ensure!(
            matches!(kind, "pin" | "bookmark" | "comment" | "fold"),
            "unknown annotation `{kind}`"
        );
        return Ok(KeyKind::Mark {
            revision,
            index,
            kind,
        });
    }
    if let Some(session) = key.strip_prefix("library_state:") {
        ensure!(
            is_canonical_uuid(session),
            "library state key must carry a canonical session id"
        );
        return Ok(KeyKind::LibraryState(session));
    }
    if let Some(rest) = key.strip_prefix("collection_member:") {
        let (collection, session) = rest
            .split_once(':')
            .context("collection member key is missing its session")?;
        ensure!(
            is_canonical_uuid(collection) && is_canonical_uuid(session),
            "collection member key must carry canonical ids"
        );
        return Ok(KeyKind::CollectionMember {
            collection,
            session,
        });
    }
    if let Some(id) = key.strip_prefix("collection:") {
        ensure!(
            is_canonical_uuid(id),
            "collection key must carry a canonical collection id"
        );
        return Ok(KeyKind::Collection(id));
    }
    bail!("unknown organization sync key `{key}`")
}

fn is_comment_key(key: &str) -> bool {
    matches!(
        parse_key(key),
        Ok(KeyKind::Mark {
            kind: "comment",
            ..
        })
    )
}

fn key_session(key: &str) -> Option<&str> {
    match parse_key(key).ok()? {
        KeyKind::LibraryState(session) => Some(session),
        KeyKind::CollectionMember { session, .. } => Some(session),
        _ => None,
    }
}

fn normalize_value(key: &str, value: &Value) -> Result<Value> {
    match parse_key(key)? {
        KeyKind::View(name) => {
            let parsed: ViewValue =
                serde_json::from_value(value.clone()).context("invalid view value")?;
            ensure!(
                parsed.name == name,
                "view value name does not match its key"
            );
            ensure!(
                !parsed.revisions.is_empty() && parsed.revisions.len() <= MAX_VIEW_REVISIONS,
                "view timeline must contain 1..{MAX_VIEW_REVISIONS} revisions"
            );
            for revision in &parsed.revisions {
                require_sha256(revision, "view revision")?;
            }
            ensure!(
                parsed.head >= 1 && parsed.head <= parsed.revisions.len(),
                "view head is outside its timeline"
            );
            serde_json::to_value(parsed).context("failed to encode the view value")
        }
        KeyKind::Checkpoint(name) => {
            let parsed: CheckpointValue =
                serde_json::from_value(value.clone()).context("invalid checkpoint value")?;
            ensure!(
                parsed.name == name,
                "checkpoint value name does not match its key"
            );
            require_sha256(&parsed.revision, "checkpoint revision")?;
            serde_json::to_value(parsed).context("failed to encode the checkpoint value")
        }
        KeyKind::Mark {
            revision,
            index,
            kind,
        } => {
            let parsed: MarkValue =
                serde_json::from_value(value.clone()).context("invalid mark value")?;
            ensure!(
                parsed.revision == revision && parsed.index == index && parsed.kind == kind,
                "mark value does not match its key"
            );
            ensure!(
                matches!(kind, "pin" | "bookmark" | "comment" | "fold"),
                "unknown annotation `{kind}`"
            );
            ensure!(
                parsed.label.len() <= MAX_LABEL_BYTES,
                "mark label exceeds the {MAX_LABEL_BYTES} byte limit"
            );
            serde_json::to_value(parsed).context("failed to encode the mark value")
        }
        KeyKind::LibraryState(session) => {
            let parsed: LibraryStateValue =
                serde_json::from_value(value.clone()).context("invalid library state value")?;
            ensure!(
                parsed.session_id == session,
                "library state value does not match its key"
            );
            ensure!(
                matches!(parsed.state.as_str(), "archived" | "trashed"),
                "unknown library state `{}`; expected archived or trashed",
                parsed.state
            );
            serde_json::to_value(parsed).context("failed to encode the library state value")
        }
        KeyKind::Collection(id) => {
            let parsed: CollectionValue =
                serde_json::from_value(value.clone()).context("invalid collection value")?;
            ensure!(
                parsed.id == id,
                "collection value id does not match its key"
            );
            let validated =
                library_org::validate_collection(&parsed.name, &parsed.description, &parsed.rules)
                    .context("invalid collection value")?;
            let normalized = CollectionValue {
                id: parsed.id,
                name: validated.name,
                description: validated.description,
                rules: validated.rules_values,
            };
            serde_json::to_value(normalized).context("failed to encode the collection value")
        }
        KeyKind::CollectionMember {
            collection,
            session,
        } => {
            let parsed: CollectionMemberValue =
                serde_json::from_value(value.clone()).context("invalid collection member value")?;
            ensure!(
                parsed.collection_id == collection && parsed.session_id == session,
                "collection member value does not match its key"
            );
            serde_json::to_value(parsed).context("failed to encode the collection member value")
        }
    }
}

fn validate_and_normalize_op(op: &mut OrgOp) -> Result<()> {
    validate_instance(&op.instance, "organization sync instance")?;
    ensure!(
        op.seq > 0,
        "organization sync operation sequence must be positive"
    );
    ensure!(
        op.wall_ms > 0,
        "organization sync operation timestamp is invalid"
    );
    let _ = parse_key(&op.key)?;
    ensure!(
        op.deps.len() <= 1_024,
        "organization sync operation has too many causal dependencies"
    );
    for (instance, seq) in &op.deps {
        validate_instance(instance, "dependency instance")?;
        ensure!(*seq > 0, "dependency sequence must be positive");
    }
    match op.action {
        OrgAction::Set => {
            let value = op
                .value
                .as_ref()
                .context("set operation must carry a value")?;
            op.value = Some(normalize_value(&op.key, value)?);
        }
        OrgAction::Delete => {
            ensure!(
                op.value.is_none(),
                "delete operation must not carry a value"
            );
        }
    }
    Ok(())
}

fn key_revisions(key: &str, value: &Value) -> Result<Vec<String>> {
    match parse_key(key)? {
        KeyKind::View(_) => {
            let parsed: ViewValue =
                serde_json::from_value(value.clone()).context("invalid view value")?;
            Ok(parsed.revisions)
        }
        KeyKind::Checkpoint(_) => {
            let parsed: CheckpointValue =
                serde_json::from_value(value.clone()).context("invalid checkpoint value")?;
            Ok(vec![parsed.revision])
        }
        KeyKind::Mark { revision, .. } => {
            let parsed: MarkValue =
                serde_json::from_value(value.clone()).context("invalid mark value")?;
            ensure!(
                parsed.revision == revision,
                "mark value does not match its key"
            );
            Ok(vec![parsed.revision])
        }
        KeyKind::LibraryState(_) | KeyKind::Collection(_) | KeyKind::CollectionMember { .. } => {
            Ok(Vec::new())
        }
    }
}

fn org_object_id(key: &[u8; 32], instance: &str) -> String {
    let mut material = Vec::with_capacity(OBJECT_ID_TAG.len() + key.len() + 1 + instance.len());
    material.extend_from_slice(OBJECT_ID_TAG);
    material.extend_from_slice(key);
    material.push(0);
    material.extend_from_slice(instance.as_bytes());
    attachment_hash(&material)
}

fn org_object_key(key: &[u8; 32], instance: &str) -> String {
    format!("{}{}.enc", super::ORG_PREFIX, org_object_id(key, instance))
}

fn org_aad(id: &str) -> String {
    format!("{AAD_TAG}:{id}")
}

/// Validate one organization sync document and return its plaintext bytes.
pub(crate) fn decrypt_org_document(
    key: &[u8; 32],
    object_key: &str,
    ciphertext: &[u8],
) -> Result<(String, Vec<u8>)> {
    let id = parse_org_object_key(object_key)?;
    ensure!(
        ciphertext.len() <= MAX_DOC_CIPHERTEXT,
        "organization sync object is too large"
    );
    let plaintext = cloud::decrypt(ciphertext, key, &org_aad(id)).context(
        "failed to decrypt an organization sync object; it is corrupt or was \
         written with another library key",
    )?;
    ensure!(
        plaintext.len() <= MAX_DOC_BYTES,
        "organization sync document is too large"
    );
    let doc: OrgDocument = serde_json::from_slice(&plaintext)
        .context("organization sync object is not a valid organization document")?;
    ensure!(
        doc.format == DOC_FORMAT && doc.version == ORG_VERSION,
        "unsupported organization sync document format"
    );
    ensure!(
        is_canonical_uuid(&doc.instance),
        "organization sync document has an invalid instance id"
    );
    ensure!(
        !doc.device.trim().is_empty()
            && doc.device.len() <= 256
            && !doc.device.chars().any(char::is_control),
        "organization sync document has an invalid device label"
    );
    ensure!(
        org_object_id(key, &doc.instance) == id,
        "organization sync object instance does not match its object id"
    );
    ensure!(
        doc.ops.len() <= MAX_OPS_PER_DOC,
        "organization sync document has too many operations"
    );
    let mut seen: BTreeMap<String, OrgOp> = BTreeMap::new();
    for mut op in doc.ops {
        validate_and_normalize_op(&mut op)?;
        ensure!(
            op.instance == doc.instance,
            "organization sync operation belongs to another instance"
        );
        let op_id = op.id();
        match seen.get(&op_id) {
            Some(existing) => ensure!(
                existing == &op,
                "organization sync contains conflicting operation `{op_id}`"
            ),
            None => {
                seen.insert(op_id, op);
            }
        }
    }
    Ok((doc.instance, plaintext))
}

/// Encrypt one verified organization document plaintext under `key` at the
/// object key derived from its instance id.
pub(crate) fn encrypt_org_document(
    key: &[u8; 32],
    instance: &str,
    plaintext: &[u8],
) -> Result<(String, Vec<u8>)> {
    validate_instance(instance, "organization sync instance")?;
    let id = org_object_id(key, instance);
    let ciphertext = cloud::encrypt(plaintext, key, &org_aad(&id))
        .context("failed to encrypt the organization sync document")?;
    Ok((format!("{}{}.enc", super::ORG_PREFIX, id), ciphertext))
}

pub(crate) fn parse_org_object_key(key: &str) -> Result<&str> {
    let name = key
        .strip_prefix(super::ORG_PREFIX)
        .with_context(|| format!("`{key}` is not an organization sync object key"))?;
    let id = name
        .strip_suffix(".enc")
        .with_context(|| format!("organization sync object `{key}` has no .enc suffix"))?;
    require_sha256(id, "organization sync object id")?;
    Ok(id)
}

fn ensure_schema(conn: &Connection) -> Result<()> {
    store::init(conn).context("failed to initialize the studio revision store")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS studio.studio_org_meta (
             key   TEXT PRIMARY KEY,
             value TEXT NOT NULL
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS studio.studio_org_ops (
             id       TEXT PRIMARY KEY,
             instance TEXT NOT NULL,
             seq      INTEGER NOT NULL,
             wall_ms  INTEGER NOT NULL,
             key      TEXT NOT NULL,
             action   TEXT NOT NULL CHECK (action IN ('set', 'delete')),
             value    TEXT,
             deps     TEXT NOT NULL,
             UNIQUE (instance, seq)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS studio.org_ops_key ON studio_org_ops(key);
         CREATE TABLE IF NOT EXISTS studio.studio_org_projection (
             key   TEXT PRIMARY KEY,
             value TEXT NOT NULL
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS studio.studio_org_conflicts (
             key     TEXT PRIMARY KEY,
             payload TEXT NOT NULL
         ) WITHOUT ROWID;",
    )
    .context("failed to create the studio organization sync schema")
}

fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM studio.studio_org_meta WHERE key = ?1",
        [key],
        |row| row.get(0),
    )
    .optional()
    .context("failed to read organization sync metadata")
}

fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO studio.studio_org_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .context("failed to write organization sync metadata")?;
    Ok(())
}

fn meta_bool(conn: &Connection, key: &str) -> Result<bool> {
    Ok(meta_get(conn, key)?.as_deref() == Some("1"))
}

pub(super) fn enabled(conn: &Connection) -> Result<bool> {
    let attached: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_database_list WHERE name = 'studio')",
            [],
            |row| row.get(0),
        )
        .context("failed to inspect attached studio database")?;
    if !attached {
        return Ok(false);
    }
    let table: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM studio.sqlite_master
             WHERE type = 'table' AND name = 'studio_org_meta')",
            [],
            |row| row.get(0),
        )
        .context("failed to inspect the organization sync schema")?;
    if !table {
        return Ok(false);
    }
    meta_bool(conn, META_ENABLED)
}

fn instance_id(conn: &Connection, create: bool) -> Result<Option<String>> {
    if let Some(id) = meta_get(conn, META_INSTANCE)? {
        validate_instance(&id, "organization sync instance")?;
        return Ok(Some(id));
    }
    if !create {
        return Ok(None);
    }
    let id = uuid::Uuid::now_v7().to_string();
    meta_set(conn, META_INSTANCE, &id)?;
    Ok(Some(id))
}

fn load_vector(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    match meta_get(conn, META_VECTOR)? {
        Some(raw) => serde_json::from_str(&raw).context("invalid organization sync causal vector"),
        None => Ok(BTreeMap::new()),
    }
}

fn load_max_wall(conn: &Connection) -> Result<u64> {
    match meta_get(conn, META_MAX_WALL)? {
        Some(raw) => raw
            .parse()
            .context("invalid organization sync logical clock"),
        None => Ok(0),
    }
}

fn merge_knowledge(target: &mut BTreeMap<String, u64>, source: BTreeMap<String, u64>) {
    for (instance, seq) in source {
        target
            .entry(instance)
            .and_modify(|current| *current = (*current).max(seq))
            .or_insert(seq);
    }
}

fn knowledge_from_ops<'a>(ops: impl Iterator<Item = &'a OrgOp>) -> BTreeMap<String, u64> {
    let mut knowledge: BTreeMap<String, u64> = BTreeMap::new();
    for op in ops {
        knowledge
            .entry(op.instance.clone())
            .and_modify(|current: &mut u64| *current = (*current).max(op.seq))
            .or_insert(op.seq);
        for (instance, seq) in &op.deps {
            knowledge
                .entry(instance.clone())
                .and_modify(|current: &mut u64| *current = (*current).max(*seq))
                .or_insert(*seq);
        }
    }
    knowledge
}

fn load_local_ops(conn: &Connection) -> Result<BTreeMap<String, OrgOp>> {
    let mut stmt = conn
        .prepare(
            "SELECT instance, seq, wall_ms, key, action, value, deps
             FROM studio.studio_org_ops ORDER BY instance, seq",
        )
        .context("failed to prepare the local organization operation log")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .context("failed to read the local organization operation log")?;
    let mut ops = BTreeMap::new();
    for row in rows {
        let (instance, seq, wall_ms, key, action, value, deps) =
            row.context("failed to read an organization operation")?;
        let seq = u64::try_from(seq).context("organization operation sequence is negative")?;
        let wall_ms =
            u64::try_from(wall_ms).context("organization operation timestamp is negative")?;
        let action = match action.as_str() {
            "set" => OrgAction::Set,
            "delete" => OrgAction::Delete,
            other => bail!("unknown stored organization action `{other}`"),
        };
        let value = value
            .as_deref()
            .map(serde_json::from_str::<Value>)
            .transpose()
            .context("stored organization operation value is invalid JSON")?;
        let deps: BTreeMap<String, u64> =
            serde_json::from_str(&deps).context("stored organization dependencies are invalid")?;
        let mut op = OrgOp {
            instance,
            seq,
            wall_ms,
            key,
            action,
            value,
            deps,
        };
        validate_and_normalize_op(&mut op)?;
        let id = op.id();
        ensure!(
            ops.insert(id.clone(), op).is_none(),
            "duplicate stored organization operation `{id}`"
        );
        ensure!(
            ops.len() <= MAX_TOTAL_OPS,
            "local organization operation log exceeds {MAX_TOTAL_OPS} entries"
        );
    }
    Ok(ops)
}

fn insert_ops(conn: &Connection, ops: &[OrgOp]) -> Result<usize> {
    let mut inserted = 0usize;
    for op in ops {
        let existing = conn
            .query_row(
                "SELECT instance, seq, wall_ms, key, action, value, deps
                 FROM studio.studio_org_ops WHERE instance = ?1 AND seq = ?2",
                params![op.instance, i64::try_from(op.seq)?],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()
            .context("failed to check an organization operation")?;
        if let Some((instance, seq, wall_ms, key, action, value, deps)) = existing {
            let stored = OrgOp {
                instance,
                seq: u64::try_from(seq).context("stored operation sequence is negative")?,
                wall_ms: u64::try_from(wall_ms)
                    .context("stored operation timestamp is negative")?,
                key,
                action: match action.as_str() {
                    "set" => OrgAction::Set,
                    "delete" => OrgAction::Delete,
                    other => bail!("unknown stored organization action `{other}`"),
                },
                value: value
                    .as_deref()
                    .map(serde_json::from_str::<Value>)
                    .transpose()?,
                deps: serde_json::from_str(&deps)?,
            };
            ensure!(
                stored == *op,
                "organization operation `{}` conflicts with the stored log",
                op.id()
            );
            continue;
        }
        let value = op
            .value
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .context("failed to encode an organization operation value")?;
        let deps = serde_json::to_string(&op.deps)
            .context("failed to encode organization dependencies")?;
        conn.execute(
            "INSERT INTO studio.studio_org_ops
             (id, instance, seq, wall_ms, key, action, value, deps)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                op.id(),
                op.instance,
                i64::try_from(op.seq)?,
                i64::try_from(op.wall_ms)?,
                op.key,
                op.action.as_str(),
                value,
                deps
            ],
        )
        .context("failed to store an organization operation")?;
        inserted += 1;
    }
    Ok(inserted)
}

fn load_baseline(conn: &Connection) -> Result<BTreeMap<String, Value>> {
    let mut stmt = conn
        .prepare("SELECT key, value FROM studio.studio_org_projection ORDER BY key")
        .context("failed to prepare the organization projection baseline")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .context("failed to read the organization projection baseline")?;
    let mut baseline = BTreeMap::new();
    for row in rows {
        let (key, raw) = row.context("failed to read a projection baseline row")?;
        let value = serde_json::from_str(&raw).context("projection baseline value is invalid")?;
        baseline.insert(key, value);
    }
    Ok(baseline)
}

fn load_conflicts(conn: &Connection, comments_visible: bool) -> Result<Vec<Value>> {
    let mut stmt = conn
        .prepare("SELECT payload FROM studio.studio_org_conflicts ORDER BY key")
        .context("failed to prepare the organization conflict table")?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .context("failed to read organization conflicts")?;
    let mut conflicts = Vec::new();
    for row in rows {
        let raw = row.context("failed to read an organization conflict")?;
        let conflict: Value =
            serde_json::from_str(&raw).context("stored organization conflict is invalid JSON")?;
        let key = conflict["key"]
            .as_str()
            .context("stored organization conflict is missing its key")?;
        if is_comment_key(key) && !comments_visible {
            continue;
        }
        conflicts.push(conflict);
    }
    Ok(conflicts)
}

fn refresh_conflicts(
    conn: &Connection,
    merge_conflicts: &[Value],
    extra: &[Value],
    comments_visible: bool,
) -> Result<()> {
    let mut map = BTreeMap::new();
    // Historical private-comment conflicts stay in the local table while
    // comments are hidden; reads filter them and a later opt-in restores them.
    if !comments_visible {
        for conflict in load_conflicts(conn, true)? {
            if let Some(key) = conflict["key"].as_str() {
                if is_comment_key(key) {
                    map.insert(key.to_string(), conflict);
                }
            }
        }
    }
    for conflict in merge_conflicts.iter().chain(extra.iter()) {
        let key = conflict["key"]
            .as_str()
            .context("organization conflict is missing its key")?
            .to_string();
        map.insert(key, conflict.clone());
    }
    conn.execute("DELETE FROM studio.studio_org_conflicts", [])
        .context("failed to clear organization conflicts")?;
    let mut stmt = conn
        .prepare("INSERT INTO studio.studio_org_conflicts (key, payload) VALUES (?1, ?2)")
        .context("failed to prepare the organization conflict update")?;
    for (key, conflict) in map {
        let payload = serde_json::to_string(&conflict)
            .context("failed to encode an organization conflict")?;
        stmt.execute(params![key, payload])
            .context("failed to store an organization conflict")?;
    }
    Ok(())
}

/// Recursive safe projection for organization-sync responses.
///
/// Collection rules can carry local workspace paths (`workspace` rule values),
/// and conflicts/effective/would_apply values may nest them. Replace local path
/// strings with the shared redaction marker in response copies only; never in
/// stored conflict/op/log data so confirmation cannot clear or rewrite rules.
pub(super) fn project_org_response(value: &mut Value) {
    crate::studio::project_local_paths(value);
}

fn load_remote(env: &ReplicaEnv<'_>) -> Result<RemoteOrg> {
    let mut objects = env
        .backend
        .list(super::ORG_PREFIX)
        .context("failed to list organization sync objects")?;
    ensure!(
        objects.len() <= MAX_REMOTE_OBJECTS,
        "remote has {} organization sync objects, over the {MAX_REMOTE_OBJECTS} limit",
        objects.len()
    );
    objects.sort_by(|left, right| left.key.cmp(&right.key));
    let mut ops: BTreeMap<String, OrgOp> = BTreeMap::new();
    let mut instances: BTreeMap<String, String> = BTreeMap::new();
    for object in &objects {
        let id = parse_org_object_key(&object.key)?;
        let ciphertext = env.backend.get(&object.key)?.with_context(|| {
            format!(
                "organization sync object `{}` disappeared while listing",
                object.key
            )
        })?;
        ensure!(
            ciphertext.len() <= MAX_DOC_CIPHERTEXT,
            "organization sync object is too large"
        );
        let plaintext = cloud::decrypt(&ciphertext, &env.key, &org_aad(id)).context(
            "failed to decrypt an organization sync object; it is corrupt or was \
             written with another library key",
        )?;
        ensure!(
            plaintext.len() <= MAX_DOC_BYTES,
            "organization sync document is too large"
        );
        let doc: OrgDocument = serde_json::from_slice(&plaintext)
            .context("organization sync object is not a valid organization document")?;
        ensure!(
            doc.format == DOC_FORMAT && doc.version == ORG_VERSION,
            "unsupported organization sync document format"
        );
        ensure!(
            is_canonical_uuid(&doc.instance),
            "organization sync document has an invalid instance id"
        );
        ensure!(
            !doc.device.trim().is_empty()
                && doc.device.len() <= 256
                && !doc.device.chars().any(char::is_control),
            "organization sync document has an invalid device label"
        );
        ensure!(
            org_object_id(&env.key, &doc.instance) == id,
            "organization sync object instance does not match its object id"
        );
        ensure!(
            doc.ops.len() <= MAX_OPS_PER_DOC,
            "organization sync document has too many operations"
        );
        if let Some(device) = instances.get(&doc.instance) {
            ensure!(
                device == &doc.device,
                "organization sync instance `{}` has inconsistent device labels",
                doc.instance
            );
        } else {
            instances.insert(doc.instance.clone(), doc.device.clone());
        }
        for mut op in doc.ops {
            validate_and_normalize_op(&mut op)?;
            ensure!(
                op.instance == doc.instance,
                "organization sync operation belongs to another instance"
            );
            let op_id = op.id();
            match ops.get(&op_id) {
                Some(existing) => ensure!(
                    existing == &op,
                    "remote organization sync contains conflicting operation `{op_id}`"
                ),
                None => {
                    ops.insert(op_id, op);
                }
            }
            ensure!(
                ops.len() <= MAX_TOTAL_OPS,
                "remote organization sync exceeds {MAX_TOTAL_OPS} operations"
            );
        }
    }
    Ok(RemoteOrg {
        ops: ops.into_values().collect(),
        instances,
        objects: objects.len(),
    })
}

struct RemoteOrg {
    ops: Vec<OrgOp>,
    instances: BTreeMap<String, String>,
    objects: usize,
}

fn read_local(conn: &Connection, include_comments: bool) -> Result<LocalProjection> {
    let mut raw = BTreeMap::new();
    let mut comments_excluded = 0usize;
    let views: Vec<(String, i64)> = {
        let mut stmt = conn
            .prepare("SELECT name, position FROM studio.heads ORDER BY name")
            .context("failed to prepare the view projection")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .context("failed to read the view projection")?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("failed to read a view head")?
    };
    for (name, position) in views {
        let mut stmt = conn
            .prepare("SELECT revision FROM studio.timeline WHERE name = ?1 ORDER BY position")
            .context("failed to prepare the view timeline projection")?;
        let revisions = stmt
            .query_map([&name], |row| row.get::<_, String>(0))
            .context("failed to read the view timeline projection")?
            .collect::<std::result::Result<Vec<_>, _>>()
            .context("failed to read a view timeline row")?;
        let head = usize::try_from(position)
            .ok()
            .filter(|head| *head >= 1 && *head <= revisions.len())
            .with_context(|| format!("local view `{name}` has an invalid head position"))?;
        let value = serde_json::to_value(ViewValue {
            name: name.clone(),
            revisions,
            head,
        })
        .context("failed to encode a local view")?;
        raw.insert(format!("view:{name}"), value);
    }
    {
        let mut stmt = conn
            .prepare("SELECT name, revision FROM studio.checkpoints ORDER BY name")
            .context("failed to prepare the checkpoint projection")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("failed to read the checkpoint projection")?;
        for row in rows {
            let (name, revision) = row.context("failed to read a checkpoint projection row")?;
            let value = serde_json::to_value(CheckpointValue {
                name: name.clone(),
                revision,
            })
            .context("failed to encode a local checkpoint")?;
            raw.insert(format!("checkpoint:{name}"), value);
        }
    }
    {
        let mut stmt = conn
            .prepare(
                "SELECT revision, position, kind, label FROM studio.marks
                 ORDER BY revision, position, kind",
            )
            .context("failed to prepare the mark projection")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .context("failed to read the mark projection")?;
        for row in rows {
            let (revision, position, kind, label) =
                row.context("failed to read a mark projection row")?;
            if kind == "comment" && !include_comments {
                comments_excluded += 1;
                continue;
            }
            let index = u64::try_from(position)
                .ok()
                .filter(|index| *index > 0)
                .context("local mark has an invalid position")?;
            let value = serde_json::to_value(MarkValue {
                revision: revision.clone(),
                index,
                kind: kind.clone(),
                label,
            })
            .context("failed to encode a local mark")?;
            raw.insert(format!("mark:{revision}:{index}:{kind}"), value);
        }
    }
    let snapshot = library_org::snapshot(conn)?;
    for (session_id, state) in snapshot.states {
        let value = serde_json::to_value(LibraryStateValue {
            session_id: session_id.clone(),
            state,
        })
        .context("failed to encode a library state")?;
        raw.insert(format!("library_state:{session_id}"), value);
    }
    for collection in snapshot.collections {
        let value = serde_json::to_value(CollectionValue {
            id: collection.id.clone(),
            name: collection.name,
            description: collection.description,
            rules: collection.rules,
        })
        .context("failed to encode a collection")?;
        raw.insert(format!("collection:{}", collection.id), value);
        for session_id in collection.members {
            let value = serde_json::to_value(CollectionMemberValue {
                collection_id: collection.id.clone(),
                session_id: session_id.clone(),
            })
            .context("failed to encode a collection member")?;
            raw.insert(
                format!("collection_member:{}:{session_id}", collection.id),
                value,
            );
        }
    }
    Ok(LocalProjection {
        raw,
        comments_excluded,
    })
}

struct LocalProjection {
    raw: BTreeMap<String, Value>,
    comments_excluded: usize,
}

struct LocalDiff {
    ops: Vec<OrgOp>,
    blocked: Vec<BlockedEntry>,
    withheld_comments: usize,
    withheld_local_only: usize,
}

fn session_local_only(policies: &PolicySnapshot, session_id: &str) -> bool {
    !policies.resolve(session_id).may_upload()
}

fn key_withheld_local_only(policies: &PolicySnapshot, key: &str) -> bool {
    match key_session(key) {
        Some(session) => session_local_only(policies, session),
        None => false,
    }
}

fn revision_upload_block_reason(
    conn: &Connection,
    policies: &PolicySnapshot,
    revision: &str,
) -> Result<Option<String>> {
    if !super::local_exists(conn, revision)? {
        return Ok(Some("revision content is missing locally".to_string()));
    }
    let items =
        super::local_revision(conn, revision)?.context("revision content is missing locally")?;
    match super::ensure_upload_allowed_with(policies, &items) {
        Ok(()) => Ok(None),
        Err(error) => Ok(Some(format!("{error:#}"))),
    }
}

struct RevisionBlock {
    reason: String,
    revisions: Vec<String>,
}

fn key_block_reason(
    conn: &Connection,
    policies: &PolicySnapshot,
    key: &str,
    value: &Value,
) -> Result<Option<RevisionBlock>> {
    let revisions = key_revisions(key, value)?;
    if revisions.is_empty() {
        return Ok(None);
    }
    let mut reasons = Vec::new();
    let mut blocked = Vec::new();
    for revision in &revisions {
        if let Some(reason) = revision_upload_block_reason(conn, policies, revision)? {
            reasons.push(format!("{revision}: {reason}"));
            blocked.push(revision.clone());
        }
    }
    if reasons.is_empty() {
        Ok(None)
    } else {
        Ok(Some(RevisionBlock {
            reason: reasons.join("; "),
            revisions: blocked,
        }))
    }
}

struct DiffClock<'a> {
    instance: &'a str,
    vector: BTreeMap<String, u64>,
    wall: u64,
    now: u64,
}

impl DiffClock<'_> {
    fn push_op(&mut self, key: String, change: Option<Value>) -> OrgOp {
        let instance = self.instance.to_string();
        let action = match &change {
            Some(_) => OrgAction::Set,
            None => OrgAction::Delete,
        };
        let seq = self.vector.get(&instance).copied().unwrap_or(0) + 1;
        let deps = self.vector.clone();
        let wall_ms = next_wall(&mut self.wall, self.now);
        let op = OrgOp {
            instance: instance.clone(),
            seq,
            wall_ms,
            key,
            action,
            value: change,
            deps,
        };
        self.vector.insert(instance, seq);
        op
    }
}

struct InitialLocalView<'a> {
    local: &'a BTreeMap<String, Value>,
    baseline: &'a BTreeMap<String, Value>,
    changes: &'a BTreeMap<String, Option<Value>>,
    blocked: &'a [BlockedEntry],
}

fn compute_local_diff(
    conn: &Connection,
    policies: &PolicySnapshot,
    include_comments: bool,
    instance: &str,
    vector: &mut BTreeMap<String, u64>,
    wall: &mut u64,
    now: u64,
) -> Result<LocalDiff> {
    let local = read_local(conn, include_comments)?;
    let baseline = load_baseline(conn)?;
    let mut clock = DiffClock {
        instance,
        vector: vector.clone(),
        wall: *wall,
        now,
    };
    let diff = compute_local_diff_from(
        conn,
        policies,
        include_comments,
        &local,
        &baseline,
        &mut clock,
    )?;
    *vector = clock.vector;
    *wall = clock.wall;
    Ok(diff)
}

fn compute_local_diff_from(
    conn: &Connection,
    policies: &PolicySnapshot,
    include_comments: bool,
    local: &LocalProjection,
    baseline: &BTreeMap<String, Value>,
    clock: &mut DiffClock<'_>,
) -> Result<LocalDiff> {
    let mut blocked_map: BTreeMap<String, BlockedEntry> = BTreeMap::new();
    let mut syncable: BTreeMap<String, Value> = BTreeMap::new();
    let mut withheld_local_only = 0usize;
    for (key, value) in &local.raw {
        if key_withheld_local_only(policies, key) {
            withheld_local_only += 1;
            continue;
        }
        if let Some(block) = key_block_reason(conn, policies, key, value)? {
            blocked_map.insert(
                key.clone(),
                BlockedEntry {
                    key: key.clone(),
                    reason: block.reason,
                    revisions: block.revisions,
                },
            );
            continue;
        }
        syncable.insert(key.clone(), value.clone());
    }
    let mut changes: BTreeMap<String, Option<Value>> = BTreeMap::new();
    for (key, value) in &syncable {
        if baseline.get(key) != Some(value) {
            changes.insert(key.clone(), Some(value.clone()));
        }
    }
    for (key, old) in baseline {
        if is_comment_key(key) && !include_comments {
            continue;
        }
        if syncable.contains_key(key) {
            continue;
        }
        if local.raw.contains_key(key) {
            if blocked_map.contains_key(key) || key_withheld_local_only(policies, key) {
                continue;
            }
            continue;
        }
        if key_withheld_local_only(policies, key) {
            continue;
        }
        if let Some(block) = key_block_reason(conn, policies, key, old)? {
            blocked_map.insert(
                key.clone(),
                BlockedEntry {
                    key: key.clone(),
                    reason: block.reason,
                    revisions: block.revisions,
                },
            );
            continue;
        }
        changes.insert(key.clone(), None);
    }
    let mut ops = Vec::with_capacity(changes.len());
    for (key, change) in changes {
        ops.push(clock.push_op(key, change));
    }
    Ok(LocalDiff {
        ops,
        blocked: blocked_map.into_values().collect(),
        withheld_comments: local.comments_excluded,
        withheld_local_only,
    })
}

/// Rebuild the local delta inside the commit transaction. Changes made by
/// another connection while revisions were downloading are genuine user edits
/// and become local operations; keys that were blocked before the download are
/// never reinterpreted as user edits just because a downloaded revision made
/// them readable.
fn recompute_local_diff(
    conn: &Connection,
    policies: &PolicySnapshot,
    include_comments: bool,
    initial: InitialLocalView<'_>,
    clock: &mut DiffClock<'_>,
) -> Result<(LocalDiff, BTreeSet<String>)> {
    let current = read_local(conn, include_comments)?;
    let mut blocked_map: BTreeMap<String, BlockedEntry> = BTreeMap::new();
    let mut changes: BTreeMap<String, Option<Value>> = BTreeMap::new();
    let mut protected: BTreeSet<String> = BTreeSet::new();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    keys.extend(initial.local.keys().cloned());
    keys.extend(current.raw.keys().cloned());
    keys.extend(initial.changes.keys().cloned());
    for key in keys {
        let before = initial.local.get(&key);
        let after = current.raw.get(&key);
        if before != after {
            let change = match (after, initial.baseline.get(&key)) {
                (Some(value), Some(base)) if value == base => continue,
                (Some(value), _) => Some(value.clone()),
                (None, Some(_)) => None,
                (None, None) => continue,
            };
            if key_withheld_local_only(policies, &key) {
                continue;
            }
            match &change {
                Some(value) => {
                    if let Some(block) = key_block_reason(conn, policies, &key, value)? {
                        blocked_map.insert(
                            key.clone(),
                            BlockedEntry {
                                key: key.clone(),
                                reason: block.reason,
                                revisions: block.revisions,
                            },
                        );
                        protected.insert(key);
                        continue;
                    }
                }
                None => {
                    if let Some(old) = initial.baseline.get(&key) {
                        if let Some(block) = key_block_reason(conn, policies, &key, old)? {
                            blocked_map.insert(
                                key.clone(),
                                BlockedEntry {
                                    key: key.clone(),
                                    reason: block.reason,
                                    revisions: block.revisions,
                                },
                            );
                            protected.insert(key);
                            continue;
                        }
                    }
                }
            }
            changes.insert(key, change);
        } else if let Some(initial_change) = initial.changes.get(&key) {
            if key_withheld_local_only(policies, &key) {
                continue;
            }
            match initial_change {
                Some(value) => {
                    if let Some(block) = key_block_reason(conn, policies, &key, value)? {
                        blocked_map.insert(
                            key.clone(),
                            BlockedEntry {
                                key: key.clone(),
                                reason: block.reason,
                                revisions: block.revisions,
                            },
                        );
                        protected.insert(key);
                        continue;
                    }
                    changes.insert(key, Some(value.clone()));
                }
                None => {
                    if let Some(old) = initial.baseline.get(&key) {
                        if let Some(block) = key_block_reason(conn, policies, &key, old)? {
                            blocked_map.insert(
                                key.clone(),
                                BlockedEntry {
                                    key: key.clone(),
                                    reason: block.reason,
                                    revisions: block.revisions,
                                },
                            );
                            protected.insert(key);
                            continue;
                        }
                    }
                    changes.insert(key, None);
                }
            }
        }
    }
    for entry in initial.blocked {
        let key = &entry.key;
        if changes.contains_key(key) || blocked_map.contains_key(key) {
            continue;
        }
        if initial.local.get(key) != current.raw.get(key) {
            continue;
        }
        if key_withheld_local_only(policies, key) {
            continue;
        }
        let sample = current.raw.get(key).or_else(|| initial.baseline.get(key));
        match sample {
            Some(value) if key_block_reason(conn, policies, key, value)?.is_some() => {
                blocked_map.insert(key.clone(), entry.clone());
                protected.insert(key.clone());
            }
            _ => {
                protected.insert(key.clone());
            }
        }
    }
    let mut withheld_local_only = 0usize;
    for key in current.raw.keys() {
        if key_withheld_local_only(policies, key) {
            withheld_local_only += 1;
        }
    }
    for key in initial.baseline.keys() {
        if !current.raw.contains_key(key) && key_withheld_local_only(policies, key) {
            withheld_local_only += 1;
        }
    }
    let mut ops = Vec::with_capacity(changes.len());
    for (key, change) in changes {
        ops.push(clock.push_op(key, change));
    }
    Ok((
        LocalDiff {
            ops,
            blocked: blocked_map.into_values().collect(),
            withheld_comments: current.comments_excluded,
            withheld_local_only,
        },
        protected,
    ))
}

struct MergeOutcome {
    effective: BTreeMap<String, Option<Value>>,
    conflicts: Vec<Value>,
}

fn happens_before(left: &OrgOp, right: &OrgOp) -> bool {
    if left.instance == right.instance {
        left.seq < right.seq
    } else {
        right.deps.get(&left.instance).copied().unwrap_or(0) >= left.seq
    }
}

fn op_order(op: &OrgOp) -> (u64, String, u64) {
    (op.wall_ms, op.instance.clone(), op.seq)
}

fn effective_json(state: &Option<Value>) -> Value {
    match state {
        Some(value) => json!({"action": "set", "value": value}),
        None => json!({"action": "delete"}),
    }
}

fn candidate_json(op: &OrgOp) -> Value {
    let mut object = Map::new();
    object.insert("op".to_string(), Value::String(op.id()));
    object.insert("instance".to_string(), Value::String(op.instance.clone()));
    object.insert("seq".to_string(), Value::from(op.seq));
    object.insert("wall_ms".to_string(), Value::from(op.wall_ms));
    object.insert(
        "action".to_string(),
        Value::String(op.action.as_str().to_string()),
    );
    if let Some(value) = &op.value {
        object.insert("value".to_string(), value.clone());
    }
    Value::Object(object)
}

fn merge_ops(all_ops: &BTreeMap<String, OrgOp>, include_comments: bool) -> MergeOutcome {
    let mut by_key: BTreeMap<String, Vec<&OrgOp>> = BTreeMap::new();
    for op in all_ops.values() {
        if is_comment_key(&op.key) && !include_comments {
            continue;
        }
        if parse_key(&op.key).is_err() {
            continue;
        }
        by_key.entry(op.key.clone()).or_default().push(op);
    }
    let mut effective = BTreeMap::new();
    let mut conflicts = Vec::new();
    for (key, ops) in by_key {
        let leaves: Vec<&OrgOp> = ops
            .iter()
            .copied()
            .filter(|candidate| {
                !ops.iter()
                    .any(|other| other.id() != candidate.id() && happens_before(candidate, other))
            })
            .collect();
        if leaves.is_empty() {
            continue;
        }
        let mut distinct: Vec<&OrgOp> = Vec::new();
        for leaf in &leaves {
            if !distinct
                .iter()
                .any(|seen| seen.action == leaf.action && seen.value == leaf.value)
            {
                distinct.push(leaf);
            }
        }
        if distinct.len() == 1 {
            let leaf = leaves[0];
            effective.insert(
                key,
                match leaf.action {
                    OrgAction::Set => leaf.value.clone(),
                    OrgAction::Delete => None,
                },
            );
            continue;
        }
        let has_delete = leaves.iter().any(|op| op.action == OrgAction::Delete);
        let has_set = leaves.iter().any(|op| op.action == OrgAction::Set);
        let (kind, winner) = if has_delete && has_set {
            let winner = leaves
                .iter()
                .copied()
                .filter(|op| op.action == OrgAction::Delete)
                .max_by_key(|op| op_order(op));
            ("delete_edit", winner)
        } else {
            let winner = leaves.iter().copied().max_by_key(|op| op_order(op));
            ("concurrent_update", winner)
        };
        let effective_state = match winner.map(|op| op.action) {
            Some(OrgAction::Set) => winner.and_then(|op| op.value.clone()),
            _ => None,
        };
        effective.insert(key.clone(), effective_state.clone());
        let mut candidates: Vec<&OrgOp> = leaves.clone();
        candidates.sort_by_key(|op| op_order(op));
        conflicts.push(json!({
            "key": key,
            "kind": kind,
            "effective": effective_json(&effective_state),
            "winner": winner.map(OrgOp::id),
            "candidates": candidates.into_iter().map(candidate_json).collect::<Vec<_>>(),
        }));
    }
    MergeOutcome {
        effective,
        conflicts,
    }
}

fn referenced_revisions(effective: &BTreeMap<String, Option<Value>>) -> Result<BTreeSet<String>> {
    let mut revisions = BTreeSet::new();
    for (key, value) in effective {
        let Some(value) = value else {
            continue;
        };
        for revision in key_revisions(key, value)? {
            revisions.insert(revision);
        }
    }
    Ok(revisions)
}

fn op_upload_block(
    conn: &Connection,
    policies: &PolicySnapshot,
    include_comments: bool,
    op: &OrgOp,
) -> Result<Option<BlockedEntry>> {
    if is_comment_key(&op.key) && !include_comments {
        return Ok(Some(BlockedEntry {
            key: op.key.clone(),
            reason: "private comments are not transmitted by default".to_string(),
            revisions: Vec::new(),
        }));
    }
    if key_withheld_local_only(policies, &op.key) {
        return Ok(Some(BlockedEntry {
            key: op.key.clone(),
            reason: "local-only session is never uploaded".to_string(),
            revisions: Vec::new(),
        }));
    }
    match op.action {
        OrgAction::Set => {
            if let Some(value) = &op.value {
                if let Some(block) = key_block_reason(conn, policies, &op.key, value)? {
                    return Ok(Some(BlockedEntry {
                        key: op.key.clone(),
                        reason: block.reason,
                        revisions: block.revisions,
                    }));
                }
            }
        }
        OrgAction::Delete => {
            if let Ok(KeyKind::Mark { revision, .. }) = parse_key(&op.key) {
                if let Some(reason) = revision_upload_block_reason(conn, policies, revision)? {
                    return Ok(Some(BlockedEntry {
                        key: op.key.clone(),
                        reason,
                        revisions: vec![revision.to_string()],
                    }));
                }
            }
        }
    }
    Ok(None)
}

fn refresh_baseline_with(
    conn: &Connection,
    policies: &PolicySnapshot,
    include_comments: bool,
    skip: &BTreeSet<String>,
) -> Result<()> {
    let local = read_local(conn, include_comments)?;
    let mut rows = Vec::new();
    if !include_comments {
        // Hidden private-comment baseline rows are preserved while comments
        // are disabled or not opted in, mirroring conflict preservation.
        let mut stmt = conn
            .prepare("SELECT key, value FROM studio.studio_org_projection ORDER BY key")
            .context("failed to prepare the organization projection baseline read")?;
        let existing = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("failed to query the organization projection baseline")?
            .collect::<std::result::Result<Vec<_>, _>>()
            .context("failed to read an organization projection baseline row")?;
        for (key, value) in existing {
            if is_comment_key(&key) {
                rows.push((key, value));
            }
        }
    }
    for (key, value) in &local.raw {
        if skip.contains(key) {
            continue;
        }
        if key_withheld_local_only(policies, key) {
            continue;
        }
        if key_block_reason(conn, policies, key, value)?.is_some() {
            continue;
        }
        rows.push((
            key.clone(),
            serde_json::to_string(value).context("failed to encode a projection value")?,
        ));
    }
    conn.execute("DELETE FROM studio.studio_org_projection", [])
        .context("failed to reset the organization projection baseline")?;
    let mut stmt = conn
        .prepare("INSERT INTO studio.studio_org_projection (key, value) VALUES (?1, ?2)")
        .context("failed to prepare the organization projection baseline")?;
    for (key, value) in rows {
        stmt.execute(params![key, value])
            .context("failed to store an organization projection baseline row")?;
    }
    Ok(())
}

fn refresh_baseline_key(
    conn: &Connection,
    policies: &PolicySnapshot,
    include_comments: bool,
    key: &str,
) -> Result<()> {
    let local = read_local(conn, include_comments)?;
    conn.execute(
        "DELETE FROM studio.studio_org_projection WHERE key = ?1",
        [key],
    )
    .context("failed to clear the organization projection baseline row")?;
    let Some(value) = local.raw.get(key) else {
        return Ok(());
    };
    if key_withheld_local_only(policies, key) {
        return Ok(());
    }
    if key_block_reason(conn, policies, key, value)?.is_some() {
        return Ok(());
    }
    let encoded = serde_json::to_string(value).context("failed to encode a projection value")?;
    conn.execute(
        "INSERT INTO studio.studio_org_projection (key, value) VALUES (?1, ?2)",
        params![key, encoded],
    )
    .context("failed to store an organization projection baseline row")?;
    Ok(())
}

fn current_view(conn: &Connection, name: &str) -> Result<Option<ViewValue>> {
    let position: Option<i64> = conn
        .query_row(
            "SELECT position FROM studio.heads WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()
        .context("failed to read a view head")?;
    let Some(position) = position else {
        return Ok(None);
    };
    let mut stmt = conn
        .prepare("SELECT revision FROM studio.timeline WHERE name = ?1 ORDER BY position")
        .context("failed to prepare a view timeline")?;
    let revisions = stmt
        .query_map([name], |row| row.get::<_, String>(0))
        .context("failed to read a view timeline")?
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("failed to read a view timeline row")?;
    let head = usize::try_from(position)
        .ok()
        .filter(|head| *head >= 1 && *head <= revisions.len())
        .context("local view has an invalid head position")?;
    Ok(Some(ViewValue {
        name: name.to_string(),
        revisions,
        head,
    }))
}

fn local_collection_value(conn: &Connection, id: &str) -> Result<Option<Value>> {
    let snapshot = library_org::snapshot(conn)?;
    let Some(collection) = snapshot.collections.into_iter().find(|item| item.id == id) else {
        return Ok(None);
    };
    let value = serde_json::to_value(CollectionValue {
        id: collection.id,
        name: collection.name,
        description: collection.description,
        rules: collection.rules,
    })
    .context("failed to encode a local collection")?;
    Ok(Some(value))
}

struct ApplyReport {
    changed: usize,
    blocked: Vec<BlockedEntry>,
    extra_conflicts: Vec<Value>,
}

fn revision_item_count(
    conn: &Connection,
    revision: &str,
    cache: &mut BTreeMap<String, usize>,
) -> Result<usize> {
    if let Some(count) = cache.get(revision) {
        return Ok(*count);
    }
    let count = store::items(conn, revision)
        .with_context(|| format!("failed to load revision `{revision}`"))?
        .len();
    cache.insert(revision.to_string(), count);
    Ok(count)
}

fn apply_effective(
    conn: &Connection,
    policies: &PolicySnapshot,
    effective: &BTreeMap<String, Option<Value>>,
    include_comments: bool,
    protected: &BTreeSet<String>,
) -> Result<ApplyReport> {
    crate::studio::library::ensure_schema(conn)?;
    let mut report = ApplyReport {
        changed: 0,
        blocked: Vec::new(),
        extra_conflicts: Vec::new(),
    };
    let mut targets: BTreeMap<String, Option<Value>> = BTreeMap::new();
    for (key, state) in effective {
        if protected.contains(key) {
            continue;
        }
        if is_comment_key(key) && !include_comments {
            continue;
        }
        if key_withheld_local_only(policies, key) {
            continue;
        }
        if let Some(value) = state {
            let revisions = key_revisions(key, value)?;
            let mut missing = Vec::new();
            for revision in revisions {
                if !super::local_exists(conn, &revision)? {
                    missing.push(revision);
                }
            }
            if !missing.is_empty() {
                report.blocked.push(BlockedEntry {
                    key: key.clone(),
                    reason: format!("missing revision content: {}", missing.join(", ")),
                    revisions: missing,
                });
                continue;
            }
        }
        targets.insert(key.clone(), state.clone());
    }
    let keys: Vec<String> = targets.keys().cloned().collect();
    let mut revision_cache: BTreeMap<String, usize> = BTreeMap::new();
    for phase in 0..6 {
        for key in &keys {
            let kind = parse_key(key)?;
            let op_phase = match kind {
                KeyKind::Collection(_) => 0,
                KeyKind::CollectionMember { .. } => 1,
                KeyKind::LibraryState(_) => 2,
                KeyKind::Checkpoint(_) => 3,
                KeyKind::Mark { .. } => 4,
                KeyKind::View(_) => 5,
            };
            if op_phase != phase {
                continue;
            }
            let state = targets.get(key).context("missing apply target")?;
            match kind {
                KeyKind::Collection(id) => match state {
                    Some(value) => {
                        let parsed: CollectionValue = serde_json::from_value(value.clone())
                            .context("invalid collection value")?;
                        match library_org::apply_collection(
                            conn,
                            id,
                            &parsed.name,
                            &parsed.description,
                            &parsed.rules,
                        )? {
                            library_org::CollectionApply::Applied(changed) => {
                                if changed {
                                    report.changed += 1;
                                }
                            }
                            library_org::CollectionApply::NameCollision {
                                existing_id,
                                existing_name,
                            } => {
                                let existing_value = local_collection_value(conn, &existing_id)?;
                                report.extra_conflicts.push(json!({
                                    "key": format!("collection_name:{}", existing_name.to_lowercase()),
                                    "kind": "name_collision",
                                    "effective": {
                                        "key": format!("collection:{existing_id}"),
                                        "action": "set",
                                        "value": existing_value,
                                    },
                                    "winner": Value::Null,
                                    "candidates": [
                                        {
                                            "key": format!("collection:{existing_id}"),
                                            "id": existing_id,
                                            "name": existing_name,
                                            "action": "set",
                                            "value": existing_value,
                                        },
                                        {
                                            "key": key,
                                            "id": id,
                                            "name": parsed.name,
                                            "action": "set",
                                            "value": value,
                                        }
                                    ],
                                }));
                            }
                        }
                    }
                    None => {
                        if library_org::delete_collection(conn, id)? {
                            report.changed += 1;
                        }
                    }
                },
                KeyKind::CollectionMember {
                    collection,
                    session,
                } => match state {
                    Some(_) => {
                        let collection_key = format!("collection:{collection}");
                        if matches!(targets.get(&collection_key), Some(None)) {
                            continue;
                        }
                        if !library_org::collection_exists(conn, collection)? {
                            report.blocked.push(BlockedEntry {
                                key: key.clone(),
                                reason: "collection is not present locally".to_string(),
                                revisions: Vec::new(),
                            });
                            continue;
                        }
                        if library_org::apply_member(conn, collection, session, true)? {
                            report.changed += 1;
                        }
                    }
                    None => {
                        if library_org::apply_member(conn, collection, session, false)? {
                            report.changed += 1;
                        }
                    }
                },
                KeyKind::LibraryState(session) => match state {
                    Some(value) => {
                        let parsed: LibraryStateValue = serde_json::from_value(value.clone())
                            .context("invalid library state value")?;
                        if library_org::apply_state(conn, session, Some(&parsed.state))? {
                            report.changed += 1;
                        }
                    }
                    None => {
                        if library_org::apply_state(conn, session, None)? {
                            report.changed += 1;
                        }
                    }
                },
                KeyKind::Checkpoint(name) => match state {
                    Some(value) => {
                        let parsed: CheckpointValue = serde_json::from_value(value.clone())
                            .context("invalid checkpoint value")?;
                        let current: Option<String> = conn
                            .query_row(
                                "SELECT revision FROM studio.checkpoints WHERE name = ?1",
                                [name],
                                |row| row.get(0),
                            )
                            .optional()
                            .context("failed to read a checkpoint")?;
                        if current.as_deref() != Some(parsed.revision.as_str()) {
                            conn.execute(
                                "INSERT INTO studio.checkpoints (name, revision) VALUES (?1, ?2)
                                 ON CONFLICT(name) DO UPDATE SET revision = excluded.revision",
                                params![name, parsed.revision],
                            )
                            .context("failed to write a synced checkpoint")?;
                            report.changed += 1;
                        }
                    }
                    None => {
                        let removed = conn
                            .execute("DELETE FROM studio.checkpoints WHERE name = ?1", [name])
                            .context("failed to delete a synced checkpoint")?;
                        if removed > 0 {
                            report.changed += 1;
                        }
                    }
                },
                KeyKind::Mark {
                    revision,
                    index,
                    kind,
                } => match state {
                    Some(value) => {
                        let parsed: MarkValue =
                            serde_json::from_value(value.clone()).context("invalid mark value")?;
                        let count = revision_item_count(conn, revision, &mut revision_cache)?;
                        if usize::try_from(index).map_or(true, |index| index > count) {
                            report.blocked.push(BlockedEntry {
                                key: key.clone(),
                                reason: format!("annotation index {index} is outside revision"),
                                revisions: vec![revision.to_string()],
                            });
                            continue;
                        }
                        let position = i64::try_from(index)?;
                        let current: Option<String> = conn
                            .query_row(
                                "SELECT label FROM studio.marks
                                 WHERE revision = ?1 AND position = ?2 AND kind = ?3",
                                params![revision, position, kind],
                                |row| row.get(0),
                            )
                            .optional()
                            .context("failed to read a mark")?;
                        if current.as_deref() != Some(parsed.label.as_str()) {
                            conn.execute(
                                "INSERT INTO studio.marks (revision, position, kind, label)
                                 VALUES (?1, ?2, ?3, ?4)
                                 ON CONFLICT(revision, position, kind)
                                 DO UPDATE SET label = excluded.label",
                                params![revision, position, kind, parsed.label],
                            )
                            .context("failed to write a synced mark")?;
                            report.changed += 1;
                        }
                    }
                    None => {
                        let position = i64::try_from(index)?;
                        let removed = conn
                            .execute(
                                "DELETE FROM studio.marks
                                 WHERE revision = ?1 AND position = ?2 AND kind = ?3",
                                params![revision, position, kind],
                            )
                            .context("failed to delete a synced mark")?;
                        if removed > 0 {
                            report.changed += 1;
                        }
                    }
                },
                KeyKind::View(name) => match state {
                    Some(value) => {
                        let parsed: ViewValue =
                            serde_json::from_value(value.clone()).context("invalid view value")?;
                        if current_view(conn, name)?.as_ref() != Some(&parsed) {
                            conn.execute("DELETE FROM studio.timeline WHERE name = ?1", [name])
                                .context("failed to replace a synced view timeline")?;
                            conn.execute("DELETE FROM studio.heads WHERE name = ?1", [name])
                                .context("failed to replace a synced view head")?;
                            for (position, revision) in parsed.revisions.iter().enumerate() {
                                conn.execute(
                                    "INSERT INTO studio.timeline (name, position, revision)
                                     VALUES (?1, ?2, ?3)",
                                    params![name, i64::try_from(position + 1)?, revision],
                                )
                                .context("failed to insert a synced view timeline entry")?;
                            }
                            conn.execute(
                                "INSERT INTO studio.heads (name, position) VALUES (?1, ?2)",
                                params![name, i64::try_from(parsed.head)?],
                            )
                            .context("failed to insert a synced view head")?;
                            let head_revision = &parsed.revisions[parsed.head - 1];
                            conn.execute(
                                "INSERT INTO studio.reflog (name, op, revision)
                                 VALUES (?1, 'org_sync', ?2)",
                                params![name, head_revision],
                            )
                            .context("failed to record a synced view head move")?;
                            report.changed += 1;
                        }
                    }
                    None => {
                        let existed: bool = conn
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM studio.heads WHERE name = ?1)",
                                [name],
                                |row| row.get(0),
                            )
                            .context("failed to inspect a synced view")?;
                        if existed {
                            conn.execute("DELETE FROM studio.timeline WHERE name = ?1", [name])
                                .context("failed to delete a synced view timeline")?;
                            conn.execute("DELETE FROM studio.heads WHERE name = ?1", [name])
                                .context("failed to delete a synced view head")?;
                            report.changed += 1;
                        }
                    }
                },
            }
        }
    }
    Ok(report)
}

fn projection_counts(raw: &BTreeMap<String, Value>) -> Value {
    let mut views = 0usize;
    let mut checkpoints = 0usize;
    let mut marks = 0usize;
    let mut library_states = 0usize;
    let mut collections = 0usize;
    let mut collection_members = 0usize;
    for key in raw.keys() {
        match parse_key(key) {
            Ok(KeyKind::View(_)) => views += 1,
            Ok(KeyKind::Checkpoint(_)) => checkpoints += 1,
            Ok(KeyKind::Mark { .. }) => marks += 1,
            Ok(KeyKind::LibraryState(_)) => library_states += 1,
            Ok(KeyKind::Collection(_)) => collections += 1,
            Ok(KeyKind::CollectionMember { .. }) => collection_members += 1,
            Err(_) => {}
        }
    }
    json!({
        "views": views,
        "checkpoints": checkpoints,
        "marks": marks,
        "library_states": library_states,
        "collections": collections,
        "collection_members": collection_members,
    })
}

fn normalize_blocked(mut entries: Vec<BlockedEntry>) -> Vec<BlockedEntry> {
    entries.sort_by(|left, right| {
        left.key
            .cmp(&right.key)
            .then_with(|| left.reason.cmp(&right.reason))
            .then_with(|| left.revisions.cmp(&right.revisions))
    });
    entries.dedup();
    entries
}

fn parse_include_comments(conn: &Connection) -> Result<bool> {
    meta_bool(conn, META_INCLUDE_COMMENTS)
}

pub(super) fn enable(conn: &Connection, _env: &ReplicaEnv<'_>, request: Enable) -> Result<Value> {
    ensure_schema(conn)?;
    let current_enabled = meta_bool(conn, META_ENABLED)?;
    let current_comments = parse_include_comments(conn)?;
    let requested_comments = request.include_comments.unwrap_or(current_comments);
    if !request.confirm {
        return Ok(json!({
            "op": "replica_org_enable",
            "confirmed": false,
            "enabled": current_enabled,
            "include_comments": current_comments,
            "requested": {
                "enabled": request.enabled,
                "include_comments": requested_comments,
            },
            "would_change": current_enabled != request.enabled
                || current_comments != requested_comments,
            "note": "re-send with confirm:true to change the local organization sync opt-in",
        }));
    }
    let instance =
        instance_id(conn, true)?.context("failed to create the organization instance")?;
    let changed = current_enabled != request.enabled || current_comments != requested_comments;
    meta_set(conn, META_ENABLED, if request.enabled { "1" } else { "0" })?;
    meta_set(
        conn,
        META_INCLUDE_COMMENTS,
        if requested_comments { "1" } else { "0" },
    )?;
    Ok(json!({
        "op": "replica_org_enable",
        "confirmed": true,
        "enabled": request.enabled,
        "include_comments": requested_comments,
        "instance_id": instance,
        "changed": changed,
        "encrypted": true,
        "scope": "organization",
        "next": "automatic cloud push/pull now syncs organization metadata; use replica_org_push with confirm:true or replica_org_pull with confirm:true explicitly",
    }))
}

pub(super) fn status(conn: &Connection, env: &ReplicaEnv<'_>) -> Result<Value> {
    ensure_schema(conn)?;
    let enabled = meta_bool(conn, META_ENABLED)?;
    let include_comments = parse_include_comments(conn)?;
    let comments_visible = enabled && include_comments;
    let instance = instance_id(conn, false)?;
    let instance_for_plan = instance.clone().unwrap_or_else(|| "preview".to_string());
    let local_ops = load_local_ops(conn)?;
    let mut vector = load_vector(conn)?;
    merge_knowledge(&mut vector, knowledge_from_ops(local_ops.values()));
    let mut wall = load_max_wall(conn)?;
    for op in local_ops.values() {
        wall = wall.max(op.wall_ms);
    }
    let policies = PolicySnapshot::load(
        conn,
        AccountPolicy::from_include_attachments(env.include_attachments),
    )?;
    let diff = compute_local_diff(
        conn,
        &policies,
        comments_visible,
        &instance_for_plan,
        &mut vector,
        &mut wall,
        now_ms(),
    )?;
    let local = read_local(conn, comments_visible)?;
    let counts = projection_counts(&local.raw);
    let conflicts = load_conflicts(conn, comments_visible)?;
    let remote_objects = env.backend.list(super::ORG_PREFIX)?.len();
    Ok(json!({
        "op": "replica_org_status",
        "enabled": enabled,
        "include_comments": include_comments,
        "instance_id": instance,
        "device_id": env.device_id,
        "remote": env.remote,
        "encrypted": true,
        "scope": "organization",
        "prefix": super::ORG_PREFIX,
        "remote_objects": remote_objects,
        "local_ops": local_ops.len(),
        "pending_local": diff.ops.len(),
        "counts": counts,
        "withheld": {
            "comments": diff.withheld_comments,
            "local_only": diff.withheld_local_only,
        },
        "blocked": normalize_blocked(diff.blocked),
        "conflicts": conflicts,
        "last_push_at": meta_get(conn, META_LAST_PUSH)?,
        "last_pull_at": meta_get(conn, META_LAST_PULL)?,
    }))
}

fn blocked_json(entries: &[BlockedEntry]) -> Vec<Value> {
    entries
        .iter()
        .map(|entry| {
            json!({
                "key": entry.key,
                "reason": entry.reason,
                "revisions": entry.revisions,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SyncKind {
    Pull,
    Push,
}

pub(super) fn preview(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    request: PreviewRequest,
) -> Result<Value> {
    let direction = request.direction.as_deref().unwrap_or("sync");
    let kind = match direction {
        "sync" | "push" => SyncKind::Push,
        "pull" => SyncKind::Pull,
        other => bail!("unknown preview direction `{other}`; expected sync, push, or pull"),
    };
    run_sync(conn, env, kind, false, "replica_org_preview", false)
}

pub(super) fn push(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    request: OrgPushRequest,
) -> Result<Value> {
    ensure_schema(conn)?;
    ensure_enabled(conn)?;
    run_sync(
        conn,
        env,
        SyncKind::Push,
        request.confirm,
        "replica_org_push",
        true,
    )
}

pub(super) fn pull(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    request: OrgPullRequest,
) -> Result<Value> {
    ensure_schema(conn)?;
    ensure_enabled(conn)?;
    run_sync(
        conn,
        env,
        SyncKind::Pull,
        request.confirm,
        "replica_org_pull",
        true,
    )
}

fn ensure_enabled(conn: &Connection) -> Result<()> {
    ensure!(
        meta_bool(conn, META_ENABLED)?,
        "studio organization sync is disabled; enable it with replica_org_enable \
         (confirm: true) before pushing or pulling"
    );
    Ok(())
}

pub(super) fn auto_sync(conn: &Connection, env: &ReplicaEnv<'_>) -> Result<Option<Value>> {
    if !enabled(conn)? {
        return Ok(None);
    }
    ensure_schema(conn)?;
    let result = run_sync(conn, env, SyncKind::Push, true, "replica_org_sync", true)?;
    Ok(Some(result))
}

pub(super) fn auto_pull(conn: &Connection, env: &ReplicaEnv<'_>) -> Result<Option<Value>> {
    if !enabled(conn)? {
        return Ok(None);
    }
    ensure_schema(conn)?;
    let result = run_sync(conn, env, SyncKind::Pull, true, "replica_org_sync", true)?;
    Ok(Some(result))
}

fn remote_replica_keys(env: &ReplicaEnv<'_>) -> Result<BTreeSet<String>> {
    Ok(env
        .backend
        .list(super::PREFIX)?
        .into_iter()
        .map(|object| object.key)
        .collect())
}

fn run_sync(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    kind: SyncKind,
    confirmed: bool,
    op_name: &str,
    require_enabled: bool,
) -> Result<Value> {
    ensure_schema(conn)?;
    let enabled = meta_bool(conn, META_ENABLED)?;
    if require_enabled && !enabled {
        ensure_enabled(conn)?;
    }
    let write_lock = if confirmed && kind == SyncKind::Push {
        Some(
            cloud::acquire_library_write_lock(env.backend, &env.key, None)
                .context("organization push requires the current library key and cloud lock")?
                .0,
        )
    } else {
        None
    };
    let remote = load_remote(env)?;
    let instance = match instance_id(conn, confirmed)? {
        Some(instance) => instance,
        None => "preview".to_string(),
    };
    crate::studio::drive::policy::ensure_schema(conn)?;
    let policies = &PolicySnapshot::load(
        conn,
        AccountPolicy::from_include_attachments(env.include_attachments),
    )?;
    let now = now_ms();
    let remote_wall = remote.ops.iter().map(|op| op.wall_ms).max().unwrap_or(0);
    let snapshot = conn
        .unchecked_transaction()
        .context("failed to begin the organization snapshot")?;
    let include_comments = parse_include_comments(&snapshot)?;
    let comments_visible = enabled && include_comments;
    let local_ops = load_local_ops(&snapshot)?;
    let stored_vector = load_vector(&snapshot)?;
    let stored_max_wall = load_max_wall(&snapshot)?;
    let mut vector = stored_vector.clone();
    merge_knowledge(&mut vector, knowledge_from_ops(local_ops.values()));
    let mut wall = stored_max_wall.max(remote_wall);
    for op in local_ops.values() {
        wall = wall.max(op.wall_ms);
    }
    let initial_local = read_local(&snapshot, comments_visible)?;
    let initial_baseline = load_baseline(&snapshot)?;
    let mut clock = DiffClock {
        instance: &instance,
        vector,
        wall,
        now,
    };
    let diff = compute_local_diff_from(
        &snapshot,
        policies,
        comments_visible,
        &initial_local,
        &initial_baseline,
        &mut clock,
    )?;
    snapshot
        .commit()
        .context("failed to finish the organization snapshot")?;
    let initial_changes: BTreeMap<String, Option<Value>> = diff
        .ops
        .iter()
        .map(|op| (op.key.clone(), op.value.clone()))
        .collect();
    let initial_blocked = diff.blocked.clone();
    let initial_local_raw = initial_local.raw;

    let mut all_ops = local_ops.clone();
    for op in &diff.ops {
        let op_id = op.id();
        match all_ops.get(&op_id) {
            Some(existing) => ensure!(
                existing == op,
                "new local organization operation `{op_id}` collides with a stored operation"
            ),
            None => {
                all_ops.insert(op_id, op.clone());
            }
        }
    }
    let mut new_remote_ops = Vec::new();
    let mut new_remote_count = 0usize;
    let mut ignored_comment_ops = 0usize;
    for mut op in remote.ops.clone() {
        if is_comment_key(&op.key) && !comments_visible {
            ignored_comment_ops += 1;
            continue;
        }
        let op_id = op.id();
        if let Some(existing) = all_ops.get(&op_id) {
            ensure!(
                existing == &op,
                "remote organization operation `{op_id}` conflicts with a local operation"
            );
        } else {
            new_remote_count += 1;
        }
        validate_and_normalize_op(&mut op)?;
        all_ops.insert(op_id, op.clone());
        new_remote_ops.push(op);
    }
    ensure!(
        all_ops.len() <= MAX_TOTAL_OPS,
        "merged organization log exceeds {MAX_TOTAL_OPS} operations"
    );
    let merge = merge_ops(&all_ops, comments_visible);
    let referenced = referenced_revisions(&merge.effective)?;
    let protected: BTreeSet<String> = diff.blocked.iter().map(|entry| entry.key.clone()).collect();

    if !confirmed {
        let local_now = read_local(conn, comments_visible)?;
        let replica_keys = remote_replica_keys(env)?;
        let mut planned_blocked = diff.blocked.clone();
        let mut would_download = Vec::new();
        let mut missing_remote_plan = Vec::new();
        let mut available: BTreeSet<String> = BTreeSet::new();
        for revision in &referenced {
            if super::local_exists(conn, revision)? {
                available.insert(revision.clone());
            } else if replica_keys.contains(&super::replica_object_key(&env.key, revision)) {
                would_download.push(revision.clone());
                available.insert(revision.clone());
            } else {
                missing_remote_plan.push(revision.clone());
            }
        }
        for (key, state) in &merge.effective {
            let Some(value) = state else {
                continue;
            };
            if protected.contains(key) || key_withheld_local_only(policies, key) {
                continue;
            }
            let missing: Vec<String> = key_revisions(key, value)?
                .into_iter()
                .filter(|revision| !available.contains(revision))
                .collect();
            if !missing.is_empty() {
                planned_blocked.push(BlockedEntry {
                    key: key.clone(),
                    reason: format!("missing revision content: {}", missing.join(", ")),
                    revisions: missing,
                });
            }
        }
        let mut changes = Vec::new();
        for (key, state) in &merge.effective {
            if protected.contains(key) || key_withheld_local_only(policies, key) {
                continue;
            }
            if let Some(value) = state {
                if !key_revisions(key, value)?
                    .iter()
                    .all(|revision| available.contains(revision))
                {
                    continue;
                }
            }
            match (state, local_now.raw.get(key)) {
                (Some(value), Some(current)) if value == current => {}
                (Some(_), _) => changes.push(json!({"key": key, "action": "set"})),
                (None, Some(_)) => changes.push(json!({"key": key, "action": "delete"})),
                (None, None) => {}
            }
        }
        let local_changes: Vec<Value> = diff
            .ops
            .iter()
            .map(|op| json!({"key": op.key, "action": op.action.as_str()}))
            .collect();
        let mut blocked_revisions = Vec::new();
        let mut revisions_to_upload = Vec::new();
        let mut revisions_present = Vec::new();
        let mut document_would_write = false;
        if kind == SyncKind::Push {
            let own_source: Vec<OrgOp> = if instance == "preview" {
                diff.ops.clone()
            } else {
                all_ops
                    .values()
                    .filter(|op| op.instance == instance)
                    .cloned()
                    .collect()
            };
            let mut own_ops = Vec::new();
            for op in own_source {
                match op_upload_block(conn, policies, comments_visible, &op)? {
                    Some(block) => {
                        if !planned_blocked
                            .iter()
                            .any(|seen| seen.key == block.key && seen.reason == block.reason)
                        {
                            planned_blocked.push(block);
                        }
                    }
                    None => own_ops.push(op),
                }
            }
            own_ops.sort_by_key(|op| op.seq);
            for revision in &referenced {
                if !super::local_exists(conn, revision)? {
                    if would_download.contains(revision) {
                        revisions_present.push(revision.clone());
                    }
                    continue;
                }
                if let Some(reason) = revision_upload_block_reason(conn, policies, revision)? {
                    blocked_revisions.push(json!({"revision": revision, "reason": reason}));
                    continue;
                }
                let key = super::replica_object_key(&env.key, revision);
                if replica_keys.contains(&key) {
                    revisions_present.push(revision.clone());
                } else {
                    revisions_to_upload.push(revision.clone());
                }
            }
            let digest = attachment_hash(
                &serde_json::to_vec(&own_ops)
                    .context("failed to encode organization operations for planning")?,
            );
            let instance_present = remote.instances.contains_key(&instance);
            let last_digest = meta_get(conn, META_LAST_PUSH_DIGEST)?;
            document_would_write = if own_ops.is_empty() && !instance_present {
                false
            } else {
                !(instance_present && last_digest.as_deref() == Some(digest.as_str()))
            };
        }
        return Ok(json!({
            "op": op_name,
            "preview": true,
            "confirmed": false,
            "writes": false,
            "enabled": enabled,
            "include_comments": include_comments,
            "instance_id": instance,
            "device_id": env.device_id,
            "remote": env.remote,
            "encrypted": true,
            "scope": "organization",
            "local_ops": {
                "pending": diff.ops.len(),
                "total": all_ops.len(),
            },
            "local_changes": local_changes,
            "remote_ops": {
                "loaded": remote.ops.len(),
                "new": new_remote_count,
                "ignored_private_comments": ignored_comment_ops,
            },
            "would_apply": changes,
            "would_apply_count": changes.len(),
            "conflicts": merge.conflicts,
            "blocked": blocked_json(&normalize_blocked(planned_blocked)),
            "withheld": {
                "comments": diff.withheld_comments,
                "local_only": diff.withheld_local_only,
            },
            "revisions": {
                "to_upload": revisions_to_upload,
                "present": revisions_present,
                "to_download": would_download,
                "missing_remote": missing_remote_plan,
                "blocked": blocked_revisions,
            },
            "document": {
                "would_write": document_would_write,
            },
        }));
    }

    crate::studio::library::ensure_schema(conn)?;
    let mut revisions_pulled = 0usize;
    let mut missing_remote = Vec::new();
    let mut to_pull = Vec::new();
    for revision in &referenced {
        if super::local_exists(conn, revision)? {
            continue;
        }
        let key = super::replica_object_key(&env.key, revision);
        if env.backend.get(&key)?.is_some() {
            to_pull.push(revision.clone());
        } else {
            missing_remote.push(revision.clone());
        }
    }
    for chunk in to_pull.chunks(REVISION_BATCH) {
        let result = super::pull(
            conn,
            env,
            super::PullRequest {
                revisions: chunk.to_vec(),
            },
        )
        .with_context(|| {
            format!(
                "failed to pull referenced revision(s): {}",
                chunk.join(", ")
            )
        })?;
        revisions_pulled += result["imported"].as_u64().unwrap_or(0) as usize;
    }

    let commit_now = now_ms();
    let (diff, all_ops, merge, referenced, apply_report) = {
        let tx =
            rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
                .context("failed to begin the organization merge transaction")?;
        ensure!(
            meta_bool(&tx, META_ENABLED)? == enabled,
            "organization sync configuration changed while downloading; retry the sync"
        );
        let current_comments = parse_include_comments(&tx)?;
        ensure!(
            current_comments == include_comments,
            "organization sync privacy settings changed while downloading; retry the sync"
        );
        let commit_visible = enabled && current_comments;
        let commit_policies = &PolicySnapshot::load(
            &tx,
            AccountPolicy::from_include_attachments(env.include_attachments),
        )?;
        ensure!(
            instance_id(&tx, false)?.as_deref() == Some(instance.as_str()),
            "organization sync instance changed while syncing; retry"
        );
        ensure!(
            load_vector(&tx)? == stored_vector && load_max_wall(&tx)? == stored_max_wall,
            "organization sync state changed while downloading; retry the sync"
        );
        ensure!(
            load_local_ops(&tx)? == local_ops,
            "local organization operations changed while downloading; retry the sync"
        );
        ensure!(
            load_baseline(&tx)? == initial_baseline,
            "organization projection baseline changed while downloading; retry the sync"
        );
        let mut commit_vector = stored_vector.clone();
        merge_knowledge(&mut commit_vector, knowledge_from_ops(local_ops.values()));
        let mut commit_wall = stored_max_wall.max(remote_wall);
        for op in local_ops.values() {
            commit_wall = commit_wall.max(op.wall_ms);
        }
        let mut commit_clock = DiffClock {
            instance: &instance,
            vector: commit_vector,
            wall: commit_wall,
            now: commit_now,
        };
        let (final_diff, final_protected) = recompute_local_diff(
            &tx,
            commit_policies,
            commit_visible,
            InitialLocalView {
                local: &initial_local_raw,
                baseline: &initial_baseline,
                changes: &initial_changes,
                blocked: &initial_blocked,
            },
            &mut commit_clock,
        )?;
        let mut final_all_ops = local_ops.clone();
        for op in &final_diff.ops {
            let op_id = op.id();
            match final_all_ops.get(&op_id) {
                Some(existing) => ensure!(
                    existing == op,
                    "new local organization operation `{op_id}` collides with a stored operation"
                ),
                None => {
                    final_all_ops.insert(op_id, op.clone());
                }
            }
        }
        for op in &new_remote_ops {
            let op_id = op.id();
            if let Some(existing) = final_all_ops.get(&op_id) {
                ensure!(
                    existing == op,
                    "remote organization operation `{op_id}` conflicts with a local operation"
                );
            } else {
                final_all_ops.insert(op_id, op.clone());
            }
        }
        ensure!(
            final_all_ops.len() <= MAX_TOTAL_OPS,
            "merged organization log exceeds {MAX_TOTAL_OPS} operations"
        );
        let final_merge = merge_ops(&final_all_ops, commit_visible);
        let final_conflicts: Vec<Value> = final_merge
            .conflicts
            .iter()
            .filter(|conflict| {
                conflict["key"]
                    .as_str()
                    .is_none_or(|key| !key_withheld_local_only(commit_policies, key))
            })
            .cloned()
            .collect();
        let final_referenced = referenced_revisions(&final_merge.effective)?;
        insert_ops(&tx, &final_diff.ops)?;
        insert_ops(&tx, &new_remote_ops)?;
        let apply_report = apply_effective(
            &tx,
            commit_policies,
            &final_merge.effective,
            commit_visible,
            &final_protected,
        )?;
        refresh_conflicts(
            &tx,
            &final_conflicts,
            &apply_report.extra_conflicts,
            commit_visible,
        )?;
        refresh_baseline_with(&tx, commit_policies, commit_visible, &final_protected)?;
        let knowledge = knowledge_from_ops(final_all_ops.values());
        meta_set(
            &tx,
            META_VECTOR,
            &serde_json::to_string(&knowledge).context("failed to encode the causal vector")?,
        )?;
        let max_wall = final_all_ops
            .values()
            .map(|op| op.wall_ms)
            .max()
            .unwrap_or(0)
            .max(commit_now);
        meta_set(&tx, META_MAX_WALL, &max_wall.to_string())?;
        meta_set(&tx, META_LAST_PULL, &now_rfc3339())?;
        tx.commit()
            .context("failed to commit the organization merge")?;
        (
            final_diff,
            final_all_ops,
            final_merge,
            final_referenced,
            apply_report,
        )
    };

    let mut revisions_uploaded = 0usize;
    let mut revisions_present = 0usize;
    let mut blocked_revisions = Vec::new();
    let mut blocked_ops = Vec::new();
    let mut objects_written = 0usize;
    let mut unchanged = false;
    let mut remote_final_count = remote.objects;
    if kind == SyncKind::Push {
        let lock = write_lock
            .as_ref()
            .context("confirmed organization push requires a cloud write lock")?;
        let upload_policies = &PolicySnapshot::load(
            conn,
            AccountPolicy::from_include_attachments(env.include_attachments),
        )?;
        let mut allowed = Vec::new();
        for revision in &referenced {
            if !super::local_exists(conn, revision)? {
                continue;
            }
            if let Some(reason) = revision_upload_block_reason(conn, upload_policies, revision)? {
                blocked_revisions.push(json!({"revision": revision, "reason": reason}));
            } else {
                allowed.push(revision.clone());
            }
        }
        for chunk in allowed.chunks(REVISION_BATCH) {
            let result = super::push_locked(
                conn,
                env,
                super::PushRequest {
                    revisions: chunk.to_vec(),
                    confirm: true,
                },
                lock,
            )
            .with_context(|| {
                format!(
                    "failed to upload referenced revision(s): {}",
                    chunk.join(", ")
                )
            })?;
            if let Some(results) = result["results"].as_array() {
                for row in results {
                    match row["status"].as_str() {
                        Some("uploaded") => revisions_uploaded += 1,
                        Some("present") => revisions_present += 1,
                        _ => {}
                    }
                }
            }
        }
        let mut own_ops = Vec::new();
        for op in all_ops.values().filter(|op| op.instance == instance) {
            match op_upload_block(conn, upload_policies, comments_visible, op)? {
                Some(block) => blocked_ops.push(block),
                None => own_ops.push(op.clone()),
            }
        }
        own_ops.sort_by_key(|op| op.seq);
        let own_bytes =
            serde_json::to_vec(&own_ops).context("failed to encode organization operations")?;
        let digest = attachment_hash(&own_bytes);
        let instance_present = remote.instances.contains_key(&instance);
        let last_digest = meta_get(conn, META_LAST_PUSH_DIGEST)?;
        let skip_write = instance_present && last_digest.as_deref() == Some(digest.as_str());
        if skip_write {
            unchanged = true;
        } else if !(own_ops.is_empty() && !instance_present) {
            let doc = OrgDocument {
                format: DOC_FORMAT.to_string(),
                version: ORG_VERSION,
                instance: instance.clone(),
                device: env.device_id.clone(),
                updated_ms: now_ms(),
                ops: own_ops,
            };
            let plaintext = serde_json::to_vec(&doc)
                .context("failed to encode the organization sync document")?;
            ensure!(
                plaintext.len() <= MAX_DOC_BYTES,
                "organization sync document exceeds the {MAX_DOC_BYTES} byte limit"
            );
            let id = org_object_id(&env.key, &instance);
            let ciphertext = cloud::encrypt(&plaintext, &env.key, &org_aad(&id))
                .context("failed to encrypt the organization sync document")?;
            let object_key = org_object_key(&env.key, &instance);
            cloud::validate_library_write_locked(env.backend, &env.key, None)?;
            lock.ensure_held()?;
            env.backend
                .put(&object_key, &ciphertext)
                .context("failed to upload the organization sync document")?;
            meta_set(conn, META_LAST_PUSH_DIGEST, &digest)?;
            meta_set(conn, META_LAST_PUSH, &now_rfc3339())?;
            objects_written = 1;
            if !instance_present {
                remote_final_count += 1;
            }
        } else {
            unchanged = true;
        }
    }

    let local = read_local(conn, comments_visible)?;
    let counts = projection_counts(&local.raw);
    let conflicts = load_conflicts(conn, comments_visible)?;
    let mut blocked = diff.blocked;
    blocked.extend(apply_report.blocked);
    blocked.extend(blocked_ops);
    let blocked = normalize_blocked(blocked);
    Ok(json!({
        "op": op_name,
        "preview": false,
        "confirmed": true,
        "writes": true,
        "enabled": enabled,
        "include_comments": include_comments,
        "instance_id": instance,
        "device_id": env.device_id,
        "remote": env.remote,
        "encrypted": true,
        "scope": "organization",
        "local_ops": {
            "created": diff.ops.len(),
            "total": all_ops.len(),
        },
        "remote_ops": {
            "loaded": remote.ops.len(),
            "new": new_remote_count,
            "ignored_private_comments": ignored_comment_ops,
        },
        "merged": {
            "keys": merge.effective.len(),
            "applied": apply_report.changed,
            "conflicts": conflicts.len(),
        },
        "counts": counts,
        "withheld": {
            "comments": diff.withheld_comments,
            "local_only": diff.withheld_local_only,
        },
        "blocked": blocked_json(&blocked),
        "conflicts": conflicts,
        "revisions": {
            "uploaded": revisions_uploaded,
            "present": revisions_present,
            "pulled": revisions_pulled,
            "missing_remote": missing_remote,
            "blocked": blocked_revisions,
        },
        "objects": {
            "remote": remote_final_count,
            "written": objects_written,
            "unchanged": unchanged,
        },
    }))
}

pub(super) fn resolve(conn: &Connection, env: &ReplicaEnv<'_>, request: Resolve) -> Result<Value> {
    resolve_inner(conn, env, request, false)
}

/// Resolve a conflict received through the restricted Web bridge. The
/// authoritative web restriction is enforced inside the same Immediate
/// transaction as the conflict/candidate check, so a concurrent state change
/// cannot downgrade a web request into an arbitrary write.
pub(super) fn resolve_web(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    request: Resolve,
) -> Result<Value> {
    resolve_inner(conn, env, request, true)
}

fn resolve_inner(
    conn: &Connection,
    env: &ReplicaEnv<'_>,
    request: Resolve,
    strict_web: bool,
) -> Result<Value> {
    ensure_schema(conn)?;
    crate::studio::library::ensure_schema(conn)?;
    let _ = parse_key(&request.key)?;
    if request.choose.is_some() && (request.action.is_some() || request.value.is_some()) {
        bail!("`replica_org_resolve` accepts either `choose` or `action`/`value`, not both");
    }
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .context("failed to begin the resolution transaction")?;
    let enabled = meta_bool(&tx, META_ENABLED)?;
    let include_comments = parse_include_comments(&tx)?;
    let comments_visible = enabled && include_comments;
    let policies = &PolicySnapshot::load(
        &tx,
        AccountPolicy::from_include_attachments(env.include_attachments),
    )?;
    if key_withheld_local_only(policies, &request.key) {
        bail!(
            "organization key `{}` belongs to a local-only session and cannot be synchronized",
            request.key
        );
    }
    let (action, resolved_value) = resolve_authoritative_target(&tx, &request, strict_web)?;
    let normalized = match (&action, &resolved_value) {
        (OrgAction::Set, Some(value)) => Some(normalize_value(&request.key, value)?),
        (OrgAction::Set, None) => bail!("set resolution requires a value"),
        (OrgAction::Delete, Some(_)) => bail!("delete resolution must not carry a value"),
        (OrgAction::Delete, None) => None,
    };
    if let Some(value) = &normalized {
        match parse_key(&request.key)? {
            KeyKind::View(_) => {
                for revision in key_revisions(&request.key, value)? {
                    ensure!(
                        super::local_exists(&tx, &revision)?,
                        "revision `{revision}` is not available locally; pull it before resolving"
                    );
                }
            }
            KeyKind::Checkpoint(_) => {
                for revision in key_revisions(&request.key, value)? {
                    ensure!(
                        super::local_exists(&tx, &revision)?,
                        "revision `{revision}` is not available locally; pull it before resolving"
                    );
                }
            }
            KeyKind::Mark {
                revision, index, ..
            } => {
                ensure!(
                    super::local_exists(&tx, revision)?,
                    "revision `{revision}` is not available locally; pull it before resolving"
                );
                let mut cache = BTreeMap::new();
                let count = revision_item_count(&tx, revision, &mut cache)?;
                ensure!(
                    usize::try_from(index).is_ok_and(|index| index <= count),
                    "annotation index {index} is outside revision `{revision}`"
                );
            }
            KeyKind::CollectionMember { collection, .. } => {
                ensure!(
                    library_org::collection_exists(&tx, collection)?,
                    "collection `{collection}` is not present locally"
                );
            }
            KeyKind::LibraryState(_) | KeyKind::Collection(_) => {}
        }
        if let Some(block) = key_block_reason(&tx, policies, &request.key, value)? {
            bail!("resolution could not be applied: {}", block.reason);
        }
    }
    let local_ops = load_local_ops(&tx)?;
    let mut vector = load_vector(&tx)?;
    merge_knowledge(&mut vector, knowledge_from_ops(local_ops.values()));
    let mut wall = load_max_wall(&tx)?;
    for op in local_ops.values() {
        wall = wall.max(op.wall_ms);
    }
    let instance = instance_id(&tx, true)?.context("failed to create the organization instance")?;
    let seq = vector.get(&instance).copied().unwrap_or(0) + 1;
    let deps = vector.clone();
    let wall_ms = next_wall(&mut wall, now_ms());
    let op = OrgOp {
        instance,
        seq,
        wall_ms,
        key: request.key.clone(),
        action,
        value: normalized,
        deps,
    };
    ensure!(
        local_ops.len() < MAX_TOTAL_OPS,
        "organization operation log exceeds {MAX_TOTAL_OPS} entries"
    );
    let mut ops_after = local_ops.clone();
    ops_after.insert(op.id(), op.clone());
    let merge = merge_ops(&ops_after, comments_visible);
    let target_state = merge.effective.get(&request.key).cloned().unwrap_or(None);
    let mut target_map = BTreeMap::new();
    target_map.insert(request.key.clone(), target_state.clone());
    insert_ops(&tx, std::slice::from_ref(&op))?;
    let protected = BTreeSet::new();
    let report = apply_effective(&tx, policies, &target_map, comments_visible, &protected)?;
    ensure!(
        report.blocked.is_empty(),
        "resolution could not be applied: {}",
        report
            .blocked
            .iter()
            .map(|entry| entry.reason.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    );
    ensure!(
        report.extra_conflicts.is_empty(),
        "resolution could not be applied: a collection with that name already exists"
    );
    refresh_conflicts(
        &tx,
        &merge.conflicts,
        &report.extra_conflicts,
        comments_visible,
    )?;
    refresh_baseline_key(&tx, policies, comments_visible, &request.key)?;
    let knowledge = knowledge_from_ops(ops_after.values());
    meta_set(
        &tx,
        META_VECTOR,
        &serde_json::to_string(&knowledge).context("failed to encode the causal vector")?,
    )?;
    meta_set(&tx, META_MAX_WALL, &wall.to_string())?;
    tx.commit().context("failed to commit the resolution")?;
    let conflicts = load_conflicts(conn, comments_visible)?;
    Ok(json!({
        "op": "replica_org_resolve",
        "key": request.key,
        "resolved": true,
        "action": action.as_str(),
        "applied": report.changed,
        "effective": effective_json(&target_state),
        "conflicts": conflicts,
    }))
}

/// Authoritative target validation shared by the trusted CLI resolution and
/// the restricted web bridge (`strict_web`). The returned value is the value
/// that will actually be normalized and stored, never a client-supplied
/// collection body when resolving a `collection_name` collision.
fn resolve_authoritative_target(
    conn: &Connection,
    request: &Resolve,
    strict_web: bool,
) -> Result<(OrgAction, Option<Value>)> {
    ensure_schema(conn)?;
    let enabled = meta_bool(conn, META_ENABLED)?;
    let include_comments = parse_include_comments(conn)?;
    if is_comment_key(&request.key) && !include_comments {
        bail!("private comments are excluded by default; enable include_comments before resolving a comment");
    }
    ensure!(
        enabled,
        "studio organization sync is disabled; enable it with replica_org_enable \
         (confirm: true) before resolving conflicts"
    );
    let comments_visible = enabled && include_comments;
    let conflicts = load_conflicts(conn, comments_visible)?;
    if let Some(choose) = request.choose.as_deref() {
        let conflict = conflicts
            .iter()
            .find(|conflict| conflict["key"].as_str() == Some(request.key.as_str()))
            .with_context(|| format!("no active conflict exists for `{}`", request.key))?;
        if choose == "delete" {
            if strict_web {
                bail!(
                    "the web bridge requires `choose` to name a real conflict candidate operation"
                );
            }
            return Ok((OrgAction::Delete, None));
        }
        let candidates = conflict["candidates"]
            .as_array()
            .context("organization conflict has no candidates")?;
        let candidate = candidates
            .iter()
            .find(|candidate| candidate["op"].as_str() == Some(choose))
            .with_context(|| {
                format!(
                    "candidate `{choose}` is not part of the conflict for `{}`",
                    request.key
                )
            })?;
        let action = match candidate["action"].as_str() {
            Some("set") => OrgAction::Set,
            Some("delete") => OrgAction::Delete,
            other => bail!("conflict candidate has unknown action `{other:?}`"),
        };
        let value = if action == OrgAction::Set {
            Some(
                candidate
                    .get("value")
                    .cloned()
                    .context("conflict candidate is missing its value")?,
            )
        } else {
            None
        };
        return Ok((action, value));
    }

    let action = request
        .action
        .as_deref()
        .context("`replica_org_resolve` requires `choose` or `action`")?;
    let requested_action = match action {
        "set" => OrgAction::Set,
        "delete" => OrgAction::Delete,
        other => bail!("unknown resolve action `{other}`; expected set or delete"),
    };
    match requested_action {
        OrgAction::Set => ensure!(
            request.value.is_some(),
            "`replica_org_resolve` with action `set` requires `value`"
        ),
        OrgAction::Delete => ensure!(
            request.value.is_none(),
            "`replica_org_resolve` with action `delete` must not include `value`"
        ),
    }

    let direct_conflict = conflicts
        .iter()
        .find(|conflict| conflict["key"].as_str() == Some(request.key.as_str()));
    if direct_conflict.is_some() {
        if strict_web {
            bail!(
                "the web bridge only accepts `choose` with a real conflict candidate; \
                 arbitrary resolution writes are not available"
            );
        }
        return Ok((requested_action, request.value.clone()));
    }

    let collision = conflicts
        .iter()
        .find(|conflict| {
            conflict["kind"].as_str() == Some("name_collision")
                && conflict["key"]
                    .as_str()
                    .is_some_and(|key| key.starts_with("collection_name:"))
                && conflict["candidates"].as_array().is_some_and(|candidates| {
                    candidates
                        .iter()
                        .any(|candidate| candidate["key"].as_str() == Some(request.key.as_str()))
                })
        })
        .with_context(|| format!("no active conflict exists for `{}`", request.key))?;
    let candidates = collision["candidates"]
        .as_array()
        .context("organization conflict has no candidates")?;
    let candidate = candidates
        .iter()
        .find(|candidate| candidate["key"].as_str() == Some(request.key.as_str()))
        .context("name collision candidate disappeared")?;
    let collection_id = request
        .key
        .strip_prefix("collection:")
        .context("name collision resolution requires a `collection:<id>` key")?;
    let candidate_id = candidate["id"]
        .as_str()
        .or_else(|| {
            candidate["key"]
                .as_str()
                .and_then(|key| key.strip_prefix("collection:"))
        })
        .unwrap_or_default();
    ensure!(
        candidate_id == collection_id,
        "name collision candidate does not match the target collection"
    );
    match requested_action {
        OrgAction::Delete => Ok((OrgAction::Delete, None)),
        OrgAction::Set => {
            let client_value = request
                .value
                .as_ref()
                .context("`replica_org_resolve` with action `set` requires `value`")?;
            let client_object = client_value
                .as_object()
                .context("collection rename resolution requires a JSON object `value`")?;
            for key in client_object.keys() {
                ensure!(
                    matches!(key.as_str(), "id" | "name" | "description" | "rules"),
                    "collection rename resolution does not allow field `{key}`"
                );
            }
            if let Some(id) = client_object.get("id") {
                ensure!(
                    id.as_str() == Some(collection_id),
                    "collection rename resolution `id` must match the conflict collection"
                );
            }
            let name = client_object
                .get("name")
                .and_then(Value::as_str)
                .context("collection rename resolution requires a string `name`")?;
            // Server retains the conflict candidate's description, rules and
            // identity; only the requested name is taken from the confirmation.
            let mut server_value = candidate
                .get("value")
                .filter(|value| value.is_object())
                .cloned()
                .or(local_collection_value(conn, collection_id)?)
                .with_context(|| {
                    format!(
                        "conflict candidate for `{collection_id}` is missing its collection value"
                    )
                })?;
            let server_object = server_value
                .as_object_mut()
                .context("conflict candidate collection value is not an object")?;
            server_object.insert("id".to_string(), Value::String(collection_id.to_string()));
            server_object.insert("name".to_string(), Value::String(name.to_string()));
            Ok((OrgAction::Set, Some(server_value)))
        }
    }
}

/// Restricted bridge validation: the local desktop surface may resolve only by choosing
/// a real active conflict candidate or by the constrained `collection_name`
/// candidate delete/rename path above.
pub fn validate_web_org_resolve(conn: &Connection, request: &Value) -> Result<()> {
    let Some(object) = request.as_object() else {
        bail!("organization resolution request must be a JSON object");
    };
    let mut fields = object.clone();
    if let Some(op) = fields.remove("op") {
        ensure!(
            op.as_str() == Some("replica_org_resolve"),
            "invalid web organization resolution operation"
        );
    }
    let request = serde_json::from_value::<Resolve>(Value::Object(fields))
        .context("invalid `replica_org_resolve` request")?;
    if request.choose.is_some() && (request.action.is_some() || request.value.is_some()) {
        bail!("`replica_org_resolve` accepts either `choose` or `action`/`value`, not both");
    }
    let _ = resolve_authoritative_target(conn, &request, true)?;
    let policies = PolicySnapshot::load(conn, AccountPolicy::default())?;
    if key_withheld_local_only(&policies, &request.key) {
        bail!(
            "organization key `{}` belongs to a local-only session and cannot be synchronized",
            request.key
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::schema;
    use crate::cloud::CloudBackend;
    use crate::record::global_session_id_for;
    use crate::studio::drive::policy::{self, Attachments, PolicyFields, SyncMode, Target};
    use crate::studio::edit::Item;
    use std::path::Path;

    fn test_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory database");
        store::init(&conn).expect("initialize studio store");
        conn
    }

    fn archive_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        schema::init_schema(&conn).expect("initialize archive schema");
        store::init(&conn).expect("initialize studio store");
        conn
    }

    fn env<'a>(backend: &'a cloud::LocalDirBackend, key: [u8; 32], device: &str) -> ReplicaEnv<'a> {
        ReplicaEnv {
            backend,
            key,
            device_id: device.to_string(),
            remote: "file://fixture".to_string(),
            include_attachments: true,
        }
    }

    fn run(conn: &Connection, env: &ReplicaEnv<'_>, request: Value) -> Value {
        crate::studio::replica::execute_with_env(conn, env, request).expect("org request")
    }

    fn run_err(conn: &Connection, env: &ReplicaEnv<'_>, request: Value) -> String {
        format!(
            "{:#}",
            crate::studio::replica::execute_with_env(conn, env, request)
                .expect_err("org request must fail")
        )
    }

    fn op(conn: &Connection, request: Value) -> Value {
        crate::studio::execute(conn, request).expect("studio request")
    }

    fn enable(conn: &Connection, env: &ReplicaEnv<'_>, include_comments: bool) -> Value {
        run(
            conn,
            env,
            json!({
                "op": "replica_org_enable",
                "enabled": true,
                "include_comments": include_comments,
                "confirm": true,
            }),
        )
    }

    fn provenance(tag: &str) -> String {
        attachment_hash(tag.as_bytes())
    }

    fn message_item(source: &str, tag: &str, index: u64, text: &str) -> Item {
        Item {
            source: source.to_string(),
            revision: provenance(tag),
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

    fn attachment_item(source: &str, tag: &str) -> Item {
        Item {
            source: source.to_string(),
            revision: provenance(tag),
            index: 1,
            kind: "event".to_string(),
            record_ref: None,
            value: json!({
                "kind": "attachment",
                "media_type": "image/png",
                "name": "shot.png",
                "at": null,
                "hash": attachment_hash(b"data"),
                "bytes": 4,
            }),
        }
    }

    fn seed_revision(conn: &Connection, items: &[Item]) -> String {
        store::save(conn, items).expect("save revision")
    }

    fn view_head(conn: &Connection, name: &str) -> Option<String> {
        let views = op(conn, json!({"op": "views"}));
        views.as_array().and_then(|views| {
            views
                .iter()
                .find(|view| view["name"].as_str() == Some(name))
                .and_then(|view| view["revision"].as_str())
                .map(str::to_string)
        })
    }

    fn marks(conn: &Connection, revision: &str) -> Vec<Value> {
        op(conn, json!({"op": "marks", "revision": revision}))
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    fn seed_archive_session(conn: &Connection, provider: &str, session: &str) -> String {
        let records = vec![crate::test_fixtures::terminal_record(
            session, 1, "cmd", "out",
        )];
        crate::archive::store::upsert_session(
            conn,
            &crate::archive::store::SessionUpsert {
                provider,
                session_id: session,
                source_path: Path::new(&format!("/repo/{provider}/{session}.jsonl")),
                cwd: Some("/repo"),
                workspace_key: "repo-key",
                title: Some(session),
                stamp: (1, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("seed archive session");
        global_session_id_for(provider, session)
    }

    fn make_local_only(conn: &Connection, provider: &str, session: &str, canonical_id: &str) {
        let target = Target {
            canonical_id: canonical_id.to_string(),
            provider: provider.to_string(),
            session_id: session.to_string(),
            local: true,
            offloaded: false,
        };
        policy::save(
            conn,
            &target,
            PolicyFields {
                sync: Some(SyncMode::LocalOnly),
                ..PolicyFields::default()
            },
            0,
        )
        .expect("store local-only policy");
    }

    #[test]
    fn opt_in_round_trip_syncs_views_marks_and_revisions_and_keeps_comments_private() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [7_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let b = test_conn();
        let r0 = seed_revision(&a, &[message_item("claude/example", "r0", 1, "draft")]);
        op(&a, json!({"op": "show", "revision": r0, "name": "work"}));
        op(
            &a,
            json!({"op": "checkpoint", "revision": r0, "name": "start"}),
        );
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "keep"}),
        );
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "comment", "label": "private-secret"}),
        );

        let error = run_err(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert!(error.contains("disabled"), "{error}");
        let planned_enable = run(
            &a,
            &env_a,
            json!({"op": "replica_org_enable", "enabled": true}),
        );
        assert_eq!(planned_enable["confirmed"], false);
        assert_eq!(planned_enable["enabled"], false);
        let preview = run(&a, &env_a, json!({"op": "replica_org_preview"}));
        assert_eq!(preview["writes"], false);
        assert_eq!(preview["local_ops"]["pending"], 3);
        assert!(backend
            .list(super::super::ORG_PREFIX)
            .expect("list")
            .is_empty());

        let enabled = enable(&a, &env_a, false);
        assert_eq!(enabled["enabled"], true);
        assert_eq!(enabled["include_comments"], false);
        let pushed = run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert_eq!(pushed["confirmed"], true);
        assert_eq!(pushed["withheld"]["comments"], 1);
        assert_eq!(pushed["blocked"].as_array().expect("blocked").len(), 0);
        assert_eq!(pushed["conflicts"].as_array().expect("conflicts").len(), 0);
        assert_eq!(pushed["revisions"]["uploaded"], 1);
        assert_eq!(pushed["objects"]["written"], 1);
        assert_eq!(
            backend
                .list(super::super::ORG_PREFIX)
                .expect("org objects")
                .len(),
            1
        );
        assert_eq!(
            backend
                .list(super::super::PREFIX)
                .expect("replica objects")
                .len(),
            1
        );
        let remote = load_remote(&env_a).expect("inspect remote");
        assert!(remote.ops.iter().all(|op| !op.key.contains(":comment")));
        assert!(!serde_json::to_string(&remote.ops)
            .expect("encode")
            .contains("private-secret"));

        enable(&b, &env_b, false);
        let plan = run(&b, &env_b, json!({"op": "replica_org_preview"}));
        assert_eq!(plan["writes"], false);
        assert_eq!(plan["revisions"]["to_download"][0], r0);
        assert!(store::items(&b, &r0).is_err());
        let pulled = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(pulled["revisions"]["pulled"], 1);
        assert_eq!(pulled["conflicts"].as_array().expect("conflicts").len(), 0);
        assert_eq!(store::items(&b, &r0).expect("revision").len(), 1);
        assert_eq!(view_head(&b, "work"), Some(r0.clone()));
        let checkpoints = op(&b, json!({"op": "checkpoints"}));
        assert_eq!(checkpoints[0]["name"], "start");
        let b_marks = marks(&b, &r0);
        assert_eq!(b_marks.len(), 1);
        assert_eq!(b_marks[0]["kind"], "pin");
        assert_eq!(b_marks[0]["label"], "keep");

        let again = run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert_eq!(again["local_ops"]["created"], 0);
        assert_eq!(again["revisions"]["uploaded"], 0);
        assert_eq!(again["revisions"]["present"], 1);
        assert_eq!(again["objects"]["written"], 0);
        assert_eq!(again["objects"]["unchanged"], true);
        let again_b = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(again_b["local_ops"]["created"], 0);
        assert_eq!(again_b["merged"]["applied"], 0);
        assert_eq!(again_b["conflicts"].as_array().expect("conflicts").len(), 0);

        enable(&a, &env_a, true);
        let comment_push = run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert_eq!(comment_push["withheld"]["comments"], 0);
        assert_eq!(comment_push["local_ops"]["created"], 1);
        let plan_b = run(&b, &env_b, json!({"op": "replica_org_preview"}));
        assert!(
            plan_b["remote_ops"]["ignored_private_comments"]
                .as_u64()
                .unwrap_or(0)
                >= 1
        );
        enable(&b, &env_b, true);
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        let b_marks = marks(&b, &r0);
        assert!(b_marks
            .iter()
            .any(|mark| mark["kind"] == "comment" && mark["label"] == "private-secret"));
    }

    #[test]
    fn view_timeline_history_and_undo_redo_sync_across_devices() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [9_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let b = test_conn();
        let r0 = seed_revision(&a, &[message_item("claude/example", "r0", 1, "zero")]);
        let r1 = seed_revision(&a, &[message_item("claude/example", "r1", 1, "one")]);
        op(&a, json!({"op": "show", "revision": r0, "name": "work"}));
        op(
            &a,
            json!({"op": "show", "revision": r1, "name": "work", "expected": r0}),
        );
        enable(&a, &env_a, false);
        let pushed = run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert_eq!(pushed["revisions"]["uploaded"], 2);
        enable(&b, &env_b, false);
        let pulled = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(pulled["revisions"]["pulled"], 2);
        assert_eq!(view_head(&b, "work"), Some(r1.clone()));
        let undone = op(&b, json!({"op": "undo", "name": "work", "expected": r1}));
        assert_eq!(undone["revision"], r0);
        assert_eq!(view_head(&b, "work"), Some(r0.clone()));
        let redone = op(&b, json!({"op": "redo", "name": "work", "expected": r0}));
        assert_eq!(redone["revision"], r1);
        op(&b, json!({"op": "undo", "name": "work", "expected": r1}));
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&a, "work"), Some(r0.clone()));
        let redone = op(&a, json!({"op": "redo", "name": "work", "expected": r0}));
        assert_eq!(redone["revision"], r1);
    }

    #[test]
    fn concurrent_view_edits_keep_both_sides_and_resolve_explicitly() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [11_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let b = test_conn();
        let r0 = seed_revision(&a, &[message_item("claude/example", "r0", 1, "zero")]);
        let r1 = seed_revision(&a, &[message_item("claude/example", "r1", 1, "one")]);
        let r2 = seed_revision(&a, &[message_item("claude/example", "r2", 1, "two")]);
        run(
            &a,
            &env_a,
            json!({"op": "replica_push", "revisions": [r0, r1, r2], "confirm": true}),
        );
        run(
            &b,
            &env_b,
            json!({"op": "replica_pull", "revisions": [r0, r1, r2]}),
        );
        op(&a, json!({"op": "show", "revision": r0, "name": "work"}));
        enable(&a, &env_a, false);
        enable(&b, &env_b, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&b, "work"), Some(r0.clone()));

        op(
            &a,
            json!({"op": "show", "revision": r1, "name": "work", "expected": r0}),
        );
        op(
            &b,
            json!({"op": "show", "revision": r2, "name": "work", "expected": r0}),
        );
        let a_push = run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert_eq!(a_push["conflicts"].as_array().expect("conflicts").len(), 0);
        let b_push = run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_conflicts = b_push["conflicts"].as_array().expect("conflicts");
        assert_eq!(b_conflicts.len(), 1);
        assert_eq!(b_conflicts[0]["key"], "view:work");
        assert_eq!(b_conflicts[0]["kind"], "concurrent_update");
        let b_candidates = b_conflicts[0]["candidates"].as_array().expect("candidates");
        assert_eq!(b_candidates.len(), 2);
        let candidate_revisions: Vec<String> = b_candidates
            .iter()
            .filter_map(|candidate| {
                candidate["value"]["revisions"]
                    .as_array()
                    .and_then(|revisions| revisions.get(1))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert!(candidate_revisions.contains(&r1));
        assert!(candidate_revisions.contains(&r2));
        let b_head = view_head(&b, "work").expect("view after merge");
        assert!(b_head == r1 || b_head == r2);

        let a_pull = run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        let a_conflicts = a_pull["conflicts"].as_array().expect("conflicts");
        assert_eq!(a_conflicts.len(), 1);
        assert_eq!(view_head(&a, "work"), Some(b_head));

        let r1_candidate = a_conflicts[0]["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .find(|candidate| {
                candidate["value"]["revisions"]
                    .as_array()
                    .and_then(|revisions| revisions.get(1))
                    .and_then(Value::as_str)
                    == Some(r1.as_str())
            })
            .expect("r1 candidate")
            .clone();
        let candidate_id = r1_candidate["op"].as_str().expect("candidate id");
        let resolved = run(
            &a,
            &env_a,
            json!({"op": "replica_org_resolve", "key": "view:work", "choose": candidate_id}),
        );
        assert_eq!(resolved["resolved"], true);
        assert_eq!(
            resolved["conflicts"].as_array().expect("conflicts").len(),
            0
        );
        assert_eq!(view_head(&a, "work"), Some(r1.clone()));
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let final_pull = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(
            final_pull["conflicts"].as_array().expect("conflicts").len(),
            0
        );
        assert_eq!(view_head(&b, "work"), Some(r1));
    }

    #[test]
    fn delete_tombstone_beats_offline_edit_and_survives_until_explicit_resolve() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [13_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let b = test_conn();
        let items = [message_item("claude/example", "r0", 1, "zero")];
        let r0 = seed_revision(&a, &items);
        assert_eq!(seed_revision(&b, &items), r0);
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "original"}),
        );
        enable(&a, &env_a, false);
        enable(&b, &env_b, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(marks(&b, &r0)[0]["label"], "original");

        op(
            &b,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "edited-offline"}),
        );
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin"}),
        );
        assert!(marks(&a, &r0).is_empty());
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_push = run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let conflicts = b_push["conflicts"].as_array().expect("conflicts");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0]["kind"], "delete_edit");
        assert!(marks(&b, &r0).is_empty(), "offline edit must not resurrect");
        let a_pull = run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        let conflicts = a_pull["conflicts"].as_array().expect("conflicts");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0]["effective"]["action"], "delete");
        assert!(marks(&a, &r0).is_empty());
        let repeated = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(
            repeated["conflicts"].as_array().expect("conflicts").len(),
            1
        );
        assert!(marks(&b, &r0).is_empty());

        let candidate = conflicts[0]["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .find(|candidate| candidate["action"] == "set")
            .expect("set candidate")
            .clone();
        let candidate_id = candidate["op"].as_str().expect("candidate id");
        let key_name = format!("mark:{r0}:1:pin");
        let resolved = run(
            &a,
            &env_a,
            json!({"op": "replica_org_resolve", "key": key_name, "choose": candidate_id}),
        );
        assert_eq!(resolved["resolved"], true);
        assert_eq!(
            resolved["conflicts"].as_array().expect("conflicts").len(),
            0
        );
        assert_eq!(marks(&a, &r0)[0]["label"], "edited-offline");
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_pull = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(b_pull["conflicts"].as_array().expect("conflicts").len(), 0);
        assert_eq!(marks(&b, &r0)[0]["label"], "edited-offline");
    }

    #[test]
    fn library_collections_states_and_deletions_sync_and_obey_local_only() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [17_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = archive_conn();
        let b = archive_conn();
        for conn in [&a, &b] {
            seed_archive_session(conn, "terminal", "alpha");
            seed_archive_session(conn, "terminal", "beta");
            seed_archive_session(conn, "terminal", "gamma");
        }
        let beta_id = global_session_id_for("terminal", "beta");
        make_local_only(&a, "terminal", "beta", &beta_id);
        let created = op(
            &a,
            json!({
                "op": "collection_create",
                "name": "Research",
                "description": "papers",
                "rules": [{"effect": "include", "field": "provider", "op": "eq", "value": "claude"}],
            }),
        );
        let collection_id = created["collection"]["id"]
            .as_str()
            .expect("collection id")
            .to_string();
        op(
            &a,
            json!({
                "op": "collection_add",
                "collection": collection_id,
                "sessions": ["terminal/alpha", "terminal/beta"],
            }),
        );
        op(
            &a,
            json!({"op": "library_archive", "sessions": ["terminal/alpha", "terminal/beta"]}),
        );
        op(
            &a,
            json!({"op": "library_trash", "sessions": ["terminal/gamma"]}),
        );
        enable(&a, &env_a, false);
        let pushed = run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        assert_eq!(pushed["blocked"].as_array().expect("blocked").len(), 0);
        assert!(pushed["withheld"]["local_only"].as_u64().unwrap_or(0) >= 2);
        let remote = load_remote(&env_a).expect("inspect remote");
        assert!(remote.ops.iter().all(|op| {
            !op.key.contains(&beta_id)
                && !serde_json::to_string(op)
                    .expect("encode")
                    .contains(&beta_id)
        }));
        assert!(remote
            .ops
            .iter()
            .any(|op| op.key == format!("collection:{collection_id}")));

        enable(&b, &env_b, false);
        let pulled = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(pulled["conflicts"].as_array().expect("conflicts").len(), 0);
        let archived = op(&b, json!({"op": "library_list", "state": "archived"}));
        let archived_ids: Vec<&str> = archived["items"]
            .as_array()
            .expect("items")
            .iter()
            .filter_map(|item| item["session_id"].as_str())
            .collect();
        assert_eq!(archived_ids, vec!["alpha"]);
        let trashed = op(&b, json!({"op": "library_list", "state": "trashed"}));
        assert_eq!(trashed["total"], 1);
        let collections = op(&b, json!({"op": "collection_list"}));
        assert_eq!(collections["collections"][0]["name"], "Research");
        assert_eq!(collections["collections"][0]["explicit_members"], 1);
        let explained = op(
            &b,
            json!({"op": "collection_explain", "collection": collection_id, "session": "terminal/alpha"}),
        );
        assert_eq!(explained["membership"]["member"], true);
        assert_eq!(explained["membership"]["explicit"], true);
        let beta_explained = op(
            &b,
            json!({"op": "collection_explain", "collection": collection_id, "session": "terminal/beta"}),
        );
        assert_eq!(beta_explained["membership"]["member"], false);

        op(
            &b,
            json!({
                "op": "collection_update",
                "collection": collection_id,
                "name": "Papers",
                "description": "updated",
            }),
        );
        op(
            &b,
            json!({
                "op": "collection_remove",
                "collection": collection_id,
                "sessions": ["terminal/alpha"],
            }),
        );
        op(
            &b,
            json!({"op": "library_restore", "sessions": ["terminal/alpha"]}),
        );
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let a_pull = run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(a_pull["conflicts"].as_array().expect("conflicts").len(), 0);
        let repeat_pull = run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(repeat_pull["merged"]["applied"], 0);
        assert_eq!(
            repeat_pull["conflicts"]
                .as_array()
                .expect("conflicts")
                .len(),
            0
        );
        let collections = op(&a, json!({"op": "collection_list"}));
        assert_eq!(collections["collections"][0]["name"], "Papers");
        assert_eq!(collections["collections"][0]["description"], "updated");
        let alpha_explained = op(
            &a,
            json!({"op": "collection_explain", "collection": collection_id, "session": "terminal/alpha"}),
        );
        assert_eq!(alpha_explained["membership"]["explicit"], false);
        assert_eq!(alpha_explained["membership"]["member"], false);
        let archived = op(&a, json!({"op": "library_list", "state": "archived"}));
        let archived_ids: Vec<&str> = archived["items"]
            .as_array()
            .expect("items")
            .iter()
            .filter_map(|item| item["session_id"].as_str())
            .collect();
        assert_eq!(
            archived_ids,
            vec!["beta"],
            "alpha was restored, beta stays local-only"
        );

        op(
            &b,
            json!({
                "op": "collection_update",
                "collection": collection_id,
                "description": "offline-edit",
            }),
        );
        op(
            &a,
            json!({"op": "collection_delete", "collection": collection_id}),
        );
        assert_eq!(
            op(&a, json!({"op": "collection_list"}))["collections"]
                .as_array()
                .expect("collections")
                .len(),
            0
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_push = run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let conflicts = b_push["conflicts"].as_array().expect("conflicts");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0]["key"], format!("collection:{collection_id}"));
        assert_eq!(conflicts[0]["kind"], "delete_edit");
        assert_eq!(
            op(&b, json!({"op": "collection_list"}))["collections"]
                .as_array()
                .expect("collections")
                .len(),
            0,
            "offline collection edit must not resurrect a deletion"
        );
    }

    #[test]
    fn wrong_key_and_unauthorized_history_or_attachments_are_never_transmitted() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [19_u8; 32];
        let env_a = ReplicaEnv {
            backend: &backend,
            key,
            device_id: "device-a".to_string(),
            remote: "file://fixture".to_string(),
            include_attachments: false,
        };
        let env_b = env(&backend, key, "device-b");
        let wrong = ReplicaEnv {
            backend: &backend,
            key: [20_u8; 32],
            device_id: "device-b".to_string(),
            remote: "file://fixture".to_string(),
            include_attachments: true,
        };
        let a = test_conn();
        let b = test_conn();
        let private_id = global_session_id_for("claude", "private-run");
        make_local_only(&a, "claude", "private-run", &private_id);
        let private_rev = seed_revision(
            &a,
            &[message_item(&private_id, "private", 1, "secret text")],
        );
        let attachment_rev =
            seed_revision(&a, &[attachment_item("claude/attach-run", "attachment")]);
        let public_rev = seed_revision(
            &a,
            &[message_item(
                "claude/public-run",
                "public",
                1,
                "public text",
            )],
        );
        op(
            &a,
            json!({"op": "show", "revision": private_rev, "name": "secret"}),
        );
        op(
            &a,
            json!({"op": "show", "revision": attachment_rev, "name": "with-image"}),
        );
        op(
            &a,
            json!({"op": "show", "revision": public_rev, "name": "public"}),
        );
        enable(&a, &env_a, false);
        let preview = run(&a, &env_a, json!({"op": "replica_org_preview"}));
        let planned_blocked = preview["blocked"].as_array().expect("blocked");
        assert!(planned_blocked.iter().any(|entry| {
            entry["key"] == "view:secret"
                && entry["reason"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("local-only")
        }));
        assert!(planned_blocked.iter().any(|entry| {
            entry["key"] == "view:with-image"
                && entry["reason"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("strips attachments")
        }));
        let pushed = run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let blocked = pushed["blocked"].as_array().expect("blocked");
        assert!(blocked.iter().any(|entry| entry["key"] == "view:secret"));
        assert!(blocked
            .iter()
            .any(|entry| entry["key"] == "view:with-image"));
        let remote = load_remote(&env_a).expect("inspect remote");
        let keys: Vec<&str> = remote.ops.iter().map(|op| op.key.as_str()).collect();
        assert!(keys.contains(&"view:public"));
        assert!(!keys.contains(&"view:secret"));
        assert!(!keys.contains(&"view:with-image"));
        assert!(backend
            .get(&super::super::replica_object_key(&env_a.key, &public_rev))
            .expect("read public")
            .is_some());
        assert!(backend
            .get(&super::super::replica_object_key(&env_a.key, &private_rev))
            .expect("read private")
            .is_none());
        assert!(backend
            .get(&super::super::replica_object_key(
                &env_a.key,
                &attachment_rev
            ))
            .expect("read attachment")
            .is_none());

        enable(&b, &env_b, false);
        let error = run_err(
            &b,
            &wrong,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(
            error.contains("library key") || error.contains("decrypt"),
            "{error}"
        );
        assert!(view_head(&b, "public").is_none());
        assert!(load_local_ops(&b).expect("ops").is_empty());
        assert_eq!(
            backend.list(super::super::ORG_PREFIX).expect("org").len(),
            1
        );
        assert!(backend
            .get(&super::super::replica_object_key(&env_a.key, &public_rev))
            .expect("read public")
            .is_some());

        let pulled = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(pulled["revisions"]["pulled"], 1);
        assert_eq!(view_head(&b, "public"), Some(public_rev.clone()));
        assert!(view_head(&b, "secret").is_none());
        assert!(view_head(&b, "with-image").is_none());
        assert!(store::items(&b, &private_rev).is_err());
        assert!(store::items(&b, &attachment_rev).is_err());
    }

    #[test]
    fn drive_push_and_pull_workflows_trigger_organization_sync() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [23_u8; 32];
        let org_env_a = env(&backend, key, "device-a");
        let org_env_b = env(&backend, key, "device-b");
        let a = archive_conn();
        let b = archive_conn();
        seed_archive_session(&a, "terminal", "synced");
        seed_archive_session(&b, "terminal", "synced");
        let r0 = seed_revision(&a, &[message_item("claude/example", "r0", 1, "zero")]);
        op(&a, json!({"op": "show", "revision": r0, "name": "work"}));
        enable(&a, &org_env_a, false);
        enable(&b, &org_env_b, false);
        let drive_a = crate::studio::drive::DriveEnv {
            backend: &backend,
            key,
            device_id: "drive-a".to_string(),
            remote: "file://fixture".to_string(),
            account_attachments: Attachments::Include,
            excluded_sessions: BTreeSet::new(),
        };
        let drive_b = crate::studio::drive::DriveEnv {
            backend: &backend,
            key,
            device_id: "drive-b".to_string(),
            remote: "file://fixture".to_string(),
            account_attachments: Attachments::Include,
            excluded_sessions: BTreeSet::new(),
        };
        let pushed = crate::studio::drive::execute_with_env(
            &a,
            &drive_a,
            json!({"op": "drive_push", "mode": "auto"}),
        )
        .expect("drive push");
        assert_eq!(pushed["org_sync"]["confirmed"], true);
        assert_eq!(
            backend.list(super::super::ORG_PREFIX).expect("org").len(),
            1
        );
        let pulled = crate::studio::drive::execute_with_env(
            &b,
            &drive_b,
            json!({"op": "drive_pull", "mode": "auto"}),
        )
        .expect("drive pull");
        assert_eq!(pulled["org_sync"]["confirmed"], true);
        assert_eq!(view_head(&b, "work"), Some(r0.clone()));
        assert!(store::items(&b, &r0).is_ok());
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum HookPoint {
        Get,
        Put,
    }

    struct HookBackend<'a> {
        inner: &'a cloud::LocalDirBackend,
        trigger_key: String,
        point: HookPoint,
        hook: std::cell::RefCell<Option<Box<dyn FnMut() + 'a>>>,
        fired: std::cell::Cell<bool>,
    }

    impl<'a> HookBackend<'a> {
        fn new(
            inner: &'a cloud::LocalDirBackend,
            trigger_key: String,
            point: HookPoint,
            hook: impl FnMut() + 'a,
        ) -> Self {
            Self {
                inner,
                trigger_key,
                point,
                hook: std::cell::RefCell::new(Some(Box::new(hook))),
                fired: std::cell::Cell::new(false),
            }
        }

        fn fire(&self, key: &str, point: HookPoint) {
            if point == self.point && key == self.trigger_key {
                if let Some(mut hook) = self.hook.borrow_mut().take() {
                    self.fired.set(true);
                    hook();
                }
            }
        }
    }

    impl CloudBackend for HookBackend<'_> {
        fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
            self.fire(key, HookPoint::Put);
            self.inner.put(key, bytes)
        }

        fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
            self.fire(key, HookPoint::Put);
            self.inner.put_if_absent(key, bytes)
        }

        fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
            let bytes = self.inner.get(key)?;
            self.fire(key, HookPoint::Get);
            Ok(bytes)
        }

        fn delete(&self, key: &str) -> Result<()> {
            self.inner.delete(key)
        }

        fn list(&self, prefix: &str) -> Result<Vec<cloud::CloudObject>> {
            self.inner.list(prefix)
        }
    }

    fn file_conns() -> (tempfile::TempDir, Connection, Connection) {
        let dir = tempfile::tempdir().expect("local database home");
        let path = dir.path().join("archive.db");
        let open = || {
            let conn = Connection::open(&path).expect("open file database");
            conn.busy_timeout(std::time::Duration::from_millis(5_000))
                .expect("set busy timeout");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("enable foreign keys");
            conn
        };
        let first = open();
        first
            .pragma_update(None, "journal_mode", "WAL")
            .expect("enable WAL");
        schema::init_schema(&first).expect("initialize archive schema");
        store::init(&first).expect("initialize studio store");
        let second = open();
        store::init(&second).expect("initialize second studio connection");
        (dir, first, second)
    }

    fn hook_env<'a>(backend: &'a HookBackend<'_>, key: [u8; 32], device: &str) -> ReplicaEnv<'a> {
        ReplicaEnv {
            backend,
            key,
            device_id: device.to_string(),
            remote: "file://fixture".to_string(),
            include_attachments: true,
        }
    }

    fn conflict(conn: &Connection, key: &str) -> Option<Value> {
        load_conflicts(conn, true)
            .expect("load conflicts")
            .into_iter()
            .find(|conflict| conflict["key"].as_str() == Some(key))
    }

    fn own_ops(conn: &Connection, instance: &str) -> Vec<OrgOp> {
        load_local_ops(conn)
            .expect("load local ops")
            .into_values()
            .filter(|op| op.instance == instance)
            .collect()
    }

    fn candidate_revisions(conflict: &Value) -> Vec<String> {
        conflict["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .filter_map(|candidate| {
                candidate["value"]["revisions"]
                    .as_array()
                    .and_then(|revisions| revisions.last())
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect()
    }

    #[test]
    fn concurrent_view_edit_during_download_is_preserved_and_propagates() {
        let remote = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(remote.path().to_path_buf());
        let key = [31_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let (_b_home, b, b2) = file_conns();
        let r0 = seed_revision(&a, &[message_item("claude/example", "t1-r0", 1, "zero")]);
        let r1 = seed_revision(&a, &[message_item("claude/example", "t1-r1", 1, "one")]);
        let r2 = seed_revision(&a, &[message_item("claude/example", "t1-r2", 1, "two")]);
        assert_eq!(
            seed_revision(&b, &[message_item("claude/example", "t1-r0", 1, "zero")]),
            r0
        );
        assert_eq!(
            seed_revision(&b, &[message_item("claude/example", "t1-r2", 1, "two")]),
            r2
        );
        op(&a, json!({"op": "show", "revision": r0, "name": "work"}));
        enable(&a, &env_a, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        enable(&b, &env_b, false);
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&b, "work"), Some(r0.clone()));

        op(
            &a,
            json!({"op": "show", "revision": r1, "name": "work", "expected": r0}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );

        let hook_key = super::super::replica_object_key(&key, &r1);
        let hook_backend = HookBackend::new(&backend, hook_key, HookPoint::Get, || {
            op(
                &b2,
                json!({"op": "show", "revision": r2, "name": "work", "expected": r0}),
            );
        });
        let env_b_hook = hook_env(&hook_backend, key, "device-b");
        let pulled = run(
            &b,
            &env_b_hook,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(hook_backend.fired.get(), "concurrent edit hook must run");
        assert_eq!(
            view_head(&b, "work"),
            Some(r2.clone()),
            "local view edit must survive the download"
        );
        let view_conflict = conflict(&b, "view:work").expect("view conflict must be recorded");
        assert_eq!(view_conflict["kind"], "concurrent_update");
        let candidates = candidate_revisions(&view_conflict);
        assert!(candidates.contains(&r1), "{candidates:?}");
        assert!(candidates.contains(&r2), "{candidates:?}");
        assert_eq!(
            own_ops(&b, pulled["instance_id"].as_str().expect("instance"))
                .iter()
                .filter(|op| op.key == "view:work")
                .count(),
            1
        );

        let retried = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&b, "work"), Some(r2.clone()));
        assert!(conflict(&b, "view:work").is_some());
        assert_eq!(retried["local_ops"]["created"], 0);
        assert_eq!(
            own_ops(&b, retried["instance_id"].as_str().expect("instance"))
                .iter()
                .filter(|op| op.key == "view:work")
                .count(),
            1
        );

        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let a_pulled = run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&a, "work"), Some(r2.clone()));
        let a_conflict = conflict(&a, "view:work").expect("peer conflict");
        let local_candidate = a_conflict["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .find(|candidate| {
                candidate["value"]["revisions"]
                    .as_array()
                    .and_then(|revisions| revisions.last())
                    .and_then(Value::as_str)
                    == Some(r2.as_str())
            })
            .expect("r2 candidate")
            .clone();
        let resolved = run(
            &a,
            &env_a,
            json!({
                "op": "replica_org_resolve",
                "key": "view:work",
                "choose": local_candidate["op"],
            }),
        );
        assert_eq!(resolved["resolved"], true);
        assert!(conflict(&a, "view:work").is_none());
        assert_eq!(view_head(&a, "work"), Some(r2.clone()));
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(conflict(&b, "view:work").is_none());
        assert_eq!(view_head(&b, "work"), Some(r2.clone()));
        assert_eq!(
            a_pulled["conflicts"].as_array().expect("conflicts").len(),
            1
        );
    }

    #[test]
    fn concurrent_mark_library_state_and_collection_during_download_are_preserved() {
        let remote = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(remote.path().to_path_buf());
        let key = [37_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = archive_conn();
        let (_b_home, b, b2) = file_conns();
        for conn in [&a, &b] {
            seed_archive_session(conn, "terminal", "alpha");
        }
        let alpha_id = global_session_id_for("terminal", "alpha");
        let r0 = seed_revision(&a, &[message_item("claude/example", "t2-r0", 1, "zero")]);
        assert_eq!(
            seed_revision(&b, &[message_item("claude/example", "t2-r0", 1, "zero")]),
            r0
        );
        let r1 = seed_revision(&a, &[message_item("claude/example", "t2-r1", 1, "one")]);
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "base"}),
        );
        op(
            &a,
            json!({"op": "library_archive", "sessions": ["terminal/alpha"]}),
        );
        let created = op(
            &a,
            json!({"op": "collection_create", "name": "Research", "description": "base"}),
        );
        let collection_id = created["collection"]["id"]
            .as_str()
            .expect("collection id")
            .to_string();
        op(
            &a,
            json!({"op": "collection_add", "collection": collection_id, "sessions": ["terminal/alpha"]}),
        );
        enable(&a, &env_a, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_enabled = enable(&b, &env_b, false);
        let b_instance = b_enabled["instance_id"]
            .as_str()
            .expect("instance")
            .to_string();
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(marks(&b, &r0)[0]["label"], "base");

        op(&a, json!({"op": "show", "revision": r1, "name": "work"}));
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "remote"}),
        );
        op(
            &a,
            json!({"op": "library_trash", "sessions": ["terminal/alpha"]}),
        );
        op(
            &a,
            json!({"op": "collection_update", "collection": collection_id, "description": "remote"}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );

        let hook_key = super::super::replica_object_key(&key, &r1);
        let hook_backend = HookBackend::new(&backend, hook_key, HookPoint::Get, || {
            op(
                &b2,
                json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "local-edit"}),
            );
            op(
                &b2,
                json!({"op": "library_restore", "sessions": ["terminal/alpha"]}),
            );
            op(
                &b2,
                json!({"op": "collection_update", "collection": collection_id, "description": "local-edit"}),
            );
        });
        let env_b_hook = hook_env(&hook_backend, key, "device-b");
        run(
            &b,
            &env_b_hook,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(hook_backend.fired.get());

        assert_eq!(marks(&b, &r0)[0]["label"], "local-edit");
        let active = op(&b, json!({"op": "library_list", "state": "active"}));
        assert!(
            active["items"]
                .as_array()
                .expect("items")
                .iter()
                .any(|item| item["session_id"] == "alpha"),
            "local restore during download must survive"
        );
        let collections = op(&b, json!({"op": "collection_list"}));
        assert_eq!(collections["collections"][0]["description"], "local-edit");
        let mark_conflict = conflict(&b, &format!("mark:{r0}:1:pin")).expect("mark conflict");
        assert_eq!(mark_conflict["kind"], "concurrent_update");
        let state_conflict =
            conflict(&b, &format!("library_state:{alpha_id}")).expect("library state conflict");
        assert_eq!(state_conflict["kind"], "delete_edit");
        let collection_conflict =
            conflict(&b, &format!("collection:{collection_id}")).expect("collection conflict");
        assert_eq!(collection_conflict["kind"], "concurrent_update");
        let mark_candidates: Vec<&str> = mark_conflict["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .filter_map(|candidate| candidate["value"]["label"].as_str())
            .collect();
        assert!(mark_candidates.contains(&"remote"));
        assert!(mark_candidates.contains(&"local-edit"));
        assert_eq!(own_ops(&b, &b_instance).len(), 3);

        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(marks(&b, &r0)[0]["label"], "local-edit");
        let collections = op(&b, json!({"op": "collection_list"}));
        assert_eq!(collections["collections"][0]["description"], "local-edit");
        let active = op(&b, json!({"op": "library_list", "state": "active"}));
        assert!(active["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["session_id"] == "alpha"));
        assert_eq!(own_ops(&b, &b_instance).len(), 3);
        assert!(conflict(&b, &format!("mark:{r0}:1:pin")).is_some());
        assert!(conflict(&b, &format!("library_state:{alpha_id}")).is_some());
        assert!(conflict(&b, &format!("collection:{collection_id}")).is_some());

        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(marks(&a, &r0)[0]["label"], "local-edit");
        let collections = op(&a, json!({"op": "collection_list"}));
        assert_eq!(collections["collections"][0]["description"], "local-edit");
        let active = op(&a, json!({"op": "library_list", "state": "active"}));
        assert!(active["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["session_id"] == "alpha"));
        assert!(conflict(&a, &format!("mark:{r0}:1:pin")).is_some());
        assert!(conflict(&a, &format!("library_state:{alpha_id}")).is_some());
        assert!(conflict(&a, &format!("collection:{collection_id}")).is_some());
    }

    #[test]
    fn concurrent_local_only_and_config_change_during_download_are_safe() {
        let remote = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(remote.path().to_path_buf());
        let key = [41_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = archive_conn();
        let (_b_home, b, b2) = file_conns();
        for conn in [&a, &b] {
            seed_archive_session(conn, "terminal", "alpha");
        }
        let alpha_id = global_session_id_for("terminal", "alpha");
        let r1 = seed_revision(&a, &[message_item("claude/example", "t3-r1", 1, "one")]);
        op(&a, json!({"op": "show", "revision": r1, "name": "work"}));
        op(
            &a,
            json!({"op": "library_archive", "sessions": ["terminal/alpha"]}),
        );
        let created = op(
            &a,
            json!({"op": "collection_create", "name": "Private", "description": "team"}),
        );
        let collection_id = created["collection"]["id"]
            .as_str()
            .expect("collection id")
            .to_string();
        op(
            &a,
            json!({"op": "collection_add", "collection": collection_id, "sessions": ["terminal/alpha"]}),
        );
        enable(&a, &env_a, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_enabled = enable(&b, &env_b, false);
        let b_instance = b_enabled["instance_id"]
            .as_str()
            .expect("instance")
            .to_string();
        let hook_key = super::super::replica_object_key(&key, &r1);
        let hook_backend = HookBackend::new(&backend, hook_key, HookPoint::Get, || {
            op(
                &b2,
                json!({"op": "library_trash", "sessions": ["terminal/alpha"]}),
            );
            make_local_only(&b2, "terminal", "alpha", &alpha_id);
        });
        let env_b_hook = hook_env(&hook_backend, key, "device-b");
        run(
            &b,
            &env_b_hook,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(hook_backend.fired.get());
        let trashed = op(&b, json!({"op": "library_list", "state": "trashed"}));
        assert!(trashed["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["session_id"] == "alpha"));
        let explained = op(
            &b,
            json!({"op": "collection_explain", "collection": collection_id, "session": "terminal/alpha"}),
        );
        assert_eq!(explained["membership"]["explicit"], false);
        assert!(own_ops(&b, &b_instance)
            .iter()
            .all(|op| !op.key.contains(&alpha_id)));
        assert!(load_baseline(&b)
            .expect("baseline")
            .keys()
            .all(|key| !key.contains(&alpha_id)));
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let remote_ops = load_remote(&env_b).expect("remote").ops;
        assert!(remote_ops
            .iter()
            .filter(|op| op.instance == b_instance)
            .all(|op| !op.key.contains(&alpha_id)));

        let trashed = op(&b, json!({"op": "library_list", "state": "trashed"}));
        assert!(trashed["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["session_id"] == "alpha"));
    }

    #[test]
    fn concurrent_config_or_baseline_change_rejects_the_sync_without_partial_state() {
        let remote = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(remote.path().to_path_buf());
        let key = [43_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let (_b_home, b, b2) = file_conns();
        let r0 = seed_revision(&a, &[message_item("claude/example", "t3b-r0", 1, "zero")]);
        let r1 = seed_revision(&a, &[message_item("claude/example", "t3b-r1", 1, "one")]);
        let r2 = seed_revision(&a, &[message_item("claude/example", "t3b-r2", 1, "two")]);
        assert_eq!(
            seed_revision(&b, &[message_item("claude/example", "t3b-r0", 1, "zero")]),
            r0
        );
        assert_eq!(
            seed_revision(&b, &[message_item("claude/example", "t3b-r2", 1, "two")]),
            r2
        );
        op(&a, json!({"op": "show", "revision": r0, "name": "work"}));
        enable(&a, &env_a, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        enable(&b, &env_b, false);
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&b, "work"), Some(r0.clone()));
        let baseline_before = load_baseline(&b).expect("baseline");
        let ops_before = load_local_ops(&b).expect("ops");

        op(
            &a,
            json!({"op": "show", "revision": r1, "name": "work", "expected": r0}),
        );
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "remote"}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );

        let hook_key = super::super::replica_object_key(&key, &r1);
        let hook_backend = HookBackend::new(&backend, hook_key, HookPoint::Get, || {
            op(
                &b2,
                json!({"op": "show", "revision": r2, "name": "work", "expected": r0}),
            );
            run(
                &b2,
                &env_b,
                json!({"op": "replica_org_enable", "enabled": false, "confirm": true}),
            );
        });
        let env_b_hook = hook_env(&hook_backend, key, "device-b");
        let error = run_err(
            &b,
            &env_b_hook,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(hook_backend.fired.get());
        assert!(
            error.contains("configuration changed") || error.contains("disabled"),
            "{error}"
        );
        assert_eq!(view_head(&b, "work"), Some(r2.clone()));
        assert!(marks(&b, &r0).is_empty());
        assert_eq!(load_baseline(&b).expect("baseline"), baseline_before);
        assert_eq!(load_local_ops(&b).expect("ops"), ops_before);
        assert!(load_conflicts(&b, true).expect("conflicts").is_empty());

        run(
            &b,
            &env_b,
            json!({"op": "replica_org_enable", "enabled": true, "confirm": true}),
        );
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&b, "work"), Some(r2.clone()));
        let view_conflict = conflict(&b, "view:work").expect("retry conflict");
        assert!(candidate_revisions(&view_conflict).contains(&r2));

        let baseline_before = load_baseline(&b).expect("baseline");
        let ops_before = load_local_ops(&b).expect("ops");
        let r3 = seed_revision(&a, &[message_item("claude/example", "t3b-r3", 1, "three")]);
        op(
            &a,
            json!({"op": "show", "revision": r3, "name": "work", "expected": r1}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let a_ops_before = load_local_ops(&a).expect("a ops");
        let hook_key = super::super::replica_object_key(&key, &r3);
        let baseline_conn = &b2;
        let hook_backend = HookBackend::new(&backend, hook_key, HookPoint::Get, move || {
            baseline_conn
                .execute(
                    "DELETE FROM studio.studio_org_projection WHERE key = 'view:work'",
                    [],
                )
                .expect("concurrent baseline edit");
        });
        let env_b_hook = hook_env(&hook_backend, key, "device-b");
        let error = run_err(
            &b,
            &env_b_hook,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(hook_backend.fired.get());
        assert!(error.contains("baseline changed"), "{error}");
        assert_eq!(view_head(&b, "work"), Some(r2.clone()));
        assert_ne!(load_baseline(&b).expect("baseline"), baseline_before);
        assert_eq!(load_local_ops(&b).expect("ops"), ops_before);
        assert_eq!(load_local_ops(&a).expect("a ops"), a_ops_before);
    }

    #[test]
    fn downloaded_revision_does_not_turn_a_blocked_local_mark_into_a_fake_edit() {
        let remote = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(remote.path().to_path_buf());
        let key = [47_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let (_b_home, b, _b2) = file_conns();
        let r1 = seed_revision(&a, &[message_item("claude/example", "t4-r1", 1, "one")]);
        op(&a, json!({"op": "show", "revision": r1, "name": "work"}));
        enable(&a, &env_a, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        enable(&b, &env_b, false);
        b.execute(
            "INSERT INTO studio.marks (revision, position, kind, label) VALUES (?1, 1, 'pin', 'pending')",
            [&r1],
        )
        .expect("stage blocked local mark");

        let first = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(view_head(&b, "work"), Some(r1.clone()));
        assert_eq!(first["local_ops"]["created"], 0);
        assert_eq!(marks(&b, &r1)[0]["label"], "pending");
        assert!(!load_local_ops(&b)
            .expect("ops")
            .values()
            .any(|op| op.key == format!("mark:{r1}:1:pin")));
        assert!(!load_baseline(&b)
            .expect("baseline")
            .contains_key(&format!("mark:{r1}:1:pin")));

        let second = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(second["local_ops"]["created"], 1);
        assert!(load_local_ops(&b)
            .expect("ops")
            .values()
            .any(|op| op.key == format!("mark:{r1}:1:pin")));
        assert!(load_baseline(&b)
            .expect("baseline")
            .contains_key(&format!("mark:{r1}:1:pin")));

        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert_eq!(marks(&a, &r1)[0]["label"], "pending");
    }
    #[test]
    fn resolve_requires_enabled_state_and_an_active_conflict() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [29_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let a = test_conn();
        let r0 = seed_revision(&a, &[message_item("claude/example", "r0", 1, "zero")]);
        op(&a, json!({"op": "show", "revision": r0, "name": "work"}));

        for request in [
            json!({"op": "replica_org_resolve", "key": "view:missing", "action": "delete"}),
            json!({"op": "replica_org_resolve", "key": "view:missing", "action": "set", "value": {"name": "missing", "revisions": [r0], "head": 1}}),
            json!({"op": "replica_org_resolve", "key": "view:work", "action": "delete"}),
            json!({"op": "replica_org_resolve", "key": "view:missing", "choose": "delete"}),
        ] {
            let error = run_err(&a, &env_a, request.clone());
            assert!(
                error.contains("disabled") || error.contains("conflict"),
                "{request}: {error}"
            );
            assert!(load_local_ops(&a).expect("ops").is_empty(), "{request}");
        }

        enable(&a, &env_a, false);
        for request in [
            json!({"op": "replica_org_resolve", "key": "view:missing", "action": "delete"}),
            json!({"op": "replica_org_resolve", "key": "view:missing", "action": "set", "value": {"name": "missing", "revisions": [r0], "head": 1}}),
            json!({"op": "replica_org_resolve", "key": "view:work", "action": "delete"}),
            json!({"op": "replica_org_resolve", "key": "view:work", "action": "set", "value": {"name": "work", "revisions": [r0], "head": 1}}),
        ] {
            let error = run_err(&a, &env_a, request.clone());
            assert!(error.contains("conflict"), "{request}: {error}");
        }
        assert!(load_local_ops(&a).expect("ops").is_empty());
        assert_eq!(view_head(&a, "work"), Some(r0));
    }

    #[test]
    fn private_comment_conflicts_are_hidden_while_disabled_or_not_opted_in_and_preserved_on_reopen()
    {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [31_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = test_conn();
        let b = test_conn();
        let items = [message_item("claude/example", "r0", 1, "zero")];
        let r0 = seed_revision(&a, &items);
        assert_eq!(seed_revision(&b, &items), r0);
        enable(&a, &env_a, true);
        enable(&b, &env_b, true);
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "comment", "label": "alpha-secret"}),
        );
        op(
            &b,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "comment", "label": "beta-secret"}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_push = run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let comment_key = format!("mark:{r0}:1:comment");
        assert!(
            b_push["conflicts"]
                .as_array()
                .expect("conflicts")
                .iter()
                .any(|conflict| conflict["key"] == comment_key),
            "{b_push}"
        );

        // Disabling organization sync hides the historical private comment
        // conflict from every read and resolution path without deleting it.
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_enable", "enabled": false, "include_comments": true, "confirm": true}),
        );
        let disabled_status = run(&b, &env_b, json!({"op": "replica_org_status"}));
        assert!(
            !disabled_status.to_string().contains("secret"),
            "{disabled_status}"
        );
        assert!(disabled_status["conflicts"]
            .as_array()
            .expect("conflicts")
            .iter()
            .all(|conflict| conflict["key"] != comment_key));
        let disabled_preview = run(&b, &env_b, json!({"op": "replica_org_preview"}));
        assert!(
            !disabled_preview.to_string().contains("secret"),
            "{disabled_preview}"
        );
        let disabled_resolve = run_err(
            &b,
            &env_b,
            json!({"op": "replica_org_resolve", "key": comment_key, "action": "delete"}),
        );
        assert!(
            disabled_resolve.contains("disabled") || disabled_resolve.contains("comments"),
            "{disabled_resolve}"
        );

        // Re-enabling with the comment opt-in restores the preserved conflict.
        enable(&b, &env_b, true);
        let reopened = run(&b, &env_b, json!({"op": "replica_org_status"}));
        let restored = reopened["conflicts"]
            .as_array()
            .expect("conflicts")
            .iter()
            .find(|conflict| conflict["key"] == comment_key)
            .expect("historical comment conflict preserved");
        assert!(restored.to_string().contains("secret"));

        // Turning comments off hides it again; a refresh while hidden must not
        // delete the stored conflict row.
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_enable", "enabled": true, "include_comments": false, "confirm": true}),
        );
        let hidden = run(&b, &env_b, json!({"op": "replica_org_status"}));
        assert!(!hidden.to_string().contains("secret"), "{hidden}");
        assert!(hidden["conflicts"]
            .as_array()
            .expect("conflicts")
            .iter()
            .all(|conflict| conflict["key"] != comment_key));
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );

        enable(&b, &env_b, true);
        let after_refresh = run(&b, &env_b, json!({"op": "replica_org_status"}));
        assert!(
            after_refresh["conflicts"]
                .as_array()
                .expect("conflicts")
                .iter()
                .any(|conflict| conflict["key"] == comment_key),
            "{after_refresh}"
        );
        assert!(marks(&b, &r0).iter().any(|mark| mark["kind"] == "comment"));
    }

    #[test]
    fn organization_responses_redact_collection_rule_paths_without_clearing_real_rules() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [37_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = archive_conn();
        let b = archive_conn();
        for conn in [&a, &b] {
            seed_archive_session(conn, "terminal", "alpha");
        }
        let secret_a = "/Users/alice/private-collection-a";
        let secret_b = "/home/bob/private-collection-b";
        let created = op(
            &a,
            json!({
                "op": "collection_create",
                "name": "Research",
                "description": "base",
                "rules": [{"effect": "include", "field": "provider", "op": "eq", "value": "terminal"}]
            }),
        );
        let collection_id = created["collection"]["id"]
            .as_str()
            .expect("collection id")
            .to_string();
        enable(&a, &env_a, false);
        enable(&b, &env_b, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );

        op(
            &a,
            json!({
                "op": "collection_update",
                "collection": collection_id,
                "description": format!("repo at {secret_a}"),
                "rules": [
                    {"effect": "include", "field": "provider", "op": "eq", "value": "terminal"},
                    {"effect": "include", "field": "workspace", "op": "in", "value": [secret_a, "/Users/alice/other"]}
                ]
            }),
        );
        op(
            &b,
            json!({
                "op": "collection_update",
                "collection": collection_id,
                "description": format!("repo at {secret_b}"),
                "rules": [
                    {"effect": "include", "field": "provider", "op": "eq", "value": "terminal"},
                    {"effect": "include", "field": "workspace", "op": "in", "value": [secret_b, "/home/bob/other"]}
                ]
            }),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let pushed = run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let conflict = pushed["conflicts"]
            .as_array()
            .expect("conflicts")
            .iter()
            .find(|conflict| conflict["key"] == format!("collection:{collection_id}"))
            .expect("collection conflict")
            .clone();
        let serialized = pushed.to_string();
        assert!(!serialized.contains(secret_a), "{serialized}");
        assert!(!serialized.contains(secret_b), "{serialized}");
        assert!(!serialized.contains("/Users/alice/other"), "{serialized}");
        assert!(!serialized.contains("/home/bob/other"), "{serialized}");
        let candidate = conflict["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .find(|candidate| candidate["op"].is_string())
            .expect("candidate with op")
            .clone();
        let candidate_op = candidate["op"].as_str().expect("candidate op").to_string();
        // The projected response keeps the rule structure but never the path.
        assert_eq!(
            conflict["candidates"][0]["value"]["rules"][1]["value"][0],
            json!("[REDACTED]")
        );
        let conflict_key = format!("collection:{collection_id}");
        let web_sentinel = validate_web_org_resolve(
            &b,
            &json!({"op": "replica_org_resolve", "key": conflict_key, "choose": "delete"}),
        )
        .expect_err("web bridge must reject the delete sentinel");
        assert!(
            web_sentinel.to_string().contains("candidate"),
            "{web_sentinel}"
        );
        let web_arbitrary = validate_web_org_resolve(
            &b,
            &json!({"op": "replica_org_resolve", "key": conflict_key, "action": "set", "value": {}}),
        )
        .expect_err("web bridge must reject arbitrary action writes");
        assert!(
            web_arbitrary.to_string().contains("choose"),
            "{web_arbitrary}"
        );
        validate_web_org_resolve(
            &b,
            &json!({"op": "replica_org_resolve", "key": conflict_key, "choose": candidate_op}),
        )
        .expect("web bridge accepts a real candidate");

        for (label, response) in [
            (
                "status",
                run(&b, &env_b, json!({"op": "replica_org_status"})),
            ),
            (
                "preview",
                run(&b, &env_b, json!({"op": "replica_org_preview"})),
            ),
            (
                "pull",
                run(
                    &b,
                    &env_b,
                    json!({"op": "replica_org_pull", "confirm": true}),
                ),
            ),
        ] {
            let text = response.to_string();
            assert!(
                !text.contains(secret_a) && !text.contains(secret_b),
                "{label}: {text}"
            );
        }

        let auto = crate::studio::replica::org_auto_pull(&b, &env_b)
            .expect("auto pull")
            .expect("organization sync enabled");
        assert!(
            !auto.to_string().contains(secret_a) && !auto.to_string().contains(secret_b),
            "{auto}"
        );
        let resolved = run(
            &b,
            &env_b,
            json!({"op": "replica_org_resolve", "key": format!("collection:{collection_id}"), "choose": candidate_op}),
        );
        assert!(
            !resolved.to_string().contains(secret_a) && !resolved.to_string().contains(secret_b),
            "{resolved}"
        );
        let collections = op(&b, json!({"op": "collection_list"}));
        let collection = collections["collections"]
            .as_array()
            .expect("collections")
            .iter()
            .find(|collection| collection["id"] == collection_id.as_str())
            .expect("collection");
        let stored_rule_path = collection["rules"][1]["value"][0]
            .as_str()
            .expect("stored workspace rule path");
        assert!(
            stored_rule_path == secret_a || stored_rule_path == secret_b,
            "{collection}"
        );
        assert_eq!(
            collection["description"],
            json!(format!("repo at {stored_rule_path}"))
        );
        assert!(collection["rules"][1]["value"][1].is_string());
        assert!(!collection.to_string().contains("[REDACTED]"));
    }

    #[test]
    fn collection_name_resolution_preserves_server_rules_and_redacts_paths() {
        let dir = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(dir.path().to_path_buf());
        let key = [41_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = archive_conn();
        let b = archive_conn();
        let secret_a = "/Users/alice/collision-a";
        let secret_b = "/home/bob/collision-b";
        let created_a = op(
            &a,
            json!({
                "op": "collection_create",
                "name": "Shared",
                "description": "server-a",
                "rules": [{"effect": "include", "field": "workspace", "op": "eq", "value": secret_a}]
            }),
        );
        let id_a = created_a["collection"]["id"]
            .as_str()
            .expect("id a")
            .to_string();
        op(
            &b,
            json!({
                "op": "collection_create",
                "name": "Shared",
                "description": "server-b",
                "rules": [{"effect": "include", "field": "workspace", "op": "eq", "value": secret_b}]
            }),
        );
        enable(&a, &env_a, false);
        enable(&b, &env_b, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let pulled = run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        let conflict = pulled["conflicts"]
            .as_array()
            .expect("conflicts")
            .iter()
            .find(|conflict| conflict["key"] == "collection_name:shared")
            .expect("name collision conflict")
            .clone();
        assert_eq!(conflict["kind"], json!("name_collision"));
        let text = pulled.to_string();
        assert!(
            !text.contains(secret_a) && !text.contains(secret_b),
            "{text}"
        );
        let status = run(&b, &env_b, json!({"op": "replica_org_status"}));
        let status_text = status.to_string();
        assert!(
            !status_text.contains(secret_a) && !status_text.contains(secret_b),
            "{status_text}"
        );

        let web_rename = validate_web_org_resolve(
            &b,
            &json!({
                "op": "replica_org_resolve",
                "key": format!("collection:{id_a}"),
                "action": "set",
                "value": {"id": id_a, "name": "Renamed A"}
            }),
        );
        assert!(web_rename.is_ok(), "{web_rename:?}");
        let web_extra = validate_web_org_resolve(
            &b,
            &json!({
                "op": "replica_org_resolve",
                "key": format!("collection:{id_a}"),
                "action": "set",
                "value": {"id": id_a, "name": "Renamed A", "extra": true}
            }),
        );
        assert!(web_extra.is_err());
        let resolved = run(
            &b,
            &env_b,
            json!({
                "op": "replica_org_resolve",
                "key": format!("collection:{id_a}"),
                "action": "set",
                "value": {
                    "id": id_a,
                    "name": "Renamed A",
                    "description": "client-tampered",
                    "rules": []
                }
            }),
        );
        assert!(!resolved.to_string().contains(secret_a), "{resolved}");
        assert_eq!(resolved["resolved"], json!(true));
        let collections = op(&b, json!({"op": "collection_list"}));
        let renamed = collections["collections"]
            .as_array()
            .expect("collections")
            .iter()
            .find(|collection| collection["id"] == id_a.as_str())
            .expect("renamed collection");
        assert_eq!(renamed["name"], json!("Renamed A"));
        assert_eq!(
            renamed["description"],
            json!("server-a"),
            "rename resolution must retain server description"
        );
        assert_eq!(
            renamed["rules"][0]["value"],
            json!(secret_a),
            "rename resolution must retain server rules"
        );
    }

    #[test]
    fn safe_projection_redacts_nested_local_paths_and_future_policy_explanations() {
        let mut value = json!({
            "remote": "file:///tmp/keep-remote",
            "conflicts": [{
                "effective": {"action": "set", "value": {
                    "rules": [{"effect": "include", "field": "workspace", "op": "in",
                               "value": ["/Users/alice/nested", {"deep": "C:\\Users\\alice\\deep"}]}]
                }}
            }],
            "would_apply": [{"key": "collection:x", "action": "set", "value": "repo at /home/alice/x"}],
            "policy": {"explanation": [{"path": "/etc/private"}, "see /opt/secret/file"]}
        });
        project_org_response(&mut value);
        let text = value.to_string();
        for secret in [
            "/Users/alice/nested",
            "C:\\Users\\alice\\deep",
            "/home/alice/x",
            "/etc/private",
            "/opt/secret/file",
        ] {
            assert!(!text.contains(secret), "{secret}: {text}");
        }
        assert_eq!(value["remote"], json!("file:///tmp/keep-remote"));
        assert!(text.contains("[REDACTED]"));
        assert_eq!(
            value["conflicts"][0]["effective"]["value"]["rules"]
                .as_array()
                .expect("rules")
                .len(),
            1
        );
    }

    #[test]
    fn tag_rule_local_only_during_pull_blocks_alpha_ops_conflicts_and_resolution() {
        let remote = tempfile::tempdir().expect("remote");
        let backend = cloud::LocalDirBackend::new(remote.path().to_path_buf());
        let key = [53_u8; 32];
        let env_a = env(&backend, key, "device-a");
        let env_b = env(&backend, key, "device-b");
        let a = archive_conn();
        let (_b_home, b, b2) = file_conns();
        for conn in [&a, &b] {
            seed_archive_session(conn, "terminal", "alpha");
            seed_archive_session(conn, "terminal", "beta");
        }
        let alpha_id = global_session_id_for("terminal", "alpha");
        let r0 = seed_revision(&a, &[message_item(&alpha_id, "cross-r0", 1, "zero")]);
        let r1 = seed_revision(&a, &[message_item(&alpha_id, "cross-r1", 1, "one")]);
        op(
            &a,
            json!({"op": "library_archive", "sessions": ["terminal/alpha"]}),
        );
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "base"}),
        );
        enable(&a, &env_a, false);
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let b_enabled = enable(&b, &env_b, false);
        let b_instance = b_enabled["instance_id"]
            .as_str()
            .expect("instance")
            .to_string();
        run(
            &b,
            &env_b,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        op(&a, json!({"op": "show", "revision": r1, "name": "work"}));
        op(
            &a,
            json!({"op": "mark", "revision": r0, "index": 1, "kind": "pin", "label": "remote"}),
        );
        run(
            &a,
            &env_a,
            json!({"op": "replica_org_push", "confirm": true}),
        );

        let hook_key = super::super::replica_object_key(&key, &r1);
        let hook_backend = HookBackend::new(&backend, hook_key, HookPoint::Get, || {
            op(
                &b2,
                json!({"op": "library_restore", "sessions": ["terminal/alpha"]}),
            );
            op(&b2, json!({"op": "show", "revision": r0, "name": "work"}));
            crate::archive::store::add_session_tag(&b2, "terminal", "alpha", "secret")
                .expect("tag alpha");
            let preview = op(
                &b2,
                json!({
                    "op": "drive_policy_rule_set",
                    "scope": "tag",
                    "subject": "secret",
                    "expected": 0,
                    "policy": {"sync": "local-only"},
                }),
            );
            let digest = preview["digest"].as_str().expect("rule digest").to_string();
            let applied = op(
                &b2,
                json!({
                    "op": "drive_policy_rule_set",
                    "scope": "tag",
                    "subject": "secret",
                    "expected": 0,
                    "policy": {"sync": "local-only"},
                    "apply": true,
                    "preview": digest,
                }),
            );
            assert_eq!(applied["applied"], true, "{applied}");
        });
        let env_b_hook = hook_env(&hook_backend, key, "device-b");
        run(
            &b,
            &env_b_hook,
            json!({"op": "replica_org_pull", "confirm": true}),
        );
        assert!(hook_backend.fired.get(), "concurrent rule edit must run");

        let active = op(&b, json!({"op": "library_list", "state": "active"}));
        assert!(
            active["items"]
                .as_array()
                .expect("items")
                .iter()
                .any(|item| item["session_id"] == "alpha"),
            "local restore must survive the pull under the new local-only rule"
        );
        assert_eq!(
            view_head(&b, "work"),
            Some(r0.clone()),
            "local view edit must survive the pull under the new local-only rule"
        );
        assert!(own_ops(&b, &b_instance)
            .iter()
            .all(|op| !op.key.contains(&alpha_id) && op.key != "view:work"));
        assert!(load_baseline(&b)
            .expect("baseline")
            .keys()
            .all(|key| !key.contains(&alpha_id) && key != "view:work"));
        assert!(load_conflicts(&b, true)
            .expect("conflicts")
            .iter()
            .all(|conflict| {
                !conflict["key"]
                    .as_str()
                    .is_some_and(|key| key.contains(&alpha_id) || key == "view:work")
            }));
        let error = run_err(
            &b,
            &env_b,
            json!({
                "op": "replica_org_resolve",
                "key": format!("library_state:{alpha_id}"),
                "action": "delete",
            }),
        );
        assert!(error.contains("local-only"), "{error}");
        let view_error = run_err(
            &b,
            &env_b,
            json!({
                "op": "replica_org_resolve",
                "key": "view:work",
                "action": "set",
                "value": {"name": "work", "revisions": [r1], "head": 1},
            }),
        );
        assert!(
            !view_error.is_empty()
                && (view_error.contains("local-only") || view_error.contains("conflict")),
            "{view_error}"
        );

        run(
            &b,
            &env_b,
            json!({"op": "replica_org_push", "confirm": true}),
        );
        let remote_ops = load_remote(&env_b).expect("remote").ops;
        assert!(remote_ops
            .iter()
            .filter(|op| op.instance == b_instance)
            .all(|op| !op.key.contains(&alpha_id) && op.key != "view:work"));
    }
}
