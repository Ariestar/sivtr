//! Unified cloud-backed session history: catalog, encrypted objects, and capabilities.
//!
//! The archive database is never uploaded. Each session is exported as
//! canonical JSONL, split into chunks, compressed, encrypted, and stored by
//! plaintext content hash. The encrypted manifest is written last so a crash
//! during sync leaves the previous generation readable.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Key, Nonce,
};
use anyhow::{ensure, Context, Result};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::archive::store::{self, BlobMode, SessionUpsert};
use crate::record::{WorkAt, WorkRecord, WorkRef};
use crate::workspace;

pub const SCHEMA_VERSION: u32 = 1;
pub const MASTER_KEY_BYTES: usize = 32;
pub const DEFAULT_CHUNK_BYTES: usize = 1024 * 1024;
const CHUNK_MIN_BYTES: usize = DEFAULT_CHUNK_BYTES / 4;
const CHUNK_MAX_BYTES: usize = DEFAULT_CHUNK_BYTES * 4;
const CHUNK_MASK: u64 = (1 << 20) - 1;

fn gear(byte: u8) -> u64 {
    let mut value = byte as u64;
    value = value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    value ^ (value >> 29)
}

/// Content-defined cuts: a boundary is taken when the low 20 bits of the
/// rolling gear hash are zero, bounded by min/max sizes. Insertions therefore
/// move only the affected region instead of shifting every later fixed cut.
fn split_chunks(jsonl: &[u8]) -> Vec<&[u8]> {
    if jsonl.is_empty() {
        return Vec::new();
    }
    let mut pieces = Vec::new();
    let mut start = 0usize;
    let mut hash = 0u64;
    for (index, byte) in jsonl.iter().enumerate() {
        hash = (hash << 1).wrapping_add(gear(*byte));
        let size = index + 1 - start;
        if size >= CHUNK_MAX_BYTES || (size >= CHUNK_MIN_BYTES && (hash & CHUNK_MASK) == 0) {
            pieces.push(&jsonl[start..=index]);
            start = index + 1;
            hash = 0;
        }
    }
    if start < jsonl.len() {
        pieces.push(&jsonl[start..]);
    }
    pieces
}

const CATALOG_KEY: &str = "catalog.json.enc";
const LOCK_KEY: &str = "sync.lock";
const LOCK_TTL: Duration = Duration::from_secs(30 * 60);
const ENVELOPE_MAGIC: &[u8; 8] = b"SIVBKP01";
const ENVELOPE_HEADER_BYTES: usize = 8 + 1 + 12;
const TAG_BYTES: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkRef {
    pub hash: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntry {
    pub provider: String,
    pub session_id: String,
    pub source_path: String,
    pub cwd: Option<String>,
    pub workspace_key: String,
    pub title: Option<String>,
    pub project: String,
    pub starred: bool,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub content_hash: String,
    pub usage_events: Vec<crate::usage::UsageEvent>,
    pub record_count: usize,
    pub preview: String,
    pub chunks: Vec<ChunkRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub schema_version: u32,
    pub device_id: String,
    pub generation: u64,
    pub created_at: String,
    pub sessions: Vec<SessionEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPushReport {
    pub generation: u64,
    pub sessions_total: usize,
    pub sessions_written: usize,
    pub sessions_removed: usize,
    pub chunks_uploaded: usize,
    pub chunks_reused: usize,
    pub bytes_uploaded: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GcReport {
    pub generation: u64,
    pub scanned: usize,
    pub referenced: usize,
    pub orphaned: usize,
    pub deleted: usize,
    pub retained: usize,
    pub bytes_deleted: u64,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPullReport {
    pub generation: u64,
    pub sessions_added: usize,
    pub sessions_unchanged: usize,
    pub records_added: usize,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub generation: u64,
    pub sessions: usize,
    pub chunks_checked: usize,
    pub bytes_verified: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncStatus {
    pub generation: u64,
    pub created_at: String,
    pub device_id: String,
    pub local_sessions: usize,
    pub remote_sessions: usize,
    pub missing: Vec<String>,
    pub changed: Vec<String>,
    /// Plaintext bytes before dedupe across sessions.
    pub logical_bytes: u64,
    /// Unique chunk bytes the catalog references.
    pub stored_bytes: u64,
    pub unique_chunks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudSettings {
    pub remote: String,
    pub key_file: PathBuf,
    #[serde(default)]
    pub credential_profile: Option<String>,
    #[serde(default)]
    pub s3_region: Option<String>,
    #[serde(default)]
    pub s3_endpoint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityScope {
    All,
    Session(String),
    Provider(String),
    /// Explicit record-level selection, keyed as `provider/session_id`.
    Selection(Vec<String>),
}

impl CapabilityScope {
    pub fn label(&self) -> String {
        match self {
            Self::All => "all".to_string(),
            Self::Session(id) => format!("session:{id}"),
            Self::Provider(provider) => format!("provider:{provider}"),
            Self::Selection(ids) => format!("selection:{}", ids.join(",")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capability {
    pub schema_version: u32,
    pub id: String,
    pub scope: CapabilityScope,
    pub wrapped_payload: Vec<u8>,
    pub ephemeral_public: [u8; 32],
    pub created_at: String,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopedSession {
    pub entry: SessionEntry,
    pub session_key: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityPayload {
    pub sessions: Vec<ScopedSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CapabilityPin {
    schema_version: u32,
    capability_id: String,
    object_keys: Vec<String>,
}

/// Blocking object backend. Implementations must keep secrets out of errors.
#[derive(Debug, Clone)]
pub struct CloudObject {
    pub key: String,
    pub modified: Option<SystemTime>,
    pub size: u64,
}

pub trait CloudBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()>;
    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool>;
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>>;
    fn delete(&self, key: &str) -> Result<()>;
    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>>;
}

#[derive(Debug, Serialize, Deserialize)]
struct LockRecord {
    owner: String,
    expires_at: u64,
}

struct CloudLock<'a> {
    backend: &'a dyn CloudBackend,
    owner: String,
}

impl Drop for CloudLock<'_> {
    fn drop(&mut self) {
        let _ = release_cloud_lock(self.backend, &self.owner);
    }
}

fn random_lock_owner() -> Result<String> {
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).context("OS random source unavailable")?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn acquire_cloud_lock(backend: &dyn CloudBackend) -> Result<CloudLock<'_>> {
    let owner = random_lock_owner()?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let expires_at = now.saturating_add(LOCK_TTL.as_secs());
    let payload = serde_json::to_vec(&LockRecord {
        owner: owner.clone(),
        expires_at,
    })
    .context("Failed to serialize cloud lock")?;
    for _ in 0..2 {
        if backend.put_if_absent(LOCK_KEY, &payload)? {
            return Ok(CloudLock { backend, owner });
        }
        let Some(existing) = backend.get(LOCK_KEY)? else {
            continue;
        };
        let expired = serde_json::from_slice::<LockRecord>(&existing)
            .map(|record| record.expires_at <= now)
            .unwrap_or(true);
        if !expired {
            anyhow::bail!("cloud sync is locked by another device");
        }
        backend.delete(LOCK_KEY)?;
    }
    anyhow::bail!("cloud sync is locked by another device")
}

fn release_cloud_lock(backend: &dyn CloudBackend, owner: &str) -> Result<()> {
    let Some(existing) = backend.get(LOCK_KEY)? else {
        return Ok(());
    };
    let Some(record) = serde_json::from_slice::<LockRecord>(&existing).ok() else {
        return Ok(());
    };
    if record.owner == owner {
        backend.delete(LOCK_KEY)?;
    }
    Ok(())
}

pub fn settings_path() -> PathBuf {
    workspace::home_dir().join("cloud.toml")
}

pub fn load_settings() -> Result<Option<CloudSettings>> {
    let path = settings_path();
    if !path.exists() {
        return Ok(None);
    }
    let contents = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read cloud settings {}", path.display()))?;
    let settings: CloudSettings = toml::from_str(&contents)
        .with_context(|| format!("Failed to parse cloud settings {}", path.display()))?;
    Ok(Some(settings))
}

pub fn save_settings(settings: &CloudSettings) -> Result<()> {
    let path = settings_path();
    let contents =
        toml::to_string_pretty(settings).context("Failed to serialize cloud settings")?;
    fs::write(&path, contents)
        .with_context(|| format!("Failed to write cloud settings {}", path.display()))
}

fn write_new_secret(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create key directory {}", parent.display()))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("Failed to create {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("Failed to write {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("Failed to sync {}", path.display()))?;
    Ok(())
}

pub fn create_library_key(path: &Path) -> Result<[u8; 32]> {
    if path.exists() {
        return load_library_key(path);
    }
    let mut key = [0_u8; MASTER_KEY_BYTES];
    getrandom::fill(&mut key).context("OS random source unavailable")?;
    write_new_secret(path, &key)
        .with_context(|| format!("Failed to create library key {}", path.display()))?;
    Ok(key)
}

pub fn load_library_key(path: &Path) -> Result<[u8; 32]> {
    let bytes =
        fs::read(path).with_context(|| format!("Failed to read library key {}", path.display()))?;
    let key: [u8; 32] = bytes.try_into().map_err(|_| {
        anyhow::anyhow!(
            "library key at {} must contain exactly 32 bytes",
            path.display()
        )
    })?;
    Ok(key)
}

pub fn create_recipient_key(path: &Path) -> Result<[u8; 32]> {
    if path.exists() {
        return load_recipient_key(path);
    }
    let mut secret = [0_u8; 32];
    getrandom::fill(&mut secret).context("OS random source unavailable")?;
    write_new_secret(path, &secret)
        .with_context(|| format!("Failed to create recipient key {}", path.display()))?;
    Ok(secret)
}

pub fn load_recipient_key(path: &Path) -> Result<[u8; 32]> {
    let bytes = fs::read(path)
        .with_context(|| format!("Failed to read recipient key {}", path.display()))?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("recipient key must contain exactly 32 bytes"))
}

pub fn recipient_public_key(secret: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*secret)).to_bytes()
}

pub fn register_public_key(
    backend: &dyn CloudBackend,
    device_id: &str,
    public: &[u8; 32],
) -> Result<()> {
    let key = format!("peers/{device_id}.pub");
    if backend.put_if_absent(&key, public)? {
        return Ok(());
    }
    let existing = backend
        .get(&key)?
        .with_context(|| format!("device `{device_id}` has an unreadable public key"))?;
    ensure!(
        existing.as_slice() == public,
        "device `{device_id}` already has a different public key; key rotation requires explicit removal"
    );
    Ok(())
}

pub fn load_public_key(backend: &dyn CloudBackend, device_id: &str) -> Result<[u8; 32]> {
    let bytes = backend
        .get(&format!("peers/{device_id}.pub"))?
        .with_context(|| format!("device `{device_id}` has no registered public key"))?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("registered public key has invalid length"))
}

pub fn create_capability(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    scope: CapabilityScope,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Capability> {
    let _lock = acquire_cloud_lock(backend)?;
    ensure!(
        read_capability(backend, id)?.is_none(),
        "capability `{id}` already exists; revoke it before republishing"
    );
    let catalog = read_catalog(backend, library_key)?;
    let matches = sessions_in_scope(&catalog, &scope);
    if let CapabilityScope::Session(session_id) = &scope {
        ensure!(
            matches.len() == 1,
            "session `{session_id}` matched {} sessions; expected exactly one",
            matches.len()
        );
    }
    let sessions = matches
        .into_iter()
        .map(|entry| ScopedSession {
            session_key: session_key(library_key, &entry.provider, &entry.session_id),
            entry,
        })
        .collect();
    let payload = CapabilityPayload { sessions };
    let capability = wrap_capability_payload(&payload, recipient_public, scope, id, expires_at)?;
    write_capability_pin(backend, library_key, id, &payload)?;
    let bytes = serde_json::to_vec(&capability).context("Failed to serialize capability")?;
    if let Err(error) = backend.put(&format!("caps/{id}.enc"), &bytes) {
        let _ = backend.delete(&capability_pin_key(id));
        return Err(error);
    }
    Ok(capability)
}

fn wrap_capability_payload(
    payload: &CapabilityPayload,
    recipient_public: &[u8; 32],
    scope: CapabilityScope,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Capability> {
    let mut ephemeral_bytes = [0_u8; 32];
    getrandom::fill(&mut ephemeral_bytes).context("OS random source unavailable")?;
    let ephemeral = StaticSecret::from(ephemeral_bytes);
    let shared = ephemeral.diffie_hellman(&PublicKey::from(*recipient_public));
    ensure!(
        shared.was_contributory(),
        "recipient public key is non-contributory"
    );
    let wrapping_key = capability_key(shared.as_bytes(), id);
    let plaintext =
        serde_json::to_vec(payload).context("Failed to serialize capability payload")?;
    let wrapped_payload = encrypt(&plaintext, &wrapping_key, &capability_aad(id))?;
    Ok(Capability {
        schema_version: SCHEMA_VERSION,
        id: id.to_string(),
        scope,
        wrapped_payload,
        ephemeral_public: PublicKey::from(&ephemeral).to_bytes(),
        created_at: now_rfc3339(),
        expires_at: expires_at
            .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostedChunk {
    /// Provider owning the session.
    pub provider: String,
    pub session_id: String,
    pub hash: String,
    pub envelope: Vec<u8>,
}

/// Encrypted payload uploaded to the hosted share service. The service holds
/// the capability recipient key; nothing here is plaintext session data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostedShareBundle {
    pub schema_version: u32,
    pub capability: Capability,
    pub chunks: Vec<HostedChunk>,
}

/// One selected session with only the records/parts that should be shared.
#[derive(Debug, Clone)]
pub struct ShareSessionSelection {
    pub row: store::SessionRow,
    pub records: Vec<WorkRecord>,
}

/// Canonical record-level share selection. `scope` is capability metadata
/// only; every entry point loads records through this same representation.
#[derive(Debug, Clone)]
pub struct ShareSelection {
    pub scope: CapabilityScope,
    pub sessions: Vec<ShareSessionSelection>,
}

impl ShareSelection {
    /// Normalize `all` / `session:<id>` / `provider:<name>` into the same
    /// record-level selection the TUI produces.
    pub fn from_scope(conn: &Connection, scope: &CapabilityScope) -> Result<Self> {
        let mut rows = rows_for_scope(conn, scope)?;
        rows.sort_by(|left, right| {
            left.provider
                .cmp(&right.provider)
                .then_with(|| left.session_id.cmp(&right.session_id))
        });
        if let CapabilityScope::Session(session_id) = scope {
            ensure!(
                rows.len() == 1,
                "session `{session_id}` matched {} archived sessions; expected exactly one",
                rows.len()
            );
        }
        ensure!(!rows.is_empty(), "share scope matched no archived sessions");
        let mut sessions = Vec::with_capacity(rows.len());
        for row in rows {
            let records = load_row_records(conn, &row)?;
            sessions.push(ShareSessionSelection { row, records });
        }
        Ok(Self {
            scope: scope.clone(),
            sessions,
        })
    }

    /// Normalize a TUI WorkSet anchor list (whole records or part subsets)
    /// into the same record-level selection.
    pub fn from_anchors(conn: &Connection, anchors: &[WorkRef]) -> Result<Self> {
        ensure!(!anchors.is_empty(), "share selection is empty");
        ensure!(
            anchors.iter().all(|anchor| anchor.scope.is_local()),
            "remote selections cannot be shared through the hosted web service"
        );

        let mut groups: BTreeMap<(String, String), BTreeMap<usize, RecordSelection>> =
            BTreeMap::new();
        for anchor in anchors {
            let selection = groups
                .entry((
                    anchor.path.namespace().to_string(),
                    anchor.session().to_string(),
                ))
                .or_default()
                .entry(anchor.index())
                .or_default();
            match anchor.at {
                WorkAt::Whole => selection.whole = true,
                WorkAt::Part(seq) => {
                    selection.parts.insert(seq);
                }
            }
        }

        let mut sessions = Vec::with_capacity(groups.len());
        let mut scope_ids = Vec::with_capacity(groups.len());
        for ((provider, session_id), selected) in groups {
            let row = one_selected_row(conn, &provider, &session_id)?;
            let records = load_row_records(conn, &row)?;
            let mut selected_records = Vec::with_capacity(selected.len());
            for (index, selection) in selected {
                let mut record = records
                    .iter()
                    .find(|record| record.work_ref.index() == index)
                    .with_context(|| {
                        format!("selected record {provider}/{session_id}/{index} is not archived")
                    })?
                    .clone();
                if !selection.whole {
                    record
                        .parts
                        .retain(|part| selection.parts.contains(&part.seq));
                    ensure!(
                        record.parts.len() == selection.parts.len(),
                        "selected record {index} references {} parts but {} were found",
                        selection.parts.len(),
                        record.parts.len()
                    );
                }
                selected_records.push(record);
            }
            scope_ids.push(format!("{}/{}", row.provider, row.session_id));
            sessions.push(ShareSessionSelection {
                row,
                records: selected_records,
            });
        }

        Ok(Self {
            scope: CapabilityScope::Selection(scope_ids),
            sessions,
        })
    }
}

#[derive(Debug, Default)]
struct RecordSelection {
    whole: bool,
    parts: BTreeSet<usize>,
}

/// Match a user-facing session id against an archive row. Grok and Claude
/// archive the source path as the row key while listings show the record's
/// short session id, so accept the id as a path segment or segment prefix.
fn session_row_matches(row: &store::SessionRow, session_id: &str) -> bool {
    if row.session_id == session_id {
        return true;
    }
    row.source_path.split(['\\', '/']).any(|segment| {
        segment == session_id
            || segment
                .strip_prefix(session_id)
                .is_some_and(|rest| rest.starts_with('-') || rest.starts_with('.'))
    })
}

fn rows_for_scope(conn: &Connection, scope: &CapabilityScope) -> Result<Vec<store::SessionRow>> {
    Ok(store::list_session_rows(conn, None, None, None)?
        .into_iter()
        .filter(|row| match scope {
            CapabilityScope::All => true,
            CapabilityScope::Session(session_id) => session_row_matches(row, session_id),
            CapabilityScope::Provider(provider) => row.provider == *provider,
            CapabilityScope::Selection(ids) => ids.iter().any(|id| {
                id.split_once('/').is_some_and(|(provider, session)| {
                    row.provider == provider && session_row_matches(row, session)
                })
            }),
        })
        .collect())
}

fn one_selected_row(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<store::SessionRow> {
    let rows: Vec<store::SessionRow> = store::list_session_rows(conn, Some(provider), None, None)?
        .into_iter()
        .filter(|row| session_row_matches(row, session_id))
        .collect();
    ensure!(
        rows.len() == 1,
        "selected session `{provider}/{session_id}` matched {} archived sessions; expected exactly one",
        rows.len()
    );
    Ok(rows.into_iter().next().expect("one row"))
}

fn load_row_records(conn: &Connection, row: &store::SessionRow) -> Result<Vec<WorkRecord>> {
    store::load_records_by_key(conn, &row.provider, &row.session_id, BlobMode::Full)?.with_context(
        || {
            format!(
                "archived session {}/{} disappeared",
                row.provider, row.session_id
            )
        },
    )
}

/// The single hosted bundle builder. It only consumes a normalized
/// `ShareSelection`; scope loading and anchor filtering happen at the boundary.
pub fn prepare_hosted_share(
    selection: &ShareSelection,
    recipient_public: &[u8; 32],
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<HostedShareBundle> {
    ensure!(!selection.sessions.is_empty(), "share selection is empty");
    let mut library_key = [0_u8; 32];
    getrandom::fill(&mut library_key).context("OS random source unavailable")?;
    let mut chunks = Vec::new();
    let mut sessions = Vec::with_capacity(selection.sessions.len());
    for selected in &selection.sessions {
        let row = &selected.row;
        let canonical = canonical_jsonl(&selected.records)?;
        let key = session_key(&library_key, &row.provider, &row.session_id);
        let mut refs = Vec::new();
        for piece in split_chunks(&canonical) {
            let prepared = prepare_chunk(&key, &row.session_id, piece)?;
            refs.push(ChunkRef {
                hash: prepared.hash.clone(),
                bytes: prepared.bytes,
            });
            chunks.push(HostedChunk {
                provider: row.provider.clone(),
                session_id: row.session_id.clone(),
                hash: prepared.hash,
                envelope: prepared.envelope,
            });
        }
        let entry = session_entry(
            row,
            session_hash(&canonical, b"[]"),
            Vec::new(),
            session_preview(&selected.records),
            selected.records.len(),
            refs,
        )?;
        sessions.push(ScopedSession {
            entry,
            session_key: key,
        });
    }
    let payload = CapabilityPayload { sessions };
    Ok(HostedShareBundle {
        schema_version: SCHEMA_VERSION,
        capability: wrap_capability_payload(
            &payload,
            recipient_public,
            selection.scope.clone(),
            id,
            expires_at,
        )?,
        chunks,
    })
}

pub fn read_capability(backend: &dyn CloudBackend, id: &str) -> Result<Option<Capability>> {
    let Some(bytes) = backend.get(&format!("caps/{id}.enc"))? else {
        return Ok(None);
    };
    let capability: Capability =
        serde_json::from_slice(&bytes).context("Failed to parse capability")?;
    Ok(Some(capability))
}

pub fn unwrap_capability(
    capability: &Capability,
    recipient_secret: &[u8; 32],
) -> Result<CapabilityPayload> {
    let secret = StaticSecret::from(*recipient_secret);
    let public = PublicKey::from(capability.ephemeral_public);
    let shared = secret.diffie_hellman(&public);
    ensure!(
        shared.was_contributory(),
        "capability public key is non-contributory"
    );
    let wrapping_key = capability_key(shared.as_bytes(), &capability.id);
    let bytes = decrypt(
        &capability.wrapped_payload,
        &wrapping_key,
        &capability_aad(&capability.id),
    )?;
    serde_json::from_slice(&bytes).context("Failed to parse capability payload")
}

pub fn revoke_capability(backend: &dyn CloudBackend, id: &str) -> Result<()> {
    let _lock = acquire_cloud_lock(backend)?;
    backend.delete(&format!("caps/{id}.enc"))?;
    backend.delete(&capability_pin_key(id))?;
    Ok(())
}

pub fn sessions_in_scope(catalog: &Catalog, scope: &CapabilityScope) -> Vec<SessionEntry> {
    catalog
        .sessions
        .iter()
        .filter(|entry| match scope {
            CapabilityScope::All => true,
            CapabilityScope::Session(session_id) => entry.session_id == *session_id,
            CapabilityScope::Provider(provider) => entry.provider == *provider,
            CapabilityScope::Selection(ids) => ids
                .iter()
                .any(|id| id == &format!("{}/{}", entry.provider, entry.session_id)),
        })
        .cloned()
        .collect()
}

pub fn cross_session_matches<'a>(catalog: &'a Catalog, query: &str) -> Vec<&'a SessionEntry> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    catalog
        .sessions
        .iter()
        .filter(|entry| {
            entry.preview.to_ascii_lowercase().contains(&needle)
                || entry
                    .title
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains(&needle)
                || entry.session_id.to_ascii_lowercase().contains(&needle)
        })
        .collect()
}

pub fn session_key(library_key: &[u8; 32], provider: &str, session_id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"sivtr-cloud-session-v1");
    hasher.update(library_key);
    hasher.update(b"\0");
    hasher.update(provider.as_bytes());
    hasher.update(b"\0");
    hasher.update(session_id.as_bytes());
    hasher.finalize().into()
}

fn capability_key(shared_secret: &[u8], id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(shared_secret);
    hasher.update(b"sivtr-capability-v1");
    hasher.update(id.as_bytes());
    hasher.finalize().into()
}

fn capability_aad(id: &str) -> String {
    format!("sivtr-capability-v{SCHEMA_VERSION}:{id}")
}

fn capability_pin_key(id: &str) -> String {
    format!("pins/{id}.enc")
}

fn capability_pin_aad(id: &str) -> String {
    format!("sivtr-cloud-pin-v{SCHEMA_VERSION}:{id}")
}

fn capability_pin_keys(payload: &CapabilityPayload) -> Result<Vec<String>> {
    let mut keys = Vec::new();
    for scoped in &payload.sessions {
        keys.extend(chunk_keys_for_entry(&scoped.entry, &scoped.session_key)?);
    }
    Ok(keys)
}

fn write_capability_pin(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    id: &str,
    payload: &CapabilityPayload,
) -> Result<()> {
    let pin = CapabilityPin {
        schema_version: SCHEMA_VERSION,
        capability_id: id.to_string(),
        object_keys: capability_pin_keys(payload)?,
    };
    let plaintext = serde_json::to_vec(&pin).context("Failed to serialize capability pin")?;
    let envelope = encrypt(&plaintext, library_key, &capability_pin_aad(id))?;
    backend.put(&capability_pin_key(id), &envelope)
}

fn read_capability_pin(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    id: &str,
) -> Result<Option<CapabilityPin>> {
    let Some(envelope) = backend.get(&capability_pin_key(id))? else {
        return Ok(None);
    };
    let plaintext = decrypt(&envelope, library_key, &capability_pin_aad(id))?;
    let pin: CapabilityPin =
        serde_json::from_slice(&plaintext).context("Failed to parse capability pin")?;
    ensure!(
        pin.schema_version == SCHEMA_VERSION && pin.capability_id == id,
        "capability pin does not match capability `{id}`"
    );
    Ok(Some(pin))
}

pub fn read_catalog(backend: &dyn CloudBackend, key: &[u8; 32]) -> Result<Catalog> {
    let Some(envelope) = backend.get(CATALOG_KEY)? else {
        return Ok(Catalog::default());
    };
    let plaintext = decrypt(&envelope, key, &manifest_aad())?;
    let json = decompress(&plaintext).context("Failed to decompress cloud catalog")?;
    let manifest: Catalog =
        serde_json::from_slice(&json).context("Failed to parse cloud catalog")?;
    ensure!(
        manifest.schema_version == SCHEMA_VERSION,
        "unsupported cloud catalog schema version {}",
        manifest.schema_version
    );
    Ok(manifest)
}

pub fn sync_push(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
) -> Result<SyncPushReport> {
    sync_push_excluding(conn, backend, key, device_id, &BTreeSet::new())
}

fn cache_cloud_hashes(conn: &Connection, updates: &[(store::SessionRow, String)]) {
    if let Err(error) = store::store_cloud_hashes(conn, updates) {
        crate::diagnostics::warn(format!("failed to cache cloud content hashes: {error:#}"));
    }
}

struct SessionContent {
    canonical: Vec<u8>,
    usage_events: Vec<crate::usage::UsageEvent>,
    content_hash: String,
    preview: String,
}

struct SessionParts {
    records: Vec<WorkRecord>,
    canonical: Vec<u8>,
    usage_events: Vec<crate::usage::UsageEvent>,
    usage_json: Vec<u8>,
}

fn load_session_parts(conn: &Connection, row: &store::SessionRow) -> Result<SessionParts> {
    let records = store::load_records_by_key(conn, &row.provider, &row.session_id, BlobMode::Full)?
        .with_context(|| {
            format!(
                "archived session {}/{} disappeared",
                row.provider, row.session_id
            )
        })?;
    let canonical = canonical_jsonl(&records)?;
    let (usage_events, usage_json) = load_session_usage(conn, &row.provider, &row.session_id)?;
    Ok(SessionParts {
        records,
        canonical,
        usage_events,
        usage_json,
    })
}

fn load_session_content(conn: &Connection, row: &store::SessionRow) -> Result<SessionContent> {
    let parts = load_session_parts(conn, row)?;
    let content_hash = session_hash(&parts.canonical, &parts.usage_json);
    let preview = session_preview(&parts.records);
    Ok(SessionContent {
        canonical: parts.canonical,
        usage_events: parts.usage_events,
        content_hash,
        preview,
    })
}

fn session_hash_for_row(conn: &Connection, row: &store::SessionRow) -> Result<String> {
    let parts = load_session_parts(conn, row)?;
    Ok(session_hash(&parts.canonical, &parts.usage_json))
}

fn session_entry(
    row: &store::SessionRow,
    content_hash: String,
    usage_events: Vec<crate::usage::UsageEvent>,
    preview: String,
    record_count: usize,
    chunks: Vec<ChunkRef>,
) -> Result<SessionEntry> {
    Ok(SessionEntry {
        provider: row.provider.clone(),
        session_id: row.session_id.clone(),
        source_path: row.source_path.clone(),
        cwd: row.cwd.clone(),
        workspace_key: row.workspace_key.clone(),
        title: row.title.clone(),
        project: row.project.clone(),
        starred: row.starred,
        started_at: row.started_at.clone(),
        ended_at: row.ended_at.clone(),
        content_hash,
        usage_events,
        record_count,
        preview,
        chunks,
    })
}

fn session_metadata_equal(old: &SessionEntry, row: &store::SessionRow) -> bool {
    old.source_path == row.source_path
        && old.cwd == row.cwd
        && old.workspace_key == row.workspace_key
        && old.title == row.title
        && old.project == row.project
        && old.starred == row.starred
        && old.started_at == row.started_at
        && old.ended_at == row.ended_at
        && usize::try_from(row.record_count).is_ok_and(|count| old.record_count == count)
}

fn mark_local_cloud_backed(conn: &Connection, sessions: &[SessionEntry]) -> Result<()> {
    let remote: HashMap<(String, String), &str> = sessions
        .iter()
        .map(|entry| {
            (
                (entry.provider.clone(), entry.session_id.clone()),
                entry.content_hash.as_str(),
            )
        })
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let mut keys = Vec::new();
    for row in store::list_session_rows(conn, None, None, None)? {
        let Some(remote_hash) = remote.get(&(row.provider.clone(), row.session_id.clone())) else {
            continue;
        };
        let local_hash = match store::cached_cloud_hash(&cache, &row) {
            Some(hash) => hash.to_owned(),
            None => session_hash_for_row(conn, &row)?,
        };
        if local_hash == *remote_hash {
            keys.push((row.provider, row.session_id, row.content_revision));
        }
    }
    store::mark_cloud_backed(conn, &keys)?;
    Ok(())
}

fn reconcile_paths(
    entries: &mut BTreeMap<(String, String), SessionEntry>,
    local_keys: &HashSet<(String, String)>,
    local_paths: &HashMap<(String, String), (String, String)>,
) -> Vec<(String, String)> {
    let stale = entries
        .iter()
        .filter_map(|(key, entry)| {
            let path_key = (entry.provider.clone(), entry.source_path.clone());
            let current = local_paths.get(&path_key)?;
            (current != key && !local_keys.contains(key)).then(|| key.clone())
        })
        .collect::<Vec<_>>();
    for key in &stale {
        entries.remove(key);
    }
    stale
}

pub fn sync_push_excluding(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    excluded: &BTreeSet<(String, String)>,
) -> Result<SyncPushReport> {
    let _lock = acquire_cloud_lock(backend)?;
    let previous = read_catalog(backend, key)?;
    let mut sessions_by_key: BTreeMap<(String, String), SessionEntry> = previous
        .sessions
        .iter()
        .cloned()
        .map(|entry| ((entry.provider.clone(), entry.session_id.clone()), entry))
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let rows = store::list_session_rows(conn, None, None, None)?;
    let local_keys: HashSet<(String, String)> = rows
        .iter()
        .map(|row| (row.provider.clone(), row.session_id.clone()))
        .collect();
    let local_paths: HashMap<(String, String), (String, String)> = rows
        .iter()
        .filter(|row| !row.source_path.is_empty())
        .filter(|row| !excluded.contains(&(row.provider.clone(), row.session_id.clone())))
        .map(|row| {
            (
                (row.provider.clone(), row.source_path.clone()),
                (row.provider.clone(), row.session_id.clone()),
            )
        })
        .collect();
    let mut removed_keys = HashSet::new();
    for key in reconcile_paths(&mut sessions_by_key, &local_keys, &local_paths) {
        removed_keys.insert(key);
    }

    let mut chunks_uploaded = 0usize;
    let mut chunks_reused = 0usize;
    let mut bytes_uploaded = 0u64;
    let mut sessions_written = 0usize;
    let mut cache_updates = Vec::new();

    for row in rows {
        let map_key = (row.provider.clone(), row.session_id.clone());
        if excluded.contains(&map_key) {
            continue;
        }
        let old = sessions_by_key.get(&map_key).cloned();
        let cached = store::cached_cloud_hash(&cache, &row).map(str::to_owned);
        let mut content = None;
        let content_hash = match cached {
            Some(hash) if old.as_ref().is_some_and(|old| old.content_hash == hash) => {
                let old = old.as_ref().context("cached cloud session disappeared")?;
                if session_metadata_equal(old, &row) {
                    continue;
                }
                hash
            }
            _ => {
                let loaded = load_session_content(conn, &row)?;
                let hash = loaded.content_hash.clone();
                cache_updates.push((row.clone(), hash.clone()));
                content = Some(loaded);
                hash
            }
        };

        let content_matches_old = old
            .as_ref()
            .is_some_and(|old| old.content_hash == content_hash);
        if content_matches_old
            && session_metadata_equal(
                old.as_ref().context("cached cloud session disappeared")?,
                &row,
            )
        {
            continue;
        }

        let (usage_events, preview, chunks) = if content_matches_old {
            let old = old.as_ref().context("cached cloud session disappeared")?;
            (
                old.usage_events.clone(),
                old.preview.clone(),
                old.chunks.clone(),
            )
        } else {
            let content = match content {
                Some(content) => content,
                None => load_session_content(conn, &row)?,
            };
            let chunks = upload_chunks(
                backend,
                &session_key(key, &row.provider, &row.session_id),
                &row.session_id,
                &content.canonical,
                &mut chunks_uploaded,
                &mut chunks_reused,
                &mut bytes_uploaded,
            )?;
            (content.usage_events, content.preview, chunks)
        };
        sessions_written += 1;
        sessions_by_key.insert(
            map_key,
            session_entry(
                &row,
                content_hash,
                usage_events,
                preview,
                usize::try_from(row.record_count)
                    .context("archived session record count is negative")?,
                chunks,
            )?,
        );
    }

    cache_cloud_hashes(conn, &cache_updates);

    if previous.generation > 0 && sessions_written == 0 && removed_keys.is_empty() {
        mark_local_cloud_backed(conn, &previous.sessions)?;
        return Ok(SyncPushReport {
            generation: previous.generation,
            sessions_total: previous.sessions.len(),
            sessions_written: 0,
            sessions_removed: 0,
            chunks_uploaded: 0,
            chunks_reused: 0,
            bytes_uploaded: 0,
        });
    }

    let current = read_catalog(backend, key)?;
    let (sessions, generation) = if current.generation == previous.generation {
        (
            sessions_by_key.into_values().collect(),
            current.generation.saturating_add(1),
        )
    } else {
        let mut merged: BTreeMap<(String, String), SessionEntry> = current
            .sessions
            .into_iter()
            .map(|entry| ((entry.provider.clone(), entry.session_id.clone()), entry))
            .collect();
        for key in reconcile_paths(&mut merged, &local_keys, &local_paths) {
            removed_keys.insert(key);
        }
        for (key, entry) in sessions_by_key {
            if !removed_keys.contains(&key) {
                merged.insert(key, entry);
            }
        }
        (
            merged.into_values().collect(),
            current.generation.saturating_add(1),
        )
    };
    let manifest = Catalog {
        schema_version: SCHEMA_VERSION,
        device_id: device_id.to_string(),
        generation,
        created_at: now_rfc3339(),
        sessions,
    };
    let plaintext =
        compress(&serde_json::to_vec(&manifest).context("Failed to serialize cloud catalog")?)?;
    let envelope = encrypt(&plaintext, key, &manifest_aad())?;
    backend.put(CATALOG_KEY, &envelope)?;
    mark_local_cloud_backed(conn, &manifest.sessions)?;

    Ok(SyncPushReport {
        generation,
        sessions_total: manifest.sessions.len(),
        sessions_written,
        sessions_removed: removed_keys.len(),
        chunks_uploaded,
        chunks_reused,
        bytes_uploaded,
    })
}

pub fn sync_pull(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<SyncPullReport> {
    sync_pull_scope(conn, backend, key, &CapabilityScope::All)
}

pub fn sync_pull_scope(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    scope: &CapabilityScope,
) -> Result<SyncPullReport> {
    let manifest = read_catalog(backend, key)?;
    ensure!(
        manifest.generation > 0,
        "no cloud catalog exists at this remote"
    );

    let offloaded = store::offloaded_keys(conn, None)?;
    let entries = sessions_in_scope(&manifest, scope)
        .into_iter()
        .filter(|entry| !offloaded.contains(&(entry.provider.clone(), entry.session_id.clone())))
        .collect();
    sync_pull_entries(conn, backend, key, manifest.generation, entries)
}

/// Restore exactly one offloaded session. The cloud catalog must contain the
/// provider/session pair; the tombstone is cleared by the caller after this
/// returns.
pub fn sync_pull_session(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    provider: &str,
    session_id: &str,
) -> Result<SyncPullReport> {
    let manifest = read_catalog(backend, key)?;
    ensure!(
        manifest.generation > 0,
        "no cloud catalog exists at this remote"
    );
    let entries: Vec<SessionEntry> = manifest
        .sessions
        .iter()
        .filter(|entry| entry.provider == provider && entry.session_id == session_id)
        .cloned()
        .collect();
    ensure!(
        !entries.is_empty(),
        "session {provider}/{session_id} was not found in the cloud catalog"
    );
    sync_pull_entries(conn, backend, key, manifest.generation, entries)
}

/// Read-only browser view of one capability. The caller supplies the
/// recipient secret held by the share service; the secret never leaves the
/// server process.
#[derive(Debug, Serialize)]
pub struct SharedSessionView {
    pub provider: String,
    pub session_id: String,
    pub title: String,
    pub project: String,
    pub cwd: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub record_count: usize,
    pub records: Vec<WorkRecord>,
}

fn shared_session_view(entry: &SessionEntry, records: Vec<WorkRecord>) -> SharedSessionView {
    SharedSessionView {
        provider: entry.provider.clone(),
        session_id: entry.session_id.clone(),
        title: entry
            .title
            .clone()
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| entry.preview.clone()),
        project: entry.project.clone(),
        cwd: entry.cwd.clone(),
        started_at: entry.started_at.clone(),
        ended_at: entry.ended_at.clone(),
        record_count: entry.record_count,
        records,
    }
}

pub fn open_hosted_share(
    bundle: &HostedShareBundle,
    recipient_secret: &[u8; 32],
) -> Result<Vec<SharedSessionView>> {
    ensure!(
        bundle.schema_version == SCHEMA_VERSION,
        "unsupported hosted share schema version {}",
        bundle.schema_version
    );
    let payload = unwrap_capability(&bundle.capability, recipient_secret)?;
    let chunks: HashMap<(&str, &str, &str), &[u8]> = bundle
        .chunks
        .iter()
        .map(|chunk| {
            (
                (
                    chunk.provider.as_str(),
                    chunk.session_id.as_str(),
                    chunk.hash.as_str(),
                ),
                chunk.envelope.as_slice(),
            )
        })
        .collect();
    let mut sessions = Vec::with_capacity(payload.sessions.len());
    for scoped in &payload.sessions {
        let entry = &scoped.entry;
        let mut jsonl = Vec::new();
        for chunk in &entry.chunks {
            let envelope = chunks
                .get(&(
                    entry.provider.as_str(),
                    entry.session_id.as_str(),
                    chunk.hash.as_str(),
                ))
                .with_context(|| format!("hosted chunk {} is missing", chunk.hash))?;
            let plaintext = decrypt(
                envelope,
                &scoped.session_key,
                &chunk_aad(&entry.session_id, &chunk.hash),
            )
            .with_context(|| format!("Failed to decrypt hosted chunk {}", chunk.hash))?;
            let bytes = decompress(&plaintext)
                .with_context(|| format!("Failed to decompress hosted chunk {}", chunk.hash))?;
            ensure!(
                sha256_hex(&bytes) == chunk.hash,
                "hosted chunk {} hash mismatch",
                chunk.hash
            );
            jsonl.extend_from_slice(&bytes);
        }
        let records = parse_jsonl(&jsonl, &entry.session_id)?;
        ensure!(
            records.len() == entry.record_count,
            "hosted session {}/{} declares {} records but contains {}",
            entry.provider,
            entry.session_id,
            entry.record_count,
            records.len()
        );
        sessions.push(shared_session_view(entry, records));
    }
    Ok(sessions)
}

/// Refuse to offload a session unless the remote catalog holds the same
/// content and every referenced chunk is present.
pub fn verify_remote_session(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    provider: &str,
    session_id: &str,
) -> Result<()> {
    let manifest = read_catalog(backend, key)?;
    let entry = manifest
        .sessions
        .iter()
        .find(|entry| entry.provider == provider && entry.session_id == session_id)
        .with_context(|| {
            format!(
                "session {provider}/{session_id} is not in the cloud catalog; run `sivtr sync now` first"
            )
        })?;
    let row = store::session_row_by_key(conn, provider, session_id)?
        .with_context(|| format!("session {provider}/{session_id} is not in the local archive"))?;
    ensure!(
        session_hash_for_row(conn, &row)? == entry.content_hash,
        "session {provider}/{session_id} has local changes not uploaded; run `sivtr sync now` first"
    );
    let session_key = session_key(key, provider, session_id);
    let scope_id = chunk_scope(&session_key, session_id);
    for chunk in &entry.chunks {
        let object_key = chunk_key(&chunk.hash, &scope_id)?;
        ensure!(
            backend.get(&object_key)?.is_some(),
            "remote chunk {} for {provider}/{session_id} is missing; refusing to offload",
            chunk.hash
        );
    }
    Ok(())
}

fn sync_pull_entries(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    generation: u64,
    entries: Vec<SessionEntry>,
) -> Result<SyncPullReport> {
    let mut added = 0usize;
    let mut unchanged = 0usize;
    let mut records_added = 0usize;
    let mut conflicts = Vec::new();
    let mut local_rows: HashMap<(String, String), store::SessionRow> =
        store::list_session_rows(conn, None, None, None)?
            .into_iter()
            .map(|row| ((row.provider.clone(), row.session_id.clone()), row))
            .collect();
    let mut local_paths: HashMap<(String, String), (String, String)> = local_rows
        .iter()
        .filter(|(_, row)| !row.source_path.is_empty())
        .map(|(key, row)| ((row.provider.clone(), row.source_path.clone()), key.clone()))
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let mut cache_updates = Vec::new();
    let mut backed = Vec::new();

    for entry in &entries {
        let map_key = (entry.provider.clone(), entry.session_id.clone());
        if let Some(row) = local_rows.get(&map_key) {
            let local_hash = match store::cached_cloud_hash(&cache, row) {
                Some(hash) => hash.to_owned(),
                None => {
                    let hash = session_hash_for_row(conn, row)?;
                    cache_updates.push((row.clone(), hash.clone()));
                    hash
                }
            };
            if local_hash == entry.content_hash {
                unchanged += 1;
                backed.push((
                    entry.provider.clone(),
                    entry.session_id.clone(),
                    row.content_revision,
                ));
            } else {
                conflicts.push(format!(
                    "{}/{} differs locally",
                    entry.provider, entry.session_id
                ));
            }
            continue;
        }

        let path_key = (entry.provider.clone(), entry.source_path.clone());
        if let Some(existing) = local_paths.get(&path_key) {
            conflicts.push(format!(
                "{}/{} source path is already archived as {}/{}",
                entry.provider, entry.session_id, existing.0, existing.1
            ));
            continue;
        }

        let json = download_session(
            backend,
            &session_key(key, &entry.provider, &entry.session_id),
            entry,
        )?;
        let records: Vec<WorkRecord> = parse_jsonl(&json, &entry.session_id)?;
        ensure!(
            records.len() == entry.record_count,
            "cloud session {}/{} declares {} records but contains {}",
            entry.provider,
            entry.session_id,
            entry.record_count,
            records.len()
        );
        ensure!(
            session_hash(&json, &serde_json::to_vec(&entry.usage_events)?) == entry.content_hash,
            "cloud session {}/{} content hash mismatch",
            entry.provider,
            entry.session_id
        );
        let workspace_key = entry.workspace_key.clone();
        let (_, row) = store::upsert_cloud_backed(
            conn,
            &SessionUpsert {
                provider: &entry.provider,
                session_id: &entry.session_id,
                source_path: Path::new(&entry.source_path),
                cwd: entry.cwd.as_deref(),
                workspace_key: &workspace_key,
                title: entry.title.as_deref(),
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &entry.usage_events,
            },
        )
        .with_context(|| {
            format!(
                "Failed to restore cloud session {}/{}",
                entry.provider, entry.session_id
            )
        })?;
        if entry.starred {
            store::set_session_starred(conn, &entry.provider, &entry.session_id, true)?;
        }
        cache_updates.push((row.clone(), entry.content_hash.clone()));
        local_rows.insert(map_key, row);
        if !entry.source_path.is_empty() {
            local_paths.insert(path_key, (entry.provider.clone(), entry.session_id.clone()));
        }
        added += 1;
        records_added += records.len();
    }
    store::mark_cloud_backed(conn, &backed)?;
    cache_cloud_hashes(conn, &cache_updates);

    Ok(SyncPullReport {
        generation,
        sessions_added: added,
        sessions_unchanged: unchanged,
        records_added,
        conflicts,
    })
}

pub fn sync_pull_capability(
    conn: &Connection,
    backend: &dyn CloudBackend,
    capability_id: &str,
    payload: &CapabilityPayload,
) -> Result<SyncPullReport> {
    ensure!(
        read_capability(backend, capability_id)?.is_some(),
        "capability `{capability_id}` was revoked"
    );
    let mut added = 0usize;
    let mut unchanged = 0usize;
    let mut records_added = 0usize;
    let mut conflicts = Vec::new();
    let mut local_rows: HashMap<(String, String), store::SessionRow> =
        store::list_session_rows(conn, None, None, None)?
            .into_iter()
            .map(|row| ((row.provider.clone(), row.session_id.clone()), row))
            .collect();
    let mut local_paths: HashMap<(String, String), (String, String)> = local_rows
        .iter()
        .filter(|(_, row)| !row.source_path.is_empty())
        .map(|(key, row)| ((row.provider.clone(), row.source_path.clone()), key.clone()))
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let mut cache_updates = Vec::new();
    let mut backed = Vec::new();

    for scoped in &payload.sessions {
        let entry = &scoped.entry;
        let map_key = (entry.provider.clone(), entry.session_id.clone());
        if let Some(row) = local_rows.get(&map_key) {
            let local_hash = match store::cached_cloud_hash(&cache, row) {
                Some(hash) => hash.to_owned(),
                None => {
                    let hash = session_hash_for_row(conn, row)?;
                    cache_updates.push((row.clone(), hash.clone()));
                    hash
                }
            };
            if local_hash == entry.content_hash {
                unchanged += 1;
                backed.push((
                    entry.provider.clone(),
                    entry.session_id.clone(),
                    row.content_revision,
                ));
            } else {
                conflicts.push(format!(
                    "{}/{} differs locally",
                    entry.provider, entry.session_id
                ));
            }
            continue;
        }

        let path_key = (entry.provider.clone(), entry.source_path.clone());
        if let Some(existing) = local_paths.get(&path_key) {
            conflicts.push(format!(
                "{}/{} source path is already archived as {}/{}",
                entry.provider, entry.session_id, existing.0, existing.1
            ));
            continue;
        }

        let json = download_session(backend, &scoped.session_key, entry)?;
        let records = parse_jsonl(&json, &entry.session_id)?;
        ensure!(
            records.len() == entry.record_count,
            "cloud session {}/{} declares {} records but contains {}",
            entry.provider,
            entry.session_id,
            entry.record_count,
            records.len()
        );
        ensure!(
            session_hash(&json, &serde_json::to_vec(&entry.usage_events)?) == entry.content_hash,
            "cloud session {}/{} content hash mismatch",
            entry.provider,
            entry.session_id
        );
        let workspace_key = entry.workspace_key.clone();
        let (_, row) = store::upsert_cloud_backed(
            conn,
            &SessionUpsert {
                provider: &entry.provider,
                session_id: &entry.session_id,
                source_path: Path::new(&entry.source_path),
                cwd: entry.cwd.as_deref(),
                workspace_key: &workspace_key,
                title: entry.title.as_deref(),
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &entry.usage_events,
            },
        )
        .with_context(|| {
            format!(
                "Failed to restore cloud session {}/{}",
                entry.provider, entry.session_id
            )
        })?;
        if entry.starred {
            store::set_session_starred(conn, &entry.provider, &entry.session_id, true)?;
        }
        cache_updates.push((row.clone(), entry.content_hash.clone()));
        local_rows.insert(map_key, row);
        if !entry.source_path.is_empty() {
            local_paths.insert(path_key, (entry.provider.clone(), entry.session_id.clone()));
        }
        added += 1;
        records_added += records.len();
    }
    store::mark_cloud_backed(conn, &backed)?;
    cache_cloud_hashes(conn, &cache_updates);

    Ok(SyncPullReport {
        generation: 0,
        sessions_added: added,
        sessions_unchanged: unchanged,
        records_added,
        conflicts,
    })
}

pub fn reclaim_cache(
    conn: &mut Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    scope: &CapabilityScope,
) -> Result<usize> {
    let catalog = read_catalog(backend, key)?;
    ensure!(
        catalog.generation > 0,
        "remote catalog is missing; refusing to reclaim local history"
    );
    let keep: BTreeSet<(String, String)> = sessions_in_scope(&catalog, scope)
        .into_iter()
        .map(|entry| (entry.provider, entry.session_id))
        .collect();
    let manifest: HashMap<(String, String), &SessionEntry> = catalog
        .sessions
        .iter()
        .map(|entry| ((entry.provider.clone(), entry.session_id.clone()), entry))
        .collect();
    let mut candidates = Vec::new();
    for row in store::list_session_rows(conn, None, None, None)? {
        let map_key = (row.provider.clone(), row.session_id.clone());
        if keep.contains(&map_key) {
            continue;
        }
        let Some(entry) = manifest.get(&map_key) else {
            continue;
        };
        let session_key = session_key(key, &entry.provider, &entry.session_id);
        let scope_id = chunk_scope(&session_key, &entry.session_id);
        for chunk in &entry.chunks {
            let object_key = chunk_key(&chunk.hash, &scope_id)?;
            ensure!(
                backend.get(&object_key)?.is_some(),
                "remote chunk {} for {}/{} is missing; refusing to reclaim",
                chunk.hash,
                entry.provider,
                entry.session_id
            );
        }
        candidates.push(row);
    }
    let transaction = conn
        .transaction()
        .context("Failed to start cache reclaim transaction")?;
    for row in &candidates {
        transaction
            .execute(
                "INSERT OR REPLACE INTO offloaded_sessions
                 (provider, session_id, source_path, title, size_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    row.provider,
                    row.session_id,
                    row.source_path,
                    row.title,
                    row.size,
                ],
            )
            .context("Failed to record the reclaimed session tombstone")?;
        store::remove_session_embeddings(&transaction, &row.provider, &row.session_id)?;
        transaction
            .execute("DELETE FROM records WHERE session_row = ?1", [row.row_id])
            .context("Failed to remove cached records")?;
        transaction
            .execute("DELETE FROM sessions WHERE id = ?1", [row.row_id])
            .context("Failed to remove cached session")?;
    }
    transaction
        .commit()
        .context("Failed to commit cache reclaim")?;
    Ok(candidates.len())
}

pub fn verify_remote(backend: &dyn CloudBackend, key: &[u8; 32]) -> Result<VerifyReport> {
    let manifest = read_catalog(backend, key)?;
    let mut chunks_checked = 0usize;
    let mut bytes_verified = 0u64;
    for entry in &manifest.sessions {
        let session_key = session_key(key, &entry.provider, &entry.session_id);
        let scope = chunk_scope(&session_key, &entry.session_id);
        let mut session_bytes = Vec::new();
        for chunk in &entry.chunks {
            let object_key = chunk_key(&chunk.hash, &scope)?;
            let envelope = backend
                .get(&object_key)?
                .with_context(|| format!("cloud chunk {} is missing", chunk.hash))?;
            let plaintext = decrypt(
                &envelope,
                &session_key,
                &chunk_aad(&entry.session_id, &chunk.hash),
            )
            .with_context(|| format!("Failed to decrypt cloud chunk {}", chunk.hash))?;
            let bytes = decompress(&plaintext)
                .with_context(|| format!("Failed to decompress cloud chunk {}", chunk.hash))?;
            ensure!(
                sha256_hex(&bytes) == chunk.hash,
                "cloud chunk {} hash mismatch",
                chunk.hash
            );
            session_bytes.extend_from_slice(&bytes);
            chunks_checked += 1;
            bytes_verified += bytes.len() as u64;
        }
        ensure!(
            session_hash(&session_bytes, &serde_json::to_vec(&entry.usage_events)?)
                == entry.content_hash,
            "cloud session {}/{} content hash mismatch",
            entry.provider,
            entry.session_id
        );
    }
    Ok(VerifyReport {
        generation: manifest.generation,
        sessions: manifest.sessions.len(),
        chunks_checked,
        bytes_verified,
    })
}

pub fn sync_status(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<SyncStatus> {
    let manifest = read_catalog(backend, key)?;
    let remote: HashMap<(&str, &str), &SessionEntry> = manifest
        .sessions
        .iter()
        .map(|entry| ((entry.provider.as_str(), entry.session_id.as_str()), entry))
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let mut missing = Vec::new();
    let mut changed = Vec::new();
    let mut local_sessions = 0usize;
    let mut cache_updates = Vec::new();

    for row in store::list_session_rows(conn, None, None, None)? {
        local_sessions += 1;
        let label = format!("{}/{}", row.provider, row.session_id);
        let Some(entry) = remote.get(&(row.provider.as_str(), row.session_id.as_str())) else {
            missing.push(label);
            continue;
        };
        let content_hash = match store::cached_cloud_hash(&cache, &row) {
            Some(hash) => hash.to_owned(),
            None => {
                let hash = session_hash_for_row(conn, &row)?;
                cache_updates.push((row.clone(), hash.clone()));
                hash
            }
        };
        if content_hash != entry.content_hash {
            changed.push(label);
        }
    }
    cache_cloud_hashes(conn, &cache_updates);

    let mut logical_bytes = 0u64;
    let mut unique = HashMap::<(&str, &str, &str), u64>::new();
    for entry in &manifest.sessions {
        for chunk in &entry.chunks {
            logical_bytes = logical_bytes.saturating_add(chunk.bytes);
            unique.insert(
                (
                    entry.provider.as_str(),
                    entry.session_id.as_str(),
                    chunk.hash.as_str(),
                ),
                chunk.bytes,
            );
        }
    }
    let stored_bytes = unique.values().copied().sum();

    Ok(SyncStatus {
        generation: manifest.generation,
        created_at: manifest.created_at,
        device_id: manifest.device_id,
        local_sessions,
        remote_sessions: manifest.sessions.len(),
        missing,
        changed,
        logical_bytes,
        stored_bytes,
        unique_chunks: unique.len(),
    })
}

fn chunk_keys_for_entry(entry: &SessionEntry, session_key: &[u8; 32]) -> Result<Vec<String>> {
    let scope = chunk_scope(session_key, &entry.session_id);
    entry
        .chunks
        .iter()
        .map(|chunk| chunk_key(&chunk.hash, &scope))
        .collect()
}

pub fn garbage_collect(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    grace: Duration,
    dry_run: bool,
) -> Result<GcReport> {
    let _lock = acquire_cloud_lock(backend)?;
    let catalog = read_catalog(backend, key)?;
    ensure!(
        catalog.generation > 0,
        "remote catalog is missing; refusing to garbage collect"
    );
    let mut referenced = HashSet::new();
    for capability in backend.list("caps/")? {
        let id = capability
            .key
            .strip_prefix("caps/")
            .and_then(|key| key.strip_suffix(".enc"))
            .with_context(|| format!("invalid capability object `{}`", capability.key))?;
        let pin = read_capability_pin(backend, key, id)?.with_context(|| {
            format!("capability `{id}` has no pin; revoke or recreate it before gc")
        })?;
        referenced.extend(pin.object_keys);
    }
    for entry in &catalog.sessions {
        let session_key = session_key(key, &entry.provider, &entry.session_id);
        referenced.extend(chunk_keys_for_entry(entry, &session_key)?);
    }

    let now = SystemTime::now();
    let mut report = GcReport {
        generation: catalog.generation,
        scanned: 0,
        referenced: referenced.len(),
        orphaned: 0,
        deleted: 0,
        retained: 0,
        bytes_deleted: 0,
        dry_run,
    };
    for object in backend.list("objects/")? {
        report.scanned += 1;
        if referenced.contains(&object.key) {
            continue;
        }
        report.orphaned += 1;
        let old_enough = match object.modified {
            Some(modified) => now
                .duration_since(modified)
                .map(|age| age >= grace)
                .unwrap_or(false),
            None => grace.is_zero(),
        };
        if !old_enough {
            report.retained += 1;
            continue;
        }
        if !dry_run {
            backend.delete(&object.key)?;
        }
        report.deleted += 1;
        report.bytes_deleted += object.size;
    }
    Ok(report)
}

fn load_session_usage(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<(Vec<crate::usage::UsageEvent>, Vec<u8>)> {
    let stored = store::load_usage_events(conn, Some(provider), Some(session_id), None, None)?;
    let events = stored
        .into_iter()
        .map(|event| crate::usage::UsageEvent {
            model: event.model,
            input_tokens: event.input_tokens,
            output_tokens: event.output_tokens,
            cache_creation_tokens: event.cache_creation_tokens,
            cache_read_tokens: event.cache_read_tokens,
            occurred_at: event.occurred_at,
            dedup_key: event.dedup_key,
        })
        .collect::<Vec<_>>();
    let json = serde_json::to_vec(&events).context("Failed to serialize usage events")?;
    Ok((events, json))
}

fn session_hash(jsonl: &[u8], usage_json: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(jsonl);
    hasher.update(usage_json);
    hex_digest(&hasher.finalize())
}

fn session_preview(records: &[WorkRecord]) -> String {
    const LIMIT: usize = 4096;
    let mut preview = String::new();
    let mut count = 0usize;
    for record in records {
        if count >= LIMIT {
            break;
        }
        if !preview.is_empty() {
            preview.push('\n');
            count += 1;
        }
        for ch in record.combined_text().chars() {
            if count >= LIMIT {
                break;
            }
            preview.push(ch);
            count += 1;
        }
    }
    preview
}

fn canonical_jsonl(records: &[WorkRecord]) -> Result<Vec<u8>> {
    let mut ordered: Vec<&WorkRecord> = records.iter().collect();
    ordered.sort_by_cached_key(|record| record.work_ref.to_string());
    let mut output = Vec::new();
    for record in ordered {
        serde_json::to_writer(&mut output, record).context("Failed to serialize cloud record")?;
        output.push(b'\n');
    }
    Ok(output)
}

fn parse_jsonl(bytes: &[u8], session_id: &str) -> Result<Vec<WorkRecord>> {
    let text = std::str::from_utf8(bytes).context("Backup session is not valid UTF-8")?;
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            serde_json::from_str(line).with_context(|| {
                format!(
                    "Failed to parse record {} of cloud session {session_id}",
                    index + 1
                )
            })
        })
        .collect()
}

struct PreparedChunk {
    hash: String,
    envelope: Vec<u8>,
    bytes: u64,
}

fn prepare_chunk(key: &[u8; 32], session_id: &str, piece: &[u8]) -> Result<PreparedChunk> {
    let hash = sha256_hex(piece);
    let compressed = compress(piece)?;
    let envelope = encrypt(&compressed, key, &chunk_aad(session_id, &hash))?;
    Ok(PreparedChunk {
        hash,
        envelope,
        bytes: piece.len() as u64,
    })
}

fn upload_chunks(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    session_id: &str,
    jsonl: &[u8],
    uploaded: &mut usize,
    reused: &mut usize,
    bytes_uploaded: &mut u64,
) -> Result<Vec<ChunkRef>> {
    let scope = chunk_scope(key, session_id);
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .clamp(1, 4);
    let pieces = split_chunks(jsonl);
    let mut chunks = Vec::with_capacity(pieces.len());
    for batch in pieces.chunks(workers) {
        let prepared = std::thread::scope(|threads| {
            let mut handles = Vec::with_capacity(batch.len());
            let mut first_error = None;
            for piece in batch {
                let piece = *piece;
                match std::thread::Builder::new()
                    .spawn_scoped(threads, move || prepare_chunk(key, session_id, piece))
                {
                    Ok(handle) => handles.push(handle),
                    Err(error) => {
                        first_error = Some(anyhow::Error::from(error));
                        break;
                    }
                }
            }
            let mut prepared = Vec::with_capacity(handles.len());
            for handle in handles {
                match handle.join() {
                    Ok(Ok(chunk)) => prepared.push(chunk),
                    Ok(Err(error)) => {
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                    Err(_) => {
                        if first_error.is_none() {
                            first_error = Some(anyhow::anyhow!("cloud chunk worker panicked"));
                        }
                    }
                }
            }
            first_error.map_or(Ok(prepared), Err)
        })?;
        for prepared in prepared {
            let object_key = chunk_key(&prepared.hash, &scope)?;
            if backend.put_if_absent(&object_key, &prepared.envelope)? {
                *uploaded += 1;
                *bytes_uploaded += prepared.envelope.len() as u64;
            } else {
                *reused += 1;
            }
            chunks.push(ChunkRef {
                hash: prepared.hash,
                bytes: prepared.bytes,
            });
        }
    }
    Ok(chunks)
}

fn download_session(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    entry: &SessionEntry,
) -> Result<Vec<u8>> {
    let scope = chunk_scope(key, &entry.session_id);
    let mut output = Vec::new();
    for chunk in &entry.chunks {
        let object_key = chunk_key(&chunk.hash, &scope)?;
        let envelope = backend
            .get(&object_key)?
            .with_context(|| format!("cloud chunk {} is missing", chunk.hash))?;
        let plaintext = decrypt(&envelope, key, &chunk_aad(&entry.session_id, &chunk.hash))?;
        output.extend_from_slice(
            &decompress(&plaintext)
                .with_context(|| format!("Failed to decompress cloud chunk {}", chunk.hash))?,
        );
    }
    Ok(output)
}

fn compress(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bytes)
        .context("Failed to compress cloud data")?;
    encoder
        .finish()
        .context("Failed to finish cloud compression")
}

fn decompress(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = GzDecoder::new(bytes);
    let mut output = Vec::new();
    decoder
        .read_to_end(&mut output)
        .context("Failed to decompress cloud data")?;
    Ok(output)
}

fn encrypt(plaintext: &[u8], key: &[u8; 32], aad: &str) -> Result<Vec<u8>> {
    let mut nonce_bytes = [0_u8; 12];
    getrandom::fill(&mut nonce_bytes).context("OS random source unavailable")?;
    let cipher_key = Key::<Aes256Gcm>::try_from(key.as_slice())
        .map_err(|_| anyhow::anyhow!("invalid library master key"))?;
    let nonce = Nonce::try_from(nonce_bytes.as_slice())
        .map_err(|_| anyhow::anyhow!("invalid cloud nonce"))?;
    let cipher = Aes256Gcm::new(&cipher_key);
    let sealed = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| anyhow::anyhow!("AES-GCM cloud encryption failed"))?;
    let mut envelope = Vec::with_capacity(ENVELOPE_HEADER_BYTES + sealed.len());
    envelope.extend_from_slice(ENVELOPE_MAGIC);
    envelope.push(SCHEMA_VERSION as u8);
    envelope.extend_from_slice(&nonce_bytes);
    envelope.extend_from_slice(&sealed);
    Ok(envelope)
}

fn decrypt(envelope: &[u8], key: &[u8; 32], aad: &str) -> Result<Vec<u8>> {
    ensure!(
        envelope.len() >= ENVELOPE_HEADER_BYTES + TAG_BYTES,
        "cloud envelope is truncated"
    );
    ensure!(
        &envelope[..8] == ENVELOPE_MAGIC,
        "cloud envelope has an invalid header"
    );
    ensure!(
        envelope[8] == SCHEMA_VERSION as u8,
        "unsupported cloud envelope version {}",
        envelope[8]
    );
    let nonce_bytes = &envelope[9..21];
    let sealed = &envelope[ENVELOPE_HEADER_BYTES..];
    let cipher_key = Key::<Aes256Gcm>::try_from(key.as_slice())
        .map_err(|_| anyhow::anyhow!("invalid library master key"))?;
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| anyhow::anyhow!("invalid cloud nonce"))?;
    let cipher = Aes256Gcm::new(&cipher_key);
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: sealed,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| {
            anyhow::anyhow!("cloud decryption failed; check the master key and remote data")
        })
}

fn manifest_aad() -> String {
    format!("sivtr-cloud-catalog-v{SCHEMA_VERSION}")
}

fn chunk_aad(session_id: &str, hash: &str) -> String {
    format!("sivtr-cloud-chunk-v{SCHEMA_VERSION}:{session_id}:{hash}")
}

fn chunk_key(hash: &str, scope: &str) -> Result<String> {
    ensure!(hash.len() >= 2, "invalid cloud chunk hash");
    Ok(format!("objects/{}/{}/{}", scope, &hash[..2], hash))
}

fn chunk_scope(key: &[u8; 32], session_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"sivtr-cloud-scope-v1");
    hasher.update(key);
    hasher.update(b"\0");
    hasher.update(session_id.as_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex_digest(Sha256::digest(bytes).as_slice())
}

fn hex_digest(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[derive(Debug, Clone)]
pub struct LocalDirBackend {
    root: PathBuf,
}

impl LocalDirBackend {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn resolve(&self, key: &str) -> Result<PathBuf> {
        ensure!(
            !key.starts_with('/') && !key.starts_with('\\') && !key.contains('\\'),
            "invalid cloud object key"
        );
        let segments: Vec<&str> = key.split('/').collect();
        ensure!(
            !segments.is_empty()
                && segments
                    .iter()
                    .all(|segment| !segment.is_empty() && *segment != ".."),
            "invalid cloud object key"
        );
        Ok(self.root.join(segments.iter().collect::<PathBuf>()))
    }
}

fn unique_temp_path(path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .with_context(|| format!("cloud object {} has no file name", path.display()))?;
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).context("OS random source unavailable")?;
    let suffix: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut temporary = name.to_os_string();
    temporary.push(format!(".tmp-{suffix}"));
    Ok(path.with_file_name(temporary))
}

fn collect_cloud_objects(
    root: &Path,
    key_prefix: &str,
    relative: &Path,
    output: &mut Vec<CloudObject>,
) -> Result<()> {
    for entry in fs::read_dir(root)
        .with_context(|| format!("Failed to list cloud directory {}", root.display()))?
    {
        let entry = entry?;
        let file_type = entry
            .file_type()
            .with_context(|| format!("Failed to inspect cloud entry {}", entry.path().display()))?;
        let name = entry.file_name();
        let relative = relative.join(&name);
        if file_type.is_dir() {
            collect_cloud_objects(&entry.path(), key_prefix, &relative, output)?;
        } else if file_type.is_file() {
            let metadata = entry.metadata().with_context(|| {
                format!("Failed to read cloud entry {}", entry.path().display())
            })?;
            let relative_key = relative.to_string_lossy().replace('\\', "/");
            output.push(CloudObject {
                key: if key_prefix.is_empty() {
                    relative_key
                } else {
                    format!("{key_prefix}/{relative_key}")
                },
                modified: metadata.modified().ok(),
                size: metadata.len(),
            });
        }
    }
    Ok(())
}

impl CloudBackend for LocalDirBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        let path = self.resolve(key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create cloud directory {}", parent.display())
            })?;
        }
        let temporary = unique_temp_path(&path)?;
        fs::write(&temporary, bytes)
            .with_context(|| format!("Failed to write cloud object {}", path.display()))?;
        fs::rename(&temporary, &path)
            .with_context(|| format!("Failed to install cloud object {}", path.display()))?;
        Ok(())
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        let path = self.resolve(key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create cloud directory {}", parent.display())
            })?;
        }
        let temporary = unique_temp_path(&path)?;
        fs::write(&temporary, bytes)
            .with_context(|| format!("Failed to stage cloud object {}", path.display()))?;
        match fs::hard_link(&temporary, &path) {
            Ok(()) => {
                let _ = fs::remove_file(&temporary);
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&temporary);
                Ok(false)
            }
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                Err(error)
                    .with_context(|| format!("Failed to publish cloud object {}", path.display()))
            }
        }
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let path = self.resolve(key)?;
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .with_context(|| format!("Failed to read cloud object {}", path.display()))?;
        Ok(Some(bytes))
    }

    fn delete(&self, key: &str) -> Result<()> {
        let path = self.resolve(key)?;
        if path.exists() {
            fs::remove_file(&path)
                .with_context(|| format!("Failed to delete cloud object {}", path.display()))?;
        }
        Ok(())
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        let prefix = prefix.trim_matches('/');
        let root = if prefix.is_empty() {
            self.root.clone()
        } else {
            self.resolve(prefix)?
        };
        if !root.is_dir() {
            return Ok(Vec::new());
        }
        let mut objects = Vec::new();
        collect_cloud_objects(&root, prefix, Path::new(""), &mut objects)?;
        Ok(objects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::schema::init_schema;
    use crate::archive::store::SessionUpsert;
    use crate::record::model::MessageRole;
    use crate::test_fixtures::{message_part, terminal_record};
    use rusqlite::Connection;
    use std::collections::BTreeMap;
    use std::path::Path;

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

    #[test]
    fn envelope_round_trip_uses_aad() {
        let key = [7_u8; 32];
        let envelope = encrypt(b"payload", &key, "aad").expect("encrypt");
        assert_eq!(
            decrypt(&envelope, &key, "aad").expect("decrypt"),
            b"payload"
        );
        assert!(decrypt(&envelope, &key, "other").is_err());
    }

    #[test]
    fn content_defined_chunks_cover_bytes_and_stay_bounded() {
        let data = (0..(3 * 1024 * 1024u32))
            .map(|index| (index.wrapping_mul(31) % 251) as u8)
            .collect::<Vec<_>>();
        let pieces = split_chunks(&data);
        assert!(!pieces.is_empty());
        assert_eq!(
            pieces.iter().map(|piece| piece.len()).sum::<usize>(),
            data.len()
        );
        assert!(pieces
            .iter()
            .all(|piece| !piece.is_empty() && piece.len() <= CHUNK_MAX_BYTES));
    }

    #[test]
    fn chunk_hash_is_content_addressed() {
        let first = sha256_hex(b"same");
        let second = sha256_hex(b"same");
        assert_eq!(first, second);
        assert_eq!(
            chunk_key(&first, "scope").expect("key"),
            format!("objects/scope/{}/{}", &first[..2], first)
        );
    }

    #[test]
    fn sync_push_pull_and_verify_round_trip() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("session-1", 1, "first", "cloud payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "session-1",
                source_path: Path::new("memory://session-1"),
                cwd: None,
                workspace_key: "",
                title: Some("first"),
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");

        let backend = MemoryBackend::new();
        let key = [9_u8; 32];
        let pushed = sync_push(&conn, &backend, &key, "test-device").expect("push");
        assert_eq!(pushed.generation, 1);
        assert_eq!(pushed.sessions_written, 1);
        assert!(pushed.chunks_uploaded > 0);

        let status = sync_status(&conn, &backend, &key).expect("status");
        assert!(status.missing.is_empty());
        assert!(status.changed.is_empty());

        let verified = verify_remote(&backend, &key).expect("verify");
        assert_eq!(verified.generation, 1);
        assert_eq!(verified.sessions, 1);
        assert!(verified.chunks_checked > 0);

        conn.execute("UPDATE sessions SET cloud_backed = 0", [])
            .expect("clear cloud-backed flag");
        let pulled_identical = sync_pull(&conn, &backend, &key).expect("pull identical");
        assert_eq!(pulled_identical.sessions_added, 0);
        assert_eq!(pulled_identical.sessions_unchanged, 1);
        let row = store::list_session_rows(&conn, Some("terminal"), Some("session-1"), None)
            .expect("list sessions")
            .into_iter()
            .next()
            .expect("local session");
        assert!(row.cloud_backed, "identical pull marks the local row");

        conn.execute_batch("DELETE FROM records; DELETE FROM sessions;")
            .expect("clear archive");
        let pulled = sync_pull(&conn, &backend, &key).expect("pull");
        assert_eq!(pulled.sessions_added, 1);
        assert_eq!(pulled.records_added, 1);
        assert!(pulled.conflicts.is_empty());

        let restored = store::load_records_by_key(&conn, "terminal", "session-1", BlobMode::Full)
            .expect("load restored")
            .expect("restored session exists");
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].title, "first");
        assert_eq!(
            store::remove_missing_sessions(&conn, "terminal", &[]).expect("source cleanup"),
            0,
            "cloud-restored sessions survive source reconciliation"
        );
    }

    #[test]
    fn stale_local_state_refreshes_from_catalog() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("stale-session", 1, "stale", "recover me")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "stale-session",
                source_path: Path::new("memory://stale-session"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
        let backend = MemoryBackend::new();
        let key = [17_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("initial push");
        conn.execute_batch("DELETE FROM records; DELETE FROM sessions;")
            .expect("simulate stale local cache");
        sync_push(&conn, &backend, &key, "device").expect("push with stale cache");
        let pulled = sync_pull(&conn, &backend, &key).expect("refresh");
        assert_eq!(pulled.sessions_added, 1);
        assert!(
            store::load_records_by_key(&conn, "terminal", "stale-session", BlobMode::Full)
                .expect("load")
                .is_some()
        );
    }

    #[test]
    fn repeated_push_is_idempotent() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("session-2", 1, "second", "stable payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "session-2",
                source_path: Path::new("memory://session-2"),
                cwd: None,
                workspace_key: "",
                title: Some("second"),
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
        let backend = MemoryBackend::new();
        let key = [3_u8; 32];
        let first = sync_push(&conn, &backend, &key, "device").expect("first push");
        let second = sync_push(&conn, &backend, &key, "device").expect("second push");
        assert_eq!(first.generation, 1);
        assert_eq!(second.generation, 1);
        assert_eq!(second.sessions_written, 0);
        assert_eq!(second.chunks_uploaded, 0);
    }

    #[test]
    fn cloud_hash_cache_invalidates_on_local_change() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let insert = |text: &str, stamp: (u64, u32, u64)| {
            let records = vec![terminal_record("cached", 1, "cached", text)];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: "cached",
                    source_path: Path::new("memory://cached"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp,
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        };
        insert("first payload", (1, 0, 13));
        let backend = MemoryBackend::new();
        let key = [51_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("initial push");
        let cached: i64 = conn
            .query_row("SELECT COUNT(*) FROM cloud_session_cache", [], |row| {
                row.get(0)
            })
            .expect("cache count");
        assert_eq!(cached, 1);
        assert!(sync_status(&conn, &backend, &key)
            .expect("warm status")
            .changed
            .is_empty());

        insert("other payload", (1, 0, 13));
        assert_eq!(
            sync_status(&conn, &backend, &key)
                .expect("changed status")
                .changed,
            vec!["terminal/cached".to_string()]
        );
        let pushed = sync_push(&conn, &backend, &key, "device").expect("second push");
        assert_eq!(pushed.generation, 2);
        assert_eq!(pushed.sessions_written, 1);
        assert!(sync_status(&conn, &backend, &key)
            .expect("clean status")
            .changed
            .is_empty());
    }

    #[test]
    fn stale_revision_cannot_store_a_cloud_hash() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("revision", 1, "revision", "first")];
        let (_, first) = store::upsert_session_versioned(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "revision",
                source_path: Path::new("memory://revision"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 5),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("first insert");
        let changed = vec![terminal_record("revision", 1, "revision", "other")];
        let (_, second) = store::upsert_session_versioned(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "revision",
                source_path: Path::new("memory://revision"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 5),
                fingerprint: 0,
                records: &changed,
                usage_events: &[],
            },
        )
        .expect("second insert");
        assert!(first.content_revision < second.content_revision);

        store::store_cloud_hashes(&conn, &[(first, "stale".into())]).expect("stale cache");
        assert!(store::cloud_hash_map(&conn).expect("cache").is_empty());
        store::store_cloud_hashes(&conn, &[(second, "fresh".into())]).expect("fresh cache");
        let cache = store::cloud_hash_map(&conn).expect("cache");
        assert_eq!(cache.len(), 1);
        assert_eq!(
            cache.values().next().expect("row").content_hash.as_str(),
            "fresh"
        );
    }

    #[test]
    fn push_marks_local_sessions_as_cloud_backed() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("backed", 1, "backed", "payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "backed",
                source_path: Path::new("memory://backed"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 7),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
        let backend = MemoryBackend::new();
        let key = [57_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("push");
        let row = store::session_row_by_key(&conn, "terminal", "backed")
            .expect("row")
            .expect("session");
        assert!(row.cloud_backed);
        assert_eq!(
            store::remove_missing_sessions(&conn, "terminal", &[]).expect("cleanup"),
            0
        );
    }

    #[test]
    fn empty_remote_push_creates_an_initial_catalog() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let backend = MemoryBackend::new();
        let key = [53_u8; 32];
        let pushed = sync_push(&conn, &backend, &key, "device").expect("push");
        assert_eq!(pushed.generation, 1);
        assert_eq!(pushed.sessions_total, 0);
        let catalog = read_catalog(&backend, &key).expect("catalog");
        assert_eq!(catalog.generation, 1);
        assert!(catalog.sessions.is_empty());
        assert_eq!(
            sync_pull(&conn, &backend, &key)
                .expect("pull")
                .sessions_added,
            0
        );
    }

    #[test]
    fn push_keeps_a_moved_session_and_the_new_path_owner() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let upsert = |session_id: &str, path: &str| {
            let records = vec![terminal_record(session_id, 1, session_id, "payload")];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id,
                    source_path: Path::new(path),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (1, 0, 7),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("upsert session");
        };
        upsert("moved", "memory://old");
        let backend = MemoryBackend::new();
        let key = [54_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("initial push");
        upsert("moved", "memory://new");
        upsert("new-owner", "memory://old");
        let pushed = sync_push(&conn, &backend, &key, "device").expect("moved push");
        assert_eq!(pushed.sessions_removed, 0);
        let catalog = read_catalog(&backend, &key).expect("catalog");
        let paths = catalog
            .sessions
            .iter()
            .map(|entry| (entry.session_id.as_str(), entry.source_path.as_str()))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(paths.get("moved"), Some(&"memory://new"));
        assert_eq!(paths.get("new-owner"), Some(&"memory://old"));
    }

    #[test]
    fn excluded_session_does_not_remove_a_stale_remote_path_owner() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let upsert = |session_id: &str| {
            let records = vec![terminal_record(session_id, 1, session_id, "payload")];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id,
                    source_path: Path::new("memory://shared-path"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (1, 0, 7),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("upsert session");
        };
        upsert("remote-owner");
        let backend = MemoryBackend::new();
        let key = [55_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("initial push");
        conn.execute(
            "DELETE FROM sessions WHERE provider = 'terminal' AND session_id = 'remote-owner'",
            [],
        )
        .expect("delete local owner");
        upsert("attached");
        let excluded = BTreeSet::from([("terminal".to_string(), "attached".to_string())]);
        let pushed =
            sync_push_excluding(&conn, &backend, &key, "device", &excluded).expect("excluded push");
        assert_eq!(pushed.sessions_removed, 0);
        let catalog = read_catalog(&backend, &key).expect("catalog");
        assert_eq!(catalog.sessions.len(), 1);
        assert_eq!(catalog.sessions[0].session_id, "remote-owner");
    }

    #[test]
    fn excluded_conflicting_session_is_not_marked_cloud_backed() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let upsert = |text: &str| {
            let records = vec![terminal_record("attached", 1, text, "payload")];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: "attached",
                    source_path: Path::new("memory://attached"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (1, 0, 7),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("upsert session");
        };
        upsert("old");
        let backend = MemoryBackend::new();
        let key = [56_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("initial push");
        conn.execute("UPDATE sessions SET cloud_backed = 0", [])
            .expect("clear marker");
        upsert("new");

        let excluded = BTreeSet::from([("terminal".to_string(), "attached".to_string())]);
        sync_push_excluding(&conn, &backend, &key, "device", &excluded).expect("excluded push");
        let rows = store::list_session_rows(&conn, Some("terminal"), Some("attached"), None)
            .expect("list sessions");
        assert!(!rows[0].cloud_backed);
    }

    #[test]
    fn push_replaces_remote_entry_for_reused_source_path() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let insert = |session_id: &str| {
            let records = vec![terminal_record(session_id, 1, session_id, "payload")];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id,
                    source_path: Path::new("memory://same-file"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (1, 0, 7),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        };
        insert("old-id");
        let backend = MemoryBackend::new();
        let key = [52_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("initial push");
        insert("new-id");
        let pushed = sync_push(&conn, &backend, &key, "device").expect("replacement push");
        assert_eq!(pushed.sessions_removed, 1);
        assert_eq!(pushed.sessions_written, 1);
        let catalog = read_catalog(&backend, &key).expect("catalog");
        assert_eq!(catalog.sessions.len(), 1);
        assert_eq!(catalog.sessions[0].session_id, "new-id");
        assert!(
            sync_pull(&conn, &backend, &key)
                .expect("pull")
                .sessions_added
                == 0
        );
    }

    #[test]
    fn capability_id_cannot_be_republished() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("published", 1, "published", "payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "published",
                source_path: Path::new("memory://published"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 7),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
        let backend = MemoryBackend::new();
        let key = [63_u8; 32];
        let recipient = [64_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("push");
        create_capability(
            &backend,
            &key,
            &recipient_public_key(&recipient),
            CapabilityScope::Session("published".into()),
            "published-id",
            None,
        )
        .expect("first capability");
        assert!(create_capability(
            &backend,
            &key,
            &recipient_public_key(&recipient),
            CapabilityScope::Provider("terminal".into()),
            "published-id",
            None,
        )
        .is_err());
        let capability = read_capability(&backend, "published-id")
            .expect("read")
            .expect("published");
        assert_eq!(
            capability.scope,
            CapabilityScope::Session("published".into())
        );
    }

    #[test]
    fn capability_pin_preserves_chunks_until_revoke() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let insert = |text: &str| {
            let records = vec![terminal_record("pin-session", 1, "pin", text)];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: "pin-session",
                    source_path: Path::new("memory://pin-session"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (1, 0, text.len() as u64),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        };
        insert("old pinned payload");
        let backend = MemoryBackend::new();
        let library_key = [71_u8; 32];
        let recipient = [72_u8; 32];
        sync_push(&conn, &backend, &library_key, "device").expect("push");
        create_capability(
            &backend,
            &library_key,
            &recipient_public_key(&recipient),
            CapabilityScope::Session("pin-session".into()),
            "cap-pin",
            None,
        )
        .expect("create capability");
        insert("new payload");
        sync_push(&conn, &backend, &library_key, "device").expect("second push");

        let pinned =
            garbage_collect(&backend, &library_key, Duration::ZERO, false).expect("pinned gc");
        assert_eq!(pinned.deleted, 0);
        assert!(verify_remote(&backend, &library_key).is_ok());

        revoke_capability(&backend, "cap-pin").expect("revoke");
        let released =
            garbage_collect(&backend, &library_key, Duration::ZERO, false).expect("released gc");
        assert!(released.orphaned > 0);
        assert!(released.deleted > 0);
        assert!(verify_remote(&backend, &library_key).is_ok());
    }

    #[test]
    fn garbage_collect_refuses_while_capabilities_exist() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("shared-gc", 1, "shared", "payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "shared-gc",
                source_path: Path::new("memory://shared-gc"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 7),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
        let backend = MemoryBackend::new();
        let key = [62_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("push");
        backend.put("caps/cap-1", b"encrypted").expect("capability");
        assert!(garbage_collect(&backend, &key, Duration::ZERO, true).is_err());
    }

    #[test]
    fn local_backend_lists_objects_recursively() {
        let directory = tempfile::tempdir().expect("temp cloud");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        backend
            .put("objects/scope/aa/one", b"one")
            .expect("put one");
        backend
            .put("objects/scope/bb/two", b"two")
            .expect("put two");
        backend
            .put("catalog.json.enc", b"catalog")
            .expect("put catalog");
        let mut objects = backend.list("objects/").expect("list");
        objects.sort_by(|left, right| left.key.cmp(&right.key));
        assert_eq!(
            objects
                .iter()
                .map(|object| object.key.as_str())
                .collect::<Vec<_>>(),
            vec!["objects/scope/aa/one", "objects/scope/bb/two"]
        );
        assert_eq!(objects.iter().map(|object| object.size).sum::<u64>(), 6);
        assert!(objects.iter().all(|object| object.modified.is_some()));
    }

    #[test]
    fn sync_lock_excludes_push_and_gc() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let backend = MemoryBackend::new();
        let key = [56_u8; 32];
        let guard = acquire_cloud_lock(&backend).expect("lock");
        assert!(sync_push(&conn, &backend, &key, "device").is_err());
        assert!(garbage_collect(&backend, &key, Duration::ZERO, true).is_err());
        drop(guard);
        assert!(sync_push(&conn, &backend, &key, "device").is_ok());
    }

    #[test]
    fn garbage_collect_removes_orphaned_chunks() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let insert = |text: &str| {
            let records = vec![terminal_record("gc-session", 1, "gc", text)];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: "gc-session",
                    source_path: Path::new("memory://gc-session"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (1, 0, text.len() as u64),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        };
        insert("old payload");
        let backend = MemoryBackend::new();
        let key = [61_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("initial push");
        insert("new payload");
        sync_push(&conn, &backend, &key, "device").expect("replacement push");

        let dry_run = garbage_collect(&backend, &key, Duration::ZERO, true).expect("dry run");
        assert!(dry_run.orphaned > 0);
        assert_eq!(dry_run.deleted, dry_run.orphaned);
        assert_eq!(dry_run.retained, 0);
        let scanned = backend.list("objects/").expect("objects").len();
        assert_eq!(scanned, dry_run.scanned);

        let collected = garbage_collect(&backend, &key, Duration::ZERO, false).expect("collect");
        assert_eq!(collected.deleted, dry_run.deleted);
        assert!(collected.bytes_deleted > 0);
        assert_eq!(
            backend.list("objects/").expect("objects").len(),
            collected.scanned - collected.deleted
        );
        assert!(verify_remote(&backend, &key).is_ok());
    }

    #[test]
    fn catalog_search_spans_multiple_sessions() {
        let mut catalog = Catalog::default();
        catalog.sessions.push(SessionEntry {
            provider: "terminal".into(),
            session_id: "one".into(),
            source_path: "memory://one".into(),
            cwd: None,
            workspace_key: String::new(),
            title: None,
            project: String::new(),
            starred: false,
            started_at: None,
            ended_at: None,
            content_hash: "a".repeat(64),
            usage_events: Vec::new(),
            record_count: 1,
            preview: "alpha marker".into(),
            chunks: Vec::new(),
        });
        catalog.sessions.push(SessionEntry {
            provider: "terminal".into(),
            session_id: "two".into(),
            source_path: "memory://two".into(),
            cwd: None,
            workspace_key: String::new(),
            title: None,
            project: String::new(),
            starred: false,
            started_at: None,
            ended_at: None,
            content_hash: "b".repeat(64),
            usage_events: Vec::new(),
            record_count: 1,
            preview: "beta marker".into(),
            chunks: Vec::new(),
        });
        let matches = cross_session_matches(&catalog, "marker");
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn capability_scope_and_revocation() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        for (session_id, text) in [
            ("session-1", "scoped payload"),
            ("session-2", "other payload"),
        ] {
            let records = vec![terminal_record(session_id, 1, session_id, text)];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id,
                    source_path: Path::new(&format!("memory://{session_id}")),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (0, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        }

        let backend = MemoryBackend::new();
        let library_key = [11_u8; 32];
        let recipient_secret = [12_u8; 32];
        let recipient_public = recipient_public_key(&recipient_secret);
        register_public_key(&backend, "alice", &recipient_public).expect("register");
        let fetched = load_public_key(&backend, "alice").expect("load public");
        assert_eq!(fetched, recipient_public);
        sync_push(&conn, &backend, &library_key, "owner").expect("push");

        let _capability = create_capability(
            &backend,
            &library_key,
            &fetched,
            CapabilityScope::Session("session-1".into()),
            "cap-1",
            None,
        )
        .expect("create capability");
        let stored = read_capability(&backend, "cap-1")
            .expect("read capability")
            .expect("capability exists");
        let payload = unwrap_capability(&stored, &recipient_secret).expect("unwrap");
        assert_eq!(payload.sessions.len(), 1);
        assert_eq!(payload.sessions[0].entry.session_id, "session-1");
        assert_eq!(
            payload.sessions[0].session_key,
            session_key(&library_key, "terminal", "session-1")
        );
        assert!(unwrap_capability(&stored, &[13_u8; 32]).is_err());

        let catalog = read_catalog(&backend, &library_key).expect("catalog");
        let out_of_scope = catalog
            .sessions
            .iter()
            .find(|entry| entry.session_id == "session-2")
            .expect("out of scope session");
        assert!(
            download_session(&backend, &payload.sessions[0].session_key, out_of_scope).is_err(),
            "scoped key must not decrypt another session"
        );

        revoke_capability(&backend, "cap-1").expect("revoke");
        assert!(read_capability(&backend, "cap-1")
            .expect("read revoked")
            .is_none());
    }

    #[test]
    fn reclaim_cache_removes_sessions_outside_scope() {
        let mut conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        for (session_id, text) in [("keep", "keep payload"), ("drop", "drop payload")] {
            let records = vec![terminal_record(session_id, 1, session_id, text)];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id,
                    source_path: Path::new(&format!("memory://{session_id}")),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (0, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        }
        let backend = MemoryBackend::new();
        let key = [5_u8; 32];
        sync_push(&conn, &backend, &key, "device").expect("push");
        let removed = reclaim_cache(
            &mut conn,
            &backend,
            &key,
            &CapabilityScope::Session("keep".into()),
        )
        .expect("reclaim");
        assert_eq!(removed, 1);
        assert!(
            store::load_records_by_key(&conn, "terminal", "keep", BlobMode::Full)
                .expect("load keep")
                .is_some()
        );
        assert!(
            store::load_records_by_key(&conn, "terminal", "drop", BlobMode::Full)
                .expect("load drop")
                .is_none()
        );
    }

    #[test]
    fn identical_chunks_use_session_scoped_object_keys() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        for session_id in ["first", "second"] {
            let records = vec![terminal_record("shared", 1, "shared", "shared payload")];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id,
                    source_path: Path::new(&format!("memory://{session_id}")),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (0, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        }
        let backend = MemoryBackend::new();
        let library_key = [21_u8; 32];
        sync_push(&conn, &backend, &library_key, "device").expect("push");
        let catalog = read_catalog(&backend, &library_key).expect("catalog");
        let first = &catalog.sessions[0];
        let second = &catalog.sessions[1];
        assert_eq!(first.chunks[0].hash, second.chunks[0].hash);

        let first_key = session_key(&library_key, &first.provider, &first.session_id);
        let second_key = session_key(&library_key, &second.provider, &second.session_id);
        let first_object = chunk_key(
            &first.chunks[0].hash,
            &chunk_scope(&first_key, &first.session_id),
        )
        .expect("first object key");
        let second_object = chunk_key(
            &second.chunks[0].hash,
            &chunk_scope(&second_key, &second.session_id),
        )
        .expect("second object key");
        assert_ne!(first_object, second_object);
        assert!(download_session(&backend, &first_key, first).is_ok());
        assert!(download_session(&backend, &second_key, second).is_ok());
        assert!(download_session(&backend, &first_key, second).is_err());
    }

    #[test]
    fn revocation_blocks_retained_payload_fetches() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let records = vec![terminal_record("target", 1, "target", "restricted payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "target",
                source_path: Path::new("memory://target"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
        let backend = MemoryBackend::new();
        let library_key = [31_u8; 32];
        let recipient = [32_u8; 32];
        register_public_key(&backend, "bob", &recipient_public_key(&recipient)).expect("register");
        sync_push(&conn, &backend, &library_key, "owner").expect("push");
        create_capability(
            &backend,
            &library_key,
            &recipient_public_key(&recipient),
            CapabilityScope::Session("target".into()),
            "cap-revoke",
            None,
        )
        .expect("create");
        let capability = read_capability(&backend, "cap-revoke")
            .expect("read")
            .expect("exists");
        let payload = unwrap_capability(&capability, &recipient).expect("unwrap");
        revoke_capability(&backend, "cap-revoke").expect("revoke");

        let empty = Connection::open_in_memory().expect("empty archive");
        init_schema(&empty).expect("schema");
        assert!(
            sync_pull_capability(&empty, &backend, "cap-revoke", &payload).is_err(),
            "revoked capability must stop retained-payload fetches"
        );
    }

    #[test]
    fn ambiguous_session_scope_is_rejected() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        for provider in ["terminal", "codex"] {
            let records = vec![terminal_record("review", 1, "review", "same id")];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider,
                    session_id: "review",
                    source_path: Path::new("memory://review"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (0, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        }
        let backend = MemoryBackend::new();
        let library_key = [41_u8; 32];
        let recipient = [42_u8; 32];
        register_public_key(&backend, "bob", &recipient_public_key(&recipient)).expect("register");
        sync_push(&conn, &backend, &library_key, "owner").expect("push");
        assert!(create_capability(
            &backend,
            &library_key,
            &recipient_public_key(&recipient),
            CapabilityScope::Session("review".into()),
            "cap-ambiguous",
            None,
        )
        .is_err());
    }

    #[test]
    fn offload_keeps_cloud_copy_and_restore_rehydrates_one_session() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        for session_id in ["keep", "offload"] {
            let records = vec![terminal_record(
                session_id,
                1,
                session_id,
                "offload lifecycle payload",
            )];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id,
                    source_path: Path::new(&format!("memory://{session_id}")),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (0, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        }
        conn.execute(
            "INSERT INTO record_embeddings (record_ref, content_hash, vector)
             VALUES ('terminal/offload/1', 'hash', X'00')",
            [],
        )
        .expect("seed embedding");
        let backend = MemoryBackend::new();
        let library_key = [51_u8; 32];
        sync_push(&conn, &backend, &library_key, "device").expect("push");

        let offloaded =
            store::offload_session(&conn, "terminal", "offload").expect("offload local row");
        assert_eq!(offloaded.session_id, "offload");
        let repeated = store::offload_session(&conn, "terminal", "offload")
            .expect("repeated offload returns the tombstone");
        assert_eq!(repeated.offloaded_at, offloaded.offloaded_at);
        assert!(store::session_row_by_key(&conn, "terminal", "offload")
            .expect("read row")
            .is_none());
        assert!(store::is_offloaded(&conn, "terminal", "offload").expect("tombstone"));
        let embeddings: i64 = conn
            .query_row("SELECT COUNT(*) FROM record_embeddings", [], |row| {
                row.get(0)
            })
            .expect("count embeddings");
        assert_eq!(embeddings, 0, "offload removes derived vectors");

        let pulled = sync_pull(&conn, &backend, &library_key).expect("pull");
        assert_eq!(pulled.sessions_added, 0, "tombstone blocks automatic pull");
        assert!(store::session_row_by_key(&conn, "terminal", "offload")
            .expect("read row")
            .is_none());

        let restored = sync_pull_session(&conn, &backend, &library_key, "terminal", "offload")
            .expect("restore one session");
        assert_eq!(restored.sessions_added, 1);
        store::clear_offloaded(&conn, "terminal", "offload").expect("clear tombstone");
        assert!(store::session_row_by_key(&conn, "terminal", "offload")
            .expect("read row")
            .is_some());
        assert!(!store::is_offloaded(&conn, "terminal", "offload").expect("tombstone"));
    }

    fn seed_session_records(
        conn: &Connection,
        provider: &str,
        session_id: &str,
        records: &[WorkRecord],
    ) {
        store::upsert_session(
            conn,
            &SessionUpsert {
                provider,
                session_id,
                source_path: Path::new(&format!("memory://{session_id}")),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 1),
                fingerprint: 1,
                records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }

    fn seed_terminal_session(conn: &Connection, session_id: &str, payload: &str) {
        let records = vec![terminal_record(session_id, 1, session_id, payload)];
        seed_session_records(conn, "terminal", session_id, &records);
    }

    #[test]
    fn verify_remote_session_rejects_missing_chunk() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_terminal_session(&conn, "verified", "remote verification payload");
        let backend = MemoryBackend::new();
        let library_key = [52_u8; 32];
        sync_push(&conn, &backend, &library_key, "device").expect("push");
        verify_remote_session(&conn, &backend, &library_key, "terminal", "verified")
            .expect("uploaded copy verifies");

        let manifest = read_catalog(&backend, &library_key).expect("catalog");
        let entry = manifest
            .sessions
            .iter()
            .find(|entry| entry.session_id == "verified")
            .expect("session entry");
        let session_key = session_key(&library_key, &entry.provider, &entry.session_id);
        let scope_id = chunk_scope(&session_key, &entry.session_id);
        let object_key = chunk_key(&entry.chunks[0].hash, &scope_id).expect("chunk key");
        backend.delete(&object_key).expect("delete remote chunk");

        let error = verify_remote_session(&conn, &backend, &library_key, "terminal", "verified")
            .unwrap_err()
            .to_string();
        assert!(error.contains("missing"), "{error}");
    }

    #[test]
    fn verify_remote_session_rejects_local_changes() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_terminal_session(&conn, "changed", "first payload");
        let backend = MemoryBackend::new();
        let library_key = [53_u8; 32];
        sync_push(&conn, &backend, &library_key, "device").expect("push");
        seed_terminal_session(&conn, "changed", "second payload");

        let error = verify_remote_session(&conn, &backend, &library_key, "terminal", "changed")
            .unwrap_err()
            .to_string();
        assert!(error.contains("local changes"), "{error}");
    }

    #[test]
    fn hosted_bundle_round_trips_and_hides_plaintext() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_terminal_session(&conn, "visible", "hosted unique marker alpha");
        seed_terminal_session(&conn, "hidden", "hosted out-of-scope marker beta");
        let service_secret = [56_u8; 32];
        let service_public = recipient_public_key(&service_secret);
        let selection =
            ShareSelection::from_scope(&conn, &CapabilityScope::Session("visible".into()))
                .expect("normalize scope");
        let bundle = prepare_hosted_share(&selection, &service_public, "cap-hosted", None)
            .expect("prepare hosted bundle");
        let encoded = serde_json::to_vec(&bundle).expect("serialize bundle");
        let text = String::from_utf8_lossy(&encoded);
        assert!(!text.contains("hosted unique marker alpha"));
        assert!(!text.contains("hosted out-of-scope marker beta"));

        let sessions = open_hosted_share(&bundle, &service_secret).expect("open hosted bundle");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].session_id, "visible");
        assert_eq!(sessions[0].records.len(), 1);
    }

    #[test]
    fn scope_and_anchor_selections_produce_the_same_payload() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let alpha: Vec<WorkRecord> = (1..=3)
            .map(|index| {
                terminal_record(
                    "alpha",
                    index,
                    &format!("alpha {index}"),
                    &format!("alpha marker {index}"),
                )
            })
            .collect();
        let beta: Vec<WorkRecord> = (1..=2)
            .map(|index| {
                terminal_record(
                    "beta",
                    index,
                    &format!("beta {index}"),
                    &format!("beta marker {index}"),
                )
            })
            .collect();
        let outside = vec![terminal_record(
            "outside",
            1,
            "outside",
            "outside unselected marker",
        )];
        seed_session_records(&conn, "terminal", "alpha", &alpha);
        seed_session_records(&conn, "terminal", "beta", &beta);
        seed_session_records(&conn, "terminal", "outside", &outside);

        let scope_selection = ShareSelection::from_scope(
            &conn,
            &CapabilityScope::Selection(vec!["terminal/alpha".into(), "terminal/beta".into()]),
        )
        .expect("normalize multi-session scope");
        let anchors: Vec<WorkRef> = alpha
            .iter()
            .chain(&beta)
            .map(|record| record.work_ref.whole())
            .collect();
        let anchor_selection =
            ShareSelection::from_anchors(&conn, &anchors).expect("normalize anchors");

        let service_secret = [68_u8; 32];
        let service_public = recipient_public_key(&service_secret);
        let scope_bundle = prepare_hosted_share(
            &scope_selection,
            &service_public,
            "cap-scope-equivalence",
            None,
        )
        .expect("prepare scope bundle");
        let anchor_bundle = prepare_hosted_share(
            &anchor_selection,
            &service_public,
            "cap-anchor-equivalence",
            None,
        )
        .expect("prepare anchor bundle");

        let scope_view =
            open_hosted_share(&scope_bundle, &service_secret).expect("open scope bundle");
        let anchor_view =
            open_hosted_share(&anchor_bundle, &service_secret).expect("open anchor bundle");
        let snapshot = |sessions: &[SharedSessionView]| {
            sessions
                .iter()
                .map(|session| {
                    (
                        session.session_id.clone(),
                        session.record_count,
                        session
                            .records
                            .iter()
                            .map(|record| (record.work_ref.index(), record.combined_text()))
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(snapshot(&scope_view), snapshot(&anchor_view));
        assert!(scope_view.iter().all(|session| {
            !session
                .records
                .iter()
                .any(|record| record.combined_text().contains("outside unselected marker"))
        }));
        assert_eq!(scope_view.len(), 2);
    }

    #[test]
    fn hosted_selection_keeps_only_selected_records() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let alpha: Vec<WorkRecord> = (1..=3)
            .map(|index| {
                terminal_record(
                    "alpha",
                    index,
                    &format!("alpha {index}"),
                    &format!("alpha marker {index}"),
                )
            })
            .collect();
        let beta: Vec<WorkRecord> = (1..=3)
            .map(|index| {
                terminal_record(
                    "beta",
                    index,
                    &format!("beta {index}"),
                    &format!("beta marker {index}"),
                )
            })
            .collect();
        seed_session_records(&conn, "terminal", "alpha", &alpha);
        seed_session_records(&conn, "terminal", "beta", &beta);

        let service_secret = [64_u8; 32];
        let selection = ShareSelection::from_anchors(
            &conn,
            &[
                alpha[1].work_ref.whole(),
                beta[0].work_ref.whole(),
                beta[2].work_ref.whole(),
            ],
        )
        .expect("normalize anchors");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-selection",
            None,
        )
        .expect("prepare selection bundle");
        let encoded = serde_json::to_string(&bundle).expect("serialize bundle");
        for marker in ["alpha marker 1", "alpha marker 3", "beta marker 2"] {
            assert!(!encoded.contains(marker), "unselected {marker} leaked");
        }

        let sessions = open_hosted_share(&bundle, &service_secret).expect("open selection bundle");
        assert_eq!(sessions.len(), 2);
        let alpha_view = sessions
            .iter()
            .find(|session| session.session_id == "alpha")
            .expect("alpha session");
        assert_eq!(alpha_view.record_count, 1);
        assert_eq!(
            alpha_view
                .records
                .iter()
                .map(|record| record.work_ref.index())
                .collect::<Vec<_>>(),
            vec![2]
        );
        assert!(alpha_view.records[0]
            .combined_text()
            .contains("alpha marker 2"));

        let beta_view = sessions
            .iter()
            .find(|session| session.session_id == "beta")
            .expect("beta session");
        assert_eq!(beta_view.record_count, 2);
        assert_eq!(
            beta_view
                .records
                .iter()
                .map(|record| record.work_ref.index())
                .collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert!(beta_view
            .records
            .iter()
            .all(|record| !record.combined_text().contains("beta marker 2")));
        assert!(beta_view
            .records
            .iter()
            .any(|record| record.combined_text().contains("beta marker 1")));
        assert!(beta_view
            .records
            .iter()
            .any(|record| record.combined_text().contains("beta marker 3")));
    }

    #[test]
    fn hosted_selection_keeps_only_selected_parts() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let mut record = terminal_record("parted", 1, "parted", "first part marker");
        record.parts.push(message_part(
            2,
            MessageRole::Assistant,
            "second part marker",
        ));
        seed_session_records(&conn, "terminal", "parted", &[record.clone()]);

        let service_secret = [65_u8; 32];
        let selection = ShareSelection::from_anchors(&conn, &[record.work_ref.with_part(2)])
            .expect("normalize anchors");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-selection-parts",
            None,
        )
        .expect("prepare part selection bundle");
        let sessions = open_hosted_share(&bundle, &service_secret).expect("open part bundle");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].record_count, 1);
        assert_eq!(sessions[0].records.len(), 1);
        let parts = &sessions[0].records[0].parts;
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].seq, 2);
        assert!(parts[0].text().contains("second part marker"));
        assert!(!sessions[0].records[0]
            .combined_text()
            .contains("first part marker"));
    }

    #[test]
    fn hosted_bundle_resolves_display_id_against_source_path() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        let session_path = "C:/grok/sessions/01a24017-a063-7bd1-8222-b6ced89e8137";
        let records = vec![terminal_record(
            "01a24017",
            1,
            "short id session",
            "hosted path lookup payload",
        )];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "grok",
                session_id: session_path,
                source_path: Path::new(session_path),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 1),
                fingerprint: 1,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");

        let service_secret = [59_u8; 32];
        let selection =
            ShareSelection::from_scope(&conn, &CapabilityScope::Session("01a24017".into()))
                .expect("normalize scope");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-hosted-prefix",
            None,
        )
        .expect("prepare hosted bundle");
        let sessions = open_hosted_share(&bundle, &service_secret).expect("open hosted bundle");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].session_id, session_path);
        assert_eq!(sessions[0].records.len(), 1);
    }

    #[test]
    fn hosted_bundle_keeps_identical_chunks_per_session() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        seed_terminal_session(&conn, "first", "identical hosted payload");
        seed_terminal_session(&conn, "second", "identical hosted payload");
        let service_secret = [57_u8; 32];
        let selection =
            ShareSelection::from_scope(&conn, &CapabilityScope::All).expect("normalize scope");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-hosted-all",
            None,
        )
        .expect("prepare all bundle");
        let sessions = open_hosted_share(&bundle, &service_secret).expect("open all bundle");
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().all(|session| session.records.len() == 1));
    }

    #[test]
    fn hosted_bundle_keeps_identical_chunks_across_providers() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        for provider in ["alpha", "beta"] {
            let records = vec![terminal_record(
                "shared",
                1,
                "shared",
                "identical hosted payload",
            )];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider,
                    session_id: "shared",
                    source_path: Path::new("memory://shared"),
                    cwd: None,
                    workspace_key: "",
                    title: None,
                    stamp: (0, 0, 1),
                    fingerprint: 1,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("insert session");
        }
        let service_secret = [58_u8; 32];
        let selection =
            ShareSelection::from_scope(&conn, &CapabilityScope::All).expect("normalize scope");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-hosted-providers",
            None,
        )
        .expect("prepare all bundle");
        let sessions = open_hosted_share(&bundle, &service_secret).expect("open all bundle");
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().all(|session| session.records.len() == 1));
    }
}
