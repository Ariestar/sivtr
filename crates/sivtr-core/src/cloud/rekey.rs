//! Library key rotation with full preflight validation, staged writes,
//! exclusive conflict checks, and resumable commit/rollback.
//!
//! A rotation rewrites every library-key encrypted object under the new key:
//! the catalog, session chunks and attachments, published version history,
//! frozen replicas (`replica/v1/`), metadata snapshots
//! (`replica/metadata/v1/`), and organization sync documents
//! (`replica/org/v1/`). Capability pins and active share capabilities are
//! refused because they embed old-key derived session keys; revoke them first.
//! Unknown objects and backends that cannot demonstrate exclusive conditional
//! writes, consistent listing, readback, and deletes are refused.
//!
//! The rotation holds the cloud lock and moves through explicit phases:
//!
//! 1. **Preflight** (read-only): classify every remote object, decrypt and
//!    verify every catalog entry, chunk, attachment, version, replica,
//!    snapshot, and organization document under the old key, and hash every
//!    source object.
//! 2. **Prepare**: write new-scope chunks and new-key ciphertexts under the
//!    private `_sivtr/rekey/<id>/` staging prefix, then verify the staged
//!    catalog/versions/replicas/snapshots/organization documents with the new
//!    key. Nothing the old key reads is modified yet. The source objects are
//!    re-checked against the preflight hashes so concurrent changes abort.
//! 3. **Commit**: publish staged objects to their final names, remove
//!    old-key replica/snapshot/organization object names, and write the new
//!    catalog last. Any error rolls back to the old key using the still
//!    intact old-scope chunks and the new-key ciphertexts.
//! 4. **Cleanup**: remove the staging prefix and journal. The journal never
//!    contains key material, only opaque object keys and hashes.
//!
//! A crash during commit leaves a `committing` journal whose staged objects
//! let [`recover_rekey`] finish the rotation under the new key. A crash during
//! preparation leaves the old key fully readable; recovery discards staging.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};

use super::*;
use crate::studio::replica;
use crate::studio::replica::{org as replica_org, snapshot as replica_snapshot};

const REKEY_JOURNAL_KEY: &str = "_sivtr/rekey/journal.json";
const REKEY_PREFIX: &str = "_sivtr/rekey/";
const REKEY_PROBE_PREFIX: &str = "_sivtr/rekey-probe-";
const REKEY_FORMAT: &str = "sivtr.rekey-journal";
const REKEY_JOURNAL_VERSION: u32 = 1;
const PHASE_PREPARING: &str = "preparing";
const PHASE_COMMITTING: &str = "committing";
const PHASE_COMMITTED: &str = "committed";
const PHASE_ROLLING_BACK: &str = "rolling_back";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RekeyReport {
    pub sessions: usize,
    pub chunks_uploaded: usize,
    pub chunks_reused: usize,
    pub bytes_uploaded: u64,
    pub generation: u64,
    #[serde(default)]
    pub versions: usize,
    #[serde(default)]
    pub replicas: usize,
    #[serde(default)]
    pub snapshots: usize,
    #[serde(default)]
    pub org_documents: usize,
}

/// Full verification result for one library key. Installation of a rotated
/// key must require this check, not just a readable catalog.
#[derive(Debug, Clone, Serialize)]
pub struct LibraryVerification {
    pub generation: u64,
    pub sessions: usize,
    pub versions: usize,
    pub replicas: usize,
    pub snapshots: usize,
    pub org_documents: usize,
}

#[derive(Debug)]
pub struct RekeyOutcome {
    pub report: RekeyReport,
    /// Previous encrypted catalog, for rollback if the caller cannot install
    /// the new key file.
    pub previous_catalog: Option<Vec<u8>>,
    /// True when a prior interrupted rotation was completed by this call.
    pub recovered: bool,
}

/// Result of checking for an interrupted rotation.
#[derive(Debug)]
pub enum RekeyRecovery {
    /// No pending rotation journal exists.
    None,
    /// An uncommitted preparation was discarded; the old key still reads the
    /// library and the caller may start a fresh rotation.
    Discarded,
    /// A committed or committing rotation was completed under the new key.
    Completed(RekeyOutcome),
    /// An interrupted rollback was completed; `old_key` decrypts the library
    /// again and the new key must not be installed.
    RolledBack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RekeyJournal {
    format: String,
    version: u32,
    rotation_id: String,
    phase: String,
    #[serde(default)]
    staged_catalog: Option<String>,
    #[serde(default)]
    previous_catalog_backup: Option<String>,
    #[serde(default)]
    previous_catalog_present: bool,
    #[serde(default)]
    version_objects: Vec<JournalVersion>,
    #[serde(default)]
    replica_objects: Vec<JournalMove>,
    #[serde(default)]
    snapshot_objects: Vec<JournalMove>,
    #[serde(default)]
    org_objects: Vec<JournalMove>,
    #[serde(default)]
    report: Option<RekeyReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalVersion {
    object_key: String,
    staged_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalMove {
    staged_key: String,
    final_key: String,
    old_key: String,
}

impl RekeyJournal {
    fn new_preparing(rotation_id: &str) -> Self {
        Self {
            format: REKEY_FORMAT.to_string(),
            version: REKEY_JOURNAL_VERSION,
            rotation_id: rotation_id.to_string(),
            phase: PHASE_PREPARING.to_string(),
            staged_catalog: None,
            previous_catalog_backup: None,
            previous_catalog_present: false,
            version_objects: Vec::new(),
            replica_objects: Vec::new(),
            snapshot_objects: Vec::new(),
            org_objects: Vec::new(),
            report: None,
        }
    }

    fn new_rolling_back(rotation_id: &str, had_catalog: bool) -> Self {
        let mut journal = Self::new_preparing(rotation_id);
        journal.phase = PHASE_ROLLING_BACK.to_string();
        journal.previous_catalog_present = had_catalog;
        journal
    }

    fn moves(&self) -> impl Iterator<Item = &JournalMove> {
        self.replica_objects
            .iter()
            .chain(self.snapshot_objects.iter())
            .chain(self.org_objects.iter())
    }
}

#[derive(Debug, Clone)]
struct ReplicaSource {
    object_key: String,
    id: String,
    revision: String,
}

struct SourceState {
    catalog_bytes: Option<Vec<u8>>,
    catalog: Catalog,
    /// Every source object key and SHA-256 of its raw ciphertext.
    entries: BTreeMap<String, String>,
    version_keys: Vec<String>,
    replicas: Vec<ReplicaSource>,
    snapshot_keys: Vec<String>,
    org_keys: Vec<String>,
    /// Chunk scopes that belong to the new key for sessions in this library.
    new_scopes: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceKind {
    Lock,
    Catalog,
    Chunk,
    Version,
    Replica,
    Snapshot,
    Org,
    Peer,
}

fn is_lower_hex(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_safe_rotation_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn stage_key(rotation_id: &str, final_key: &str) -> String {
    format!(
        "{REKEY_PREFIX}{rotation_id}/staged/{}.enc",
        sha256_hex(final_key.as_bytes())
    )
}

fn backup_key(rotation_id: &str) -> String {
    format!("{REKEY_PREFIX}{rotation_id}/catalog.previous")
}

fn validate_chunk_object_key(key: &str) -> Result<()> {
    let parts: Vec<&str> = key.split('/').collect();
    ensure!(
        parts.len() == 4 && parts[0] == "objects",
        "invalid cloud chunk object key `{key}`"
    );
    let scope = parts[1];
    let prefix = parts[2];
    let hash = parts[3];
    ensure!(
        scope.len() == 16 && is_lower_hex(scope),
        "invalid cloud chunk object scope in `{key}`"
    );
    ensure!(
        versions::validate_content_hash(hash).is_ok(),
        "invalid cloud chunk object hash in `{key}`"
    );
    ensure!(
        prefix == &hash[..2],
        "cloud chunk object `{key}` has a mismatched prefix"
    );
    Ok(())
}

fn classify_object(key: &str) -> Result<SourceKind> {
    if key == super::lock::LOCK_KEY {
        return Ok(SourceKind::Lock);
    }
    if key == super::catalog::CATALOG_KEY {
        return Ok(SourceKind::Catalog);
    }
    if key.starts_with("caps/") || key.starts_with("pins/") {
        bail!(
            "active share capabilities or pins exist under `caps/` or `pins/`; revoke shares \
             before rotating the library key, or keep the current key"
        );
    }
    if key.starts_with(replica::PREFIX) {
        replica::parse_object_id(key)?;
        return Ok(SourceKind::Replica);
    }
    if key.starts_with(replica::SNAPSHOT_PREFIX) {
        replica_snapshot::parse_snapshot_object_key(key)?;
        return Ok(SourceKind::Snapshot);
    }
    if key.starts_with(replica::ORG_PREFIX) {
        replica_org::parse_org_object_key(key)?;
        return Ok(SourceKind::Org);
    }
    if key.starts_with(versions::VERSION_PREFIX) {
        versions::parse_version_key(key)?;
        return Ok(SourceKind::Version);
    }
    if key.starts_with("objects/") {
        validate_chunk_object_key(key)?;
        return Ok(SourceKind::Chunk);
    }
    if let Some(name) = key.strip_prefix("peers/") {
        ensure!(
            !name.is_empty()
                && !name.contains('/')
                && name.ends_with(".pub")
                && name.len() > ".pub".len(),
            "invalid peer key object `{key}`"
        );
        return Ok(SourceKind::Peer);
    }
    bail!("unknown cloud object `{key}`; refusing to rotate the library key")
}

fn validate_move_key(key: &str) -> Result<()> {
    if key.starts_with(replica::PREFIX) {
        replica::parse_object_id(key)?;
    } else if key.starts_with(replica::SNAPSHOT_PREFIX) {
        replica_snapshot::parse_snapshot_object_key(key)?;
    } else if key.starts_with(replica::ORG_PREFIX) {
        replica_org::parse_org_object_key(key)?;
    } else {
        bail!("invalid rekey journal object key `{key}`");
    }
    Ok(())
}

fn parse_catalog_bytes(bytes: &[u8], key: &[u8; 32]) -> Result<Catalog> {
    let plaintext = decrypt(bytes, key, &manifest_aad())?;
    let json =
        decompress(&plaintext, ChunkCodec::Zstd).context("Failed to decompress cloud catalog")?;
    let manifest: Catalog =
        serde_json::from_slice(&json).context("Failed to parse cloud catalog")?;
    ensure!(
        manifest.schema_version == SCHEMA_VERSION,
        "unsupported cloud catalog schema version {}",
        manifest.schema_version
    );
    Ok(manifest)
}

pub(crate) fn decode_version_object_checked(
    bytes: &[u8],
    key: &[u8; 32],
    canonical_id: &str,
    content_hash: &str,
    label: &str,
) -> Result<(VersionManifest, Vec<u8>)> {
    let compressed = decrypt(
        bytes,
        key,
        &versions::version_aad(canonical_id, content_hash),
    )
    .with_context(|| format!("failed to decrypt cloud version `{label}`"))?;
    let json = decompress(&compressed, ChunkCodec::Zstd)
        .with_context(|| format!("failed to decompress cloud version `{label}`"))?;
    let manifest: VersionManifest = serde_json::from_slice(&json)
        .with_context(|| format!("failed to parse cloud version `{label}`"))?;
    versions::validate_manifest(&manifest, canonical_id, content_hash)?;
    Ok((manifest, compressed))
}

/// Decrypt and verify every chunk/attachment of one entry and return the
/// canonical JSONL and stored attachments.
fn load_entry_payload(
    backend: &dyn CloudBackend,
    session_key: &[u8; 32],
    entry: &SessionEntry,
) -> Result<(Vec<u8>, Vec<crate::archive::session_log::StoredAttachment>)> {
    let scope = chunk_scope(session_key, &entry.session_id);
    let mut jsonl = Vec::new();
    for chunk in &entry.chunks {
        let object_key = chunk_key(&chunk.hash, &scope)?;
        let envelope = backend
            .get(&object_key)?
            .with_context(|| format!("cloud chunk {} is missing", chunk.hash))?;
        let bytes = decode_chunk(
            &envelope,
            session_key,
            &entry.session_id,
            &chunk.hash,
            ChunkCodec::Zstd,
        )?;
        ensure!(
            chunk.bytes == bytes.len() as u64,
            "cloud chunk {} length mismatch",
            chunk.hash
        );
        jsonl.extend_from_slice(&bytes);
    }
    let usage_json =
        serde_json::to_vec(&entry.usage_events).context("failed to serialize usage events")?;
    let mut attachments = Vec::with_capacity(entry.attachments.len());
    for attachment in &entry.attachments {
        attachments.push(decode_attachment_payload(
            session_key,
            &entry.session_id,
            attachment,
            ChunkCodec::Zstd,
            |hash| {
                let object_key = chunk_key(hash, &scope)?;
                backend.get(&object_key)
            },
        )?);
    }
    ensure!(
        session_hash_with(&jsonl, &usage_json, &attachment_manifest_for_entry(entry)?,)
            == entry.content_hash,
        "cloud session {}/{} content hash mismatch",
        entry.provider,
        entry.session_id
    );
    Ok((jsonl, attachments))
}

fn preflight_sources(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
) -> Result<SourceState> {
    let mut new_scopes = BTreeSet::new();
    let mut objects = backend.list("")?;
    objects.sort_by(|left, right| left.key.cmp(&right.key));
    let mut entries = BTreeMap::new();
    let mut catalog_bytes = None;
    let mut version_keys = Vec::new();
    let mut replicas = Vec::new();
    let mut snapshot_keys = Vec::new();
    let mut org_keys = Vec::new();
    let mut org_instances = BTreeSet::new();

    for object in &objects {
        let kind = classify_object(&object.key)?;
        if kind == SourceKind::Lock {
            continue;
        }
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!("cloud object `{}` disappeared during preflight", object.key)
        })?;
        ensure!(
            object.size == bytes.len() as u64,
            "cloud object `{}` size does not match its content",
            object.key
        );
        let digest = sha256_hex(&bytes);
        entries.insert(object.key.clone(), digest);
        match kind {
            SourceKind::Lock => unreachable!("lock objects are skipped"),
            SourceKind::Catalog => catalog_bytes = Some(bytes),
            SourceKind::Chunk | SourceKind::Peer => {}
            SourceKind::Version => {
                let (canonical_id, content_hash) = versions::parse_version_key(&object.key)?;
                let (manifest, _compressed) = decode_version_object_checked(
                    &bytes,
                    old_key,
                    canonical_id,
                    content_hash,
                    &object.key,
                )?;
                let entry_key = session_key(
                    old_key,
                    &manifest.entry.provider,
                    &manifest.entry.session_id,
                );
                load_entry_payload(backend, &entry_key, &manifest.entry).with_context(|| {
                    format!("cloud version `{}` failed integrity validation", object.key)
                })?;
                let new_entry_key = session_key(
                    new_key,
                    &manifest.entry.provider,
                    &manifest.entry.session_id,
                );
                new_scopes.insert(chunk_scope(&new_entry_key, &manifest.entry.session_id));
                version_keys.push(object.key.clone());
            }
            SourceKind::Replica => {
                let id = replica::parse_object_id(&object.key)?;
                let (_plaintext, revision) =
                    replica::decrypt_replica_plaintext(old_key, id, &bytes).with_context(|| {
                        format!("replica object `{}` failed validation", object.key)
                    })?;
                let derived = format!(
                    "{}{}.enc",
                    replica::PREFIX,
                    replica::replica_object_id(old_key, &revision)
                );
                ensure!(
                    derived == object.key,
                    "replica object `{}` id does not match its revision",
                    object.key
                );
                replicas.push(ReplicaSource {
                    object_key: object.key.clone(),
                    id: id.to_string(),
                    revision,
                });
            }
            SourceKind::Snapshot => {
                replica_snapshot::decrypt_snapshot_bytes(old_key, &object.key, &bytes)
                    .with_context(|| {
                        format!("metadata snapshot `{}` failed validation", object.key)
                    })?;
                snapshot_keys.push(object.key.clone());
            }
            SourceKind::Org => {
                let (instance, _plaintext) =
                    replica_org::decrypt_org_document(old_key, &object.key, &bytes).with_context(
                        || {
                            format!(
                                "organization sync object `{}` failed validation",
                                object.key
                            )
                        },
                    )?;
                ensure!(
                    org_instances.insert(instance.clone()),
                    "organization sync contains duplicate instance `{instance}`"
                );
                org_keys.push(object.key.clone());
            }
        }
    }

    let catalog = match &catalog_bytes {
        Some(bytes) => parse_catalog_bytes(bytes, old_key)?,
        None => Catalog::default(),
    };
    for entry in &catalog.sessions {
        let canonical_id = crate::record::global_session_id_for(&entry.provider, &entry.session_id);
        ensure!(
            versions::validate_canonical_id(&canonical_id).is_ok(),
            "catalog entry {}/{} has an invalid canonical id",
            entry.provider,
            entry.session_id
        );
        let entry_key = session_key(old_key, &entry.provider, &entry.session_id);
        load_entry_payload(backend, &entry_key, entry).with_context(|| {
            format!(
                "cloud session {}/{} failed integrity validation",
                entry.provider, entry.session_id
            )
        })?;
        let new_entry_key = session_key(new_key, &entry.provider, &entry.session_id);
        new_scopes.insert(chunk_scope(&new_entry_key, &entry.session_id));
    }

    Ok(SourceState {
        catalog_bytes,
        catalog,
        entries,
        version_keys,
        replicas,
        snapshot_keys,
        org_keys,
        new_scopes,
    })
}

fn verify_rekey_backend(backend: &dyn CloudBackend) -> Result<()> {
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).context("OS random source unavailable")?;
    let suffix: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let key = format!("{REKEY_PROBE_PREFIX}{suffix}");
    let first = b"sivtr rekey probe one";
    let second = b"sivtr rekey probe two";
    let result = (|| -> Result<()> {
        ensure!(backend.get(&key)?.is_none(), "probe object already exists");
        backend.put(&key, first)?;
        ensure!(
            backend.get(&key)?.as_deref() == Some(first.as_slice()),
            "write/read probe returned different bytes"
        );
        let listed = backend.list("_sivtr")?;
        ensure!(
            listed.iter().any(|object| {
                object.key == key
                    && object.key.starts_with(REKEY_PROBE_PREFIX)
                    && object.size == first.len() as u64
            }),
            "list probe did not return the written object"
        );
        ensure!(
            !backend.put_if_absent(&key, second)?,
            "put_if_absent did not reject an existing object"
        );
        ensure!(
            backend.get(&key)?.as_deref() == Some(first.as_slice()),
            "put_if_absent overwrote an existing object"
        );
        backend.put(&key, second)?;
        ensure!(
            backend.get(&key)?.as_deref() == Some(second.as_slice()),
            "overwrite probe failed"
        );
        backend.delete(&key)?;
        ensure!(
            backend.get(&key)?.is_none(),
            "delete probe left the object readable"
        );
        ensure!(
            backend
                .list("_sivtr")?
                .iter()
                .all(|object| object.key != key),
            "delete probe left the object listed"
        );
        Ok(())
    })();
    if result.is_err() {
        let _ = backend.delete(&key);
    }
    result.context(
        "cloud backend does not satisfy key rotation requirements (exclusive put_if_absent, \
         overwrite, readback, listing, and delete must all work)",
    )
}

fn read_journal(backend: &dyn CloudBackend) -> Result<Option<RekeyJournal>> {
    let Some(bytes) = backend.get(REKEY_JOURNAL_KEY)? else {
        return Ok(None);
    };
    let journal: RekeyJournal =
        serde_json::from_slice(&bytes).context("pending rekey journal is invalid")?;
    validate_journal(&journal)?;
    Ok(Some(journal))
}

fn validate_journal(journal: &RekeyJournal) -> Result<()> {
    ensure!(
        journal.format == REKEY_FORMAT && journal.version == REKEY_JOURNAL_VERSION,
        "pending rekey journal has an unsupported format"
    );
    ensure!(
        is_safe_rotation_id(&journal.rotation_id),
        "pending rekey journal has an invalid rotation id"
    );
    ensure!(
        matches!(
            journal.phase.as_str(),
            PHASE_PREPARING | PHASE_COMMITTING | PHASE_COMMITTED | PHASE_ROLLING_BACK
        ),
        "pending rekey journal has an unknown phase"
    );
    if let Some(staged) = &journal.staged_catalog {
        ensure!(
            staged == &stage_key(&journal.rotation_id, super::catalog::CATALOG_KEY),
            "pending rekey journal has an invalid staged catalog path"
        );
    }
    if let Some(backup) = &journal.previous_catalog_backup {
        ensure!(
            backup == &backup_key(&journal.rotation_id),
            "pending rekey journal has an invalid catalog backup path"
        );
    }
    let mut targets = BTreeSet::new();
    for version in &journal.version_objects {
        versions::parse_version_key(&version.object_key)?;
        ensure!(
            version.staged_key == stage_key(&journal.rotation_id, &version.object_key),
            "pending rekey journal has an invalid version staging path"
        );
        ensure!(
            targets.insert(version.object_key.clone()),
            "pending rekey journal repeats a version target"
        );
    }
    for movement in journal.moves() {
        validate_move_key(&movement.final_key)?;
        validate_move_key(&movement.old_key)?;
        ensure!(
            movement.final_key != movement.old_key,
            "pending rekey journal has an unchanged object mapping"
        );
        ensure!(
            movement.staged_key == stage_key(&journal.rotation_id, &movement.final_key),
            "pending rekey journal has an invalid object staging path"
        );
        ensure!(
            targets.insert(movement.final_key.clone()),
            "pending rekey journal repeats an object target"
        );
    }
    if matches!(journal.phase.as_str(), PHASE_COMMITTING | PHASE_COMMITTED) {
        ensure!(
            journal.staged_catalog.is_some(),
            "pending rekey journal has no staged catalog"
        );
    }
    if journal.previous_catalog_present {
        ensure!(
            journal.previous_catalog_backup.is_some(),
            "pending rekey journal marks a previous catalog without a backup path"
        );
    }
    Ok(())
}

fn write_journal(backend: &dyn CloudBackend, journal: &RekeyJournal) -> Result<()> {
    let bytes = serde_json::to_vec(journal).context("failed to serialize the rekey journal")?;
    backend
        .put(REKEY_JOURNAL_KEY, &bytes)
        .context("failed to write the rekey journal")
}

fn cleanup_rekey_prefix(backend: &dyn CloudBackend) -> Result<()> {
    let mut objects = backend.list(REKEY_PREFIX)?;
    objects.sort_by_key(|object| object.key == REKEY_JOURNAL_KEY);
    for object in objects {
        backend
            .delete(&object.key)
            .with_context(|| format!("failed to delete rekey staging object `{}`", object.key))?;
    }
    ensure!(
        backend.list(REKEY_PREFIX)?.is_empty(),
        "rekey staging objects remain after cleanup"
    );
    Ok(())
}

/// True when a rotation was interrupted and a recovery journal is present.
pub fn pending_rekey(backend: &dyn CloudBackend) -> Result<bool> {
    Ok(backend.get(REKEY_JOURNAL_KEY)?.is_some())
}

fn verify_staged_journal(
    backend: &dyn CloudBackend,
    new_key: &[u8; 32],
    journal: &RekeyJournal,
) -> Result<()> {
    let staged_catalog = journal
        .staged_catalog
        .as_deref()
        .context("pending rekey journal has no staged catalog")?;
    let catalog_bytes = backend
        .get(staged_catalog)?
        .context("staged rekey catalog is missing")?;
    let catalog = parse_catalog_bytes(&catalog_bytes, new_key)
        .context("staged rekey catalog failed validation under the new key")?;
    ensure!(
        catalog.generation > 0,
        "staged rekey catalog has generation zero"
    );
    for entry in &catalog.sessions {
        let entry_key = session_key(new_key, &entry.provider, &entry.session_id);
        load_entry_payload(backend, &entry_key, entry).with_context(|| {
            format!(
                "staged catalog session {}/{} failed validation",
                entry.provider, entry.session_id
            )
        })?;
    }
    for version in &journal.version_objects {
        let (canonical_id, content_hash) = versions::parse_version_key(&version.object_key)?;
        let bytes = backend
            .get(&version.staged_key)?
            .with_context(|| format!("staged version `{}` is missing", version.staged_key))?;
        let (manifest, _compressed) = decode_version_object_checked(
            &bytes,
            new_key,
            canonical_id,
            content_hash,
            &version.object_key,
        )
        .with_context(|| format!("staged version `{}` failed validation", version.object_key))?;
        let entry_key = session_key(
            new_key,
            &manifest.entry.provider,
            &manifest.entry.session_id,
        );
        load_entry_payload(backend, &entry_key, &manifest.entry).with_context(|| {
            format!(
                "staged version `{}` failed payload validation",
                version.object_key
            )
        })?;
    }
    for movement in &journal.replica_objects {
        let id = replica::parse_object_id(&movement.final_key)?;
        let bytes = backend
            .get(&movement.staged_key)?
            .with_context(|| format!("staged replica `{}` is missing", movement.staged_key))?;
        let (_plaintext, revision) = replica::decrypt_replica_plaintext(new_key, id, &bytes)
            .with_context(|| {
                format!("staged replica `{}` failed validation", movement.final_key)
            })?;
        ensure!(
            format!(
                "{}{}.enc",
                replica::PREFIX,
                replica::replica_object_id(new_key, &revision)
            ) == movement.final_key,
            "staged replica `{}` does not match its revision under the new key",
            movement.final_key
        );
    }
    for movement in &journal.snapshot_objects {
        let bytes = backend
            .get(&movement.staged_key)?
            .with_context(|| format!("staged snapshot `{}` is missing", movement.staged_key))?;
        let plaintext =
            replica_snapshot::decrypt_snapshot_bytes(new_key, &movement.final_key, &bytes)
                .with_context(|| {
                    format!("staged snapshot `{}` failed validation", movement.final_key)
                })?;
        ensure!(
            format!(
                "{}{}.enc",
                replica::SNAPSHOT_PREFIX,
                replica_snapshot::object_id_for(new_key, &plaintext)
            ) == movement.final_key,
            "staged snapshot `{}` does not match the new key",
            movement.final_key
        );
    }
    for movement in &journal.org_objects {
        let bytes = backend.get(&movement.staged_key)?.with_context(|| {
            format!(
                "staged organization sync `{}` is missing",
                movement.staged_key
            )
        })?;
        replica_org::decrypt_org_document(new_key, &movement.final_key, &bytes).with_context(
            || {
                format!(
                    "staged organization sync `{}` failed validation",
                    movement.final_key
                )
            },
        )?;
    }
    Ok(())
}

fn chunk_scope_from_key(key: &str) -> Option<&str> {
    let mut parts = key.split('/');
    if parts.next()? != "objects" {
        return None;
    }
    let scope = parts.next()?;
    parts.next()?;
    parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some(scope)
}

fn check_source_unchanged(
    backend: &dyn CloudBackend,
    state: &SourceState,
    new_scopes: &BTreeSet<String>,
) -> Result<()> {
    let mut objects = backend.list("")?;
    objects.sort_by(|left, right| left.key.cmp(&right.key));
    let mut seen = BTreeSet::new();
    for object in objects {
        if object.key == super::lock::LOCK_KEY || object.key.starts_with(REKEY_PREFIX) {
            continue;
        }
        let Some(expected) = state.entries.get(&object.key) else {
            if let Some(scope) = chunk_scope_from_key(&object.key) {
                if new_scopes.contains(scope) {
                    continue;
                }
            }
            bail!(
                "cloud object `{}` appeared during rekey; no changes were applied, run rekey again",
                object.key
            );
        };
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("cloud object `{}` disappeared during rekey", object.key))?;
        ensure!(
            &sha256_hex(&bytes) == expected,
            "cloud object `{}` changed during rekey; no changes were applied, run rekey again",
            object.key
        );
        seen.insert(object.key);
    }
    ensure!(
        seen.len() == state.entries.len(),
        "cloud objects disappeared during rekey; no changes were applied, run rekey again"
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn prepare_rekey(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
    state: &SourceState,
) -> Result<(RekeyJournal, RekeyReport)> {
    let rotation_id = uuid::Uuid::now_v7().to_string();
    let mut journal = RekeyJournal::new_preparing(&rotation_id);
    write_journal(backend, &journal)?;
    if let Some(bytes) = &state.catalog_bytes {
        let key = backup_key(&rotation_id);
        backend.put(&key, bytes)?;
        journal.previous_catalog_backup = Some(key);
        journal.previous_catalog_present = true;
    }

    let mut chunks_uploaded = 0usize;
    let mut chunks_reused = 0usize;
    let mut bytes_uploaded = 0u64;
    let mut new_entries = Vec::with_capacity(state.catalog.sessions.len());
    for entry in &state.catalog.sessions {
        let old_session = session_key(old_key, &entry.provider, &entry.session_id);
        let new_session = session_key(new_key, &entry.provider, &entry.session_id);
        let (jsonl, stored) = load_entry_payload(backend, &old_session, entry)?;
        let new_chunks = super::sync::upload_chunks(
            backend,
            &new_session,
            &entry.session_id,
            &jsonl,
            &mut chunks_uploaded,
            &mut chunks_reused,
            &mut bytes_uploaded,
        )?;
        let new_attachments = if entry.attachments.is_empty() {
            ensure!(
                stored.is_empty(),
                "cloud session {}/{} attachment manifest is inconsistent",
                entry.provider,
                entry.session_id
            );
            Vec::new()
        } else {
            super::sync::upload_attachments(
                backend,
                &new_session,
                &entry.session_id,
                &stored,
                &mut chunks_uploaded,
                &mut chunks_reused,
                &mut bytes_uploaded,
            )?
        };
        let mut new_entry = entry.clone();
        new_entry.chunks = new_chunks;
        new_entry.attachments = new_attachments;
        let usage_json = serde_json::to_vec(&new_entry.usage_events)
            .context("failed to serialize usage events")?;
        ensure!(
            session_hash_with(
                &jsonl,
                &usage_json,
                &attachment_manifest_for_entry(&new_entry)?,
            ) == entry.content_hash,
            "cloud session {}/{} content hash changed during rekey",
            entry.provider,
            entry.session_id
        );
        new_entries.push(new_entry);
    }

    let mut journal_versions = Vec::with_capacity(state.version_keys.len());
    for object_key in &state.version_keys {
        let (canonical_id, content_hash) = versions::parse_version_key(object_key)?;
        let bytes = backend
            .get(object_key)?
            .with_context(|| format!("cloud version `{object_key}` disappeared during rekey"))?;
        let expected = state
            .entries
            .get(object_key)
            .context("cloud version disappeared from the source snapshot")?;
        ensure!(
            &sha256_hex(&bytes) == expected,
            "cloud version `{object_key}` changed during rekey"
        );
        let (manifest, compressed) =
            decode_version_object_checked(&bytes, old_key, canonical_id, content_hash, object_key)?;
        let entry = &manifest.entry;
        let old_session = session_key(old_key, &entry.provider, &entry.session_id);
        let new_session = session_key(new_key, &entry.provider, &entry.session_id);
        let (jsonl, stored) = load_entry_payload(backend, &old_session, entry)?;
        let new_chunks = super::sync::upload_chunks(
            backend,
            &new_session,
            &entry.session_id,
            &jsonl,
            &mut chunks_uploaded,
            &mut chunks_reused,
            &mut bytes_uploaded,
        )?;
        ensure!(
            new_chunks == entry.chunks,
            "version `{object_key}` chunk layout changed during rekey"
        );
        let new_attachments = if entry.attachments.is_empty() {
            ensure!(
                stored.is_empty(),
                "version `{object_key}` attachment manifest is inconsistent"
            );
            Vec::new()
        } else {
            super::sync::upload_attachments(
                backend,
                &new_session,
                &entry.session_id,
                &stored,
                &mut chunks_uploaded,
                &mut chunks_reused,
                &mut bytes_uploaded,
            )?
        };
        ensure!(
            new_attachments == entry.attachments,
            "version `{object_key}` attachment layout changed during rekey"
        );
        let ciphertext =
            versions::encrypt_version_plaintext(new_key, canonical_id, content_hash, &compressed)?;
        let staged = stage_key(&rotation_id, object_key);
        backend.put(&staged, &ciphertext)?;
        journal_versions.push(JournalVersion {
            object_key: object_key.clone(),
            staged_key: staged,
        });
    }

    let mut journal_replicas = Vec::with_capacity(state.replicas.len());
    for source in &state.replicas {
        let bytes = backend.get(&source.object_key)?.with_context(|| {
            format!(
                "replica object `{}` disappeared during rekey",
                source.object_key
            )
        })?;
        let expected = state
            .entries
            .get(&source.object_key)
            .context("replica object disappeared from the source snapshot")?;
        ensure!(
            &sha256_hex(&bytes) == expected,
            "replica object `{}` changed during rekey",
            source.object_key
        );
        let (plaintext, revision) =
            replica::decrypt_replica_plaintext(old_key, &source.id, &bytes)?;
        ensure!(
            revision == source.revision,
            "replica object `{}` revision changed during rekey",
            source.object_key
        );
        let (final_key, ciphertext) =
            replica::encrypt_replica_plaintext(new_key, &revision, &plaintext)?;
        ensure!(
            final_key != source.object_key,
            "replica object key did not change with the library key"
        );
        let staged = stage_key(&rotation_id, &final_key);
        backend.put(&staged, &ciphertext)?;
        journal_replicas.push(JournalMove {
            staged_key: staged,
            final_key,
            old_key: source.object_key.clone(),
        });
    }

    let mut journal_snapshots = Vec::with_capacity(state.snapshot_keys.len());
    for old_object_key in &state.snapshot_keys {
        let bytes = backend.get(old_object_key)?.with_context(|| {
            format!("metadata snapshot `{old_object_key}` disappeared during rekey")
        })?;
        let expected = state
            .entries
            .get(old_object_key)
            .context("metadata snapshot disappeared from the source snapshot")?;
        ensure!(
            &sha256_hex(&bytes) == expected,
            "metadata snapshot `{old_object_key}` changed during rekey"
        );
        let plaintext = replica_snapshot::decrypt_snapshot_bytes(old_key, old_object_key, &bytes)?;
        let (final_key, ciphertext) =
            replica_snapshot::encrypt_snapshot_bytes(new_key, &plaintext)?;
        ensure!(
            final_key != *old_object_key,
            "metadata snapshot key did not change with the library key"
        );
        let staged = stage_key(&rotation_id, &final_key);
        backend.put(&staged, &ciphertext)?;
        journal_snapshots.push(JournalMove {
            staged_key: staged,
            final_key,
            old_key: old_object_key.clone(),
        });
    }

    let mut journal_org = Vec::with_capacity(state.org_keys.len());
    for old_object_key in &state.org_keys {
        let bytes = backend.get(old_object_key)?.with_context(|| {
            format!("organization sync object `{old_object_key}` disappeared during rekey")
        })?;
        let expected = state
            .entries
            .get(old_object_key)
            .context("organization sync object disappeared from the source snapshot")?;
        ensure!(
            &sha256_hex(&bytes) == expected,
            "organization sync object `{old_object_key}` changed during rekey"
        );
        let (instance, plaintext) =
            replica_org::decrypt_org_document(old_key, old_object_key, &bytes)?;
        let (final_key, ciphertext) =
            replica_org::encrypt_org_document(new_key, &instance, &plaintext)?;
        ensure!(
            final_key != *old_object_key,
            "organization sync object key did not change with the library key"
        );
        let staged = stage_key(&rotation_id, &final_key);
        backend.put(&staged, &ciphertext)?;
        journal_org.push(JournalMove {
            staged_key: staged,
            final_key,
            old_key: old_object_key.clone(),
        });
    }

    let new_catalog = Catalog {
        schema_version: SCHEMA_VERSION,
        device_id: state.catalog.device_id.clone(),
        generation: state.catalog.generation.saturating_add(1),
        created_at: now_rfc3339(),
        sessions: new_entries,
        tombstones: state.catalog.tombstones.clone(),
    };
    let catalog_plaintext = compress(
        &serde_json::to_vec(&new_catalog).context("failed to serialize rekeyed catalog")?,
        ChunkCodec::Zstd,
    )?;
    let catalog_envelope = encrypt(&catalog_plaintext, new_key, &manifest_aad())?;
    let staged_catalog = stage_key(&rotation_id, super::catalog::CATALOG_KEY);
    backend.put(&staged_catalog, &catalog_envelope)?;

    journal.staged_catalog = Some(staged_catalog);
    journal.version_objects = journal_versions;
    journal.replica_objects = journal_replicas;
    journal.snapshot_objects = journal_snapshots;
    journal.org_objects = journal_org;
    let report = RekeyReport {
        sessions: new_catalog.sessions.len(),
        chunks_uploaded,
        chunks_reused,
        bytes_uploaded,
        generation: new_catalog.generation,
        versions: journal.version_objects.len(),
        replicas: journal.replica_objects.len(),
        snapshots: journal.snapshot_objects.len(),
        org_documents: journal.org_objects.len(),
    };
    journal.report = Some(report.clone());

    verify_staged_journal(backend, new_key, &journal)
        .context("staged rekey data failed validation under the new key")?;
    check_source_unchanged(backend, state, &state.new_scopes)?;
    journal.phase = PHASE_COMMITTING.to_string();
    write_journal(backend, &journal)?;
    Ok((journal, report))
}

fn execute_commit(
    backend: &dyn CloudBackend,
    journal: &RekeyJournal,
    lock: &CloudLock<'_>,
) -> Result<()> {
    lock.ensure_held()?;
    let staged_catalog = journal
        .staged_catalog
        .as_deref()
        .context("pending rekey journal has no staged catalog")?;
    let catalog_bytes = backend
        .get(staged_catalog)?
        .context("staged rekey catalog is missing")?;
    for version in &journal.version_objects {
        lock.ensure_held()?;
        let bytes = backend
            .get(&version.staged_key)?
            .with_context(|| format!("staged version `{}` is missing", version.staged_key))?;
        backend.put(&version.object_key, &bytes)?;
    }
    for movement in journal.moves() {
        lock.ensure_held()?;
        let bytes = backend
            .get(&movement.staged_key)?
            .with_context(|| format!("staged object `{}` is missing", movement.staged_key))?;
        backend.put(&movement.final_key, &bytes)?;
    }
    for movement in journal.moves() {
        if movement.old_key != movement.final_key {
            lock.ensure_held()?;
            backend.delete(&movement.old_key)?;
        }
    }
    lock.ensure_held()?;
    backend.put(super::catalog::CATALOG_KEY, &catalog_bytes)?;
    Ok(())
}

fn parse_required_catalog(backend: &dyn CloudBackend, key: &[u8; 32]) -> Result<Catalog> {
    let envelope = backend
        .get(super::catalog::CATALOG_KEY)?
        .context("cloud catalog is missing")?;
    let catalog =
        parse_catalog_bytes(&envelope, key).context("cloud catalog failed verification")?;
    ensure!(catalog.generation > 0, "cloud catalog has generation zero");
    Ok(catalog)
}

fn verify_library_contents(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<LibraryVerification> {
    let catalog = parse_required_catalog(backend, key)?;
    for entry in &catalog.sessions {
        let entry_key = session_key(key, &entry.provider, &entry.session_id);
        load_entry_payload(backend, &entry_key, entry).with_context(|| {
            format!(
                "cloud session {}/{} failed verification",
                entry.provider, entry.session_id
            )
        })?;
    }
    let mut versions = 0usize;
    for object in backend.list(versions::VERSION_PREFIX)? {
        let (canonical_id, content_hash) = versions::parse_version_key(&object.key)?;
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("cloud version `{}` is missing", object.key))?;
        let (manifest, _compressed) =
            decode_version_object_checked(&bytes, key, canonical_id, content_hash, &object.key)
                .with_context(|| format!("cloud version `{}` failed verification", object.key))?;
        let entry_key = session_key(key, &manifest.entry.provider, &manifest.entry.session_id);
        load_entry_payload(backend, &entry_key, &manifest.entry).with_context(|| {
            format!("cloud version `{}` failed payload verification", object.key)
        })?;
        versions += 1;
    }
    let mut replicas = 0usize;
    for object in backend.list(replica::PREFIX)? {
        let id = replica::parse_object_id(&object.key)?;
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("cloud replica `{}` is missing", object.key))?;
        replica::decrypt_replica_plaintext(key, id, &bytes)
            .with_context(|| format!("cloud replica `{}` failed verification", object.key))?;
        replicas += 1;
    }
    let mut snapshots = 0usize;
    for object in backend.list(replica::SNAPSHOT_PREFIX)? {
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("cloud metadata snapshot `{}` is missing", object.key))?;
        replica_snapshot::decrypt_snapshot_bytes(key, &object.key, &bytes).with_context(|| {
            format!(
                "cloud metadata snapshot `{}` failed verification",
                object.key
            )
        })?;
        snapshots += 1;
    }
    let mut org_documents = 0usize;
    for object in backend.list(replica::ORG_PREFIX)? {
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("cloud organization sync `{}` is missing", object.key))?;
        replica_org::decrypt_org_document(key, &object.key, &bytes).with_context(|| {
            format!(
                "cloud organization sync `{}` failed verification",
                object.key
            )
        })?;
        org_documents += 1;
    }
    Ok(LibraryVerification {
        generation: catalog.generation,
        sessions: catalog.sessions.len(),
        versions,
        replicas,
        snapshots,
        org_documents,
    })
}

fn verify_rolled_back_state(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    had_catalog: bool,
) -> Result<()> {
    match backend.get(super::catalog::CATALOG_KEY)? {
        Some(envelope) => {
            ensure!(
                had_catalog,
                "rolled back cloud catalog should be absent but an object remains"
            );
            let catalog = parse_catalog_bytes(&envelope, key)
                .context("rolled back cloud catalog failed verification")?;
            for entry in &catalog.sessions {
                let entry_key = session_key(key, &entry.provider, &entry.session_id);
                load_entry_payload(backend, &entry_key, entry).with_context(|| {
                    format!(
                        "rolled back cloud session {}/{} failed verification",
                        entry.provider, entry.session_id
                    )
                })?;
            }
        }
        None => ensure!(!had_catalog, "rolled back cloud catalog is missing"),
    }
    for object in backend.list(versions::VERSION_PREFIX)? {
        let (canonical_id, content_hash) = versions::parse_version_key(&object.key)?;
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("rolled back version `{}` is missing", object.key))?;
        let (manifest, _compressed) =
            decode_version_object_checked(&bytes, key, canonical_id, content_hash, &object.key)?;
        let entry_key = session_key(key, &manifest.entry.provider, &manifest.entry.session_id);
        load_entry_payload(backend, &entry_key, &manifest.entry)?;
    }
    for object in backend.list(replica::PREFIX)? {
        let id = replica::parse_object_id(&object.key)?;
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("rolled back replica `{}` is missing", object.key))?;
        replica::decrypt_replica_plaintext(key, id, &bytes)?;
    }
    for object in backend.list(replica::SNAPSHOT_PREFIX)? {
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!("rolled back metadata snapshot `{}` is missing", object.key)
        })?;
        replica_snapshot::decrypt_snapshot_bytes(key, &object.key, &bytes)?;
    }
    for object in backend.list(replica::ORG_PREFIX)? {
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!("rolled back organization sync `{}` is missing", object.key)
        })?;
        replica_org::decrypt_org_document(key, &object.key, &bytes)?;
    }
    Ok(())
}

/// Verify that every object class in the library decrypts under `key`, with a
/// present catalog. Used before installing a rotated key; a readable catalog
/// alone is not enough because a missing catalog also reads as empty.
pub fn verify_library_consistent(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<LibraryVerification> {
    let _lock = acquire_cloud_lock(backend)?;
    ensure!(
        !pending_rekey(backend)?,
        "a cloud rekey journal is pending; finish recovery with `sivtr sync rekey --yes` before verifying a key for installation"
    );
    verify_library_contents(backend, key)
}

fn resolve_previous_catalog(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
    journal: &RekeyJournal,
) -> Result<Option<Vec<u8>>> {
    let expects_previous =
        journal.previous_catalog_backup.is_some() || journal.previous_catalog_present;
    if !expects_previous {
        return Ok(None);
    }
    if let Some(key) = journal.previous_catalog_backup.as_deref() {
        if let Some(bytes) = backend.get(key)? {
            return Ok(Some(bytes));
        }
    }
    // The previous-catalog backup was removed by a partially completed cleanup;
    // reconstruct the previous catalog from the committed new-key catalog.
    let envelope = backend.get(super::catalog::CATALOG_KEY)?.context(
        "previous catalog backup is missing and the new catalog cannot be read; \
         restore the catalog backup before retrying recovery",
    )?;
    let mut catalog = parse_catalog_bytes(&envelope, new_key).context(
        "previous catalog backup is missing and the new catalog failed verification; \
         restore the catalog backup before retrying recovery",
    )?;
    catalog.generation = catalog.generation.saturating_sub(1);
    let plaintext = compress(
        &serde_json::to_vec(&catalog).context("failed to serialize previous catalog")?,
        ChunkCodec::Zstd,
    )?;
    let previous = encrypt(&plaintext, old_key, &manifest_aad())?;
    Ok(Some(previous))
}

/// Restore every transformed object back to `old_key` and remove new-key
/// object names. Old-scope chunks were never deleted, so the old catalog is
/// complete again. The journal is marked `rolling_back` before any mutation
/// and is retained until cleanup, so an interrupted rollback can be resumed.
fn rollback_locked(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
    previous_catalog: Option<&[u8]>,
    journal: &mut RekeyJournal,
    lock: &CloudLock<'_>,
) -> Result<()> {
    ensure!(
        old_key != new_key,
        "rollback requires two different library keys"
    );
    lock.ensure_held()?;
    journal.phase = PHASE_ROLLING_BACK.to_string();
    write_journal(backend, journal)?;
    lock.ensure_held()?;
    for object in backend.list(versions::VERSION_PREFIX)? {
        let (canonical_id, content_hash) = versions::parse_version_key(&object.key)?;
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("version `{}` disappeared during rollback", object.key))?;
        if decode_version_object_checked(&bytes, old_key, canonical_id, content_hash, &object.key)
            .is_ok()
        {
            continue;
        }
        let (_manifest, compressed) =
            decode_version_object_checked(&bytes, new_key, canonical_id, content_hash, &object.key)
                .with_context(|| format!("cannot roll back version `{}`", object.key))?;
        let restored = encrypt(
            &compressed,
            old_key,
            &versions::version_aad(canonical_id, content_hash),
        )?;
        lock.ensure_held()?;
        backend.put(&object.key, &restored)?;
    }
    for object in backend.list(replica::PREFIX)? {
        let id = replica::parse_object_id(&object.key)?;
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("replica `{}` disappeared during rollback", object.key))?;
        if replica::decrypt_replica_plaintext(old_key, id, &bytes).is_ok() {
            continue;
        }
        let (plaintext, revision) = replica::decrypt_replica_plaintext(new_key, id, &bytes)
            .with_context(|| format!("cannot roll back replica `{}`", object.key))?;
        let (old_object_key, ciphertext) =
            replica::encrypt_replica_plaintext(old_key, &revision, &plaintext)?;
        lock.ensure_held()?;
        backend.put(&old_object_key, &ciphertext)?;
        if old_object_key != object.key {
            lock.ensure_held()?;
            backend.delete(&object.key)?;
        }
    }
    for object in backend.list(replica::SNAPSHOT_PREFIX)? {
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!(
                "metadata snapshot `{}` disappeared during rollback",
                object.key
            )
        })?;
        if replica_snapshot::decrypt_snapshot_bytes(old_key, &object.key, &bytes).is_ok() {
            continue;
        }
        let plaintext = replica_snapshot::decrypt_snapshot_bytes(new_key, &object.key, &bytes)
            .with_context(|| format!("cannot roll back metadata snapshot `{}`", object.key))?;
        let (old_object_key, ciphertext) =
            replica_snapshot::encrypt_snapshot_bytes(old_key, &plaintext)?;
        lock.ensure_held()?;
        backend.put(&old_object_key, &ciphertext)?;
        if old_object_key != object.key {
            lock.ensure_held()?;
            backend.delete(&object.key)?;
        }
    }
    for object in backend.list(replica::ORG_PREFIX)? {
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!(
                "organization sync `{}` disappeared during rollback",
                object.key
            )
        })?;
        if replica_org::decrypt_org_document(old_key, &object.key, &bytes).is_ok() {
            continue;
        }
        let (instance, plaintext) = replica_org::decrypt_org_document(new_key, &object.key, &bytes)
            .with_context(|| format!("cannot roll back organization sync `{}`", object.key))?;
        let (old_object_key, ciphertext) =
            replica_org::encrypt_org_document(old_key, &instance, &plaintext)?;
        lock.ensure_held()?;
        backend.put(&old_object_key, &ciphertext)?;
        if old_object_key != object.key {
            lock.ensure_held()?;
            backend.delete(&object.key)?;
        }
    }
    lock.ensure_held()?;
    match previous_catalog {
        Some(bytes) => backend.put(super::catalog::CATALOG_KEY, bytes)?,
        None => backend.delete(super::catalog::CATALOG_KEY)?,
    }
    verify_rolled_back_state(backend, old_key, previous_catalog.is_some())?;
    Ok(())
}

fn recover_locked(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
    lock: &CloudLock<'_>,
) -> Result<RekeyRecovery> {
    let Some(mut journal) = read_journal(backend)? else {
        return Ok(RekeyRecovery::None);
    };
    if journal.phase == PHASE_PREPARING {
        lock.ensure_held()?;
        if backend.get(super::catalog::CATALOG_KEY)?.is_some() {
            let bytes = backend
                .get(super::catalog::CATALOG_KEY)?
                .context("catalog disappeared during rekey recovery")?;
            parse_catalog_bytes(&bytes, old_key)
                .context("pending rekey cleanup requires the current library key")?;
        }
        lock.ensure_held()?;
        cleanup_rekey_prefix(backend)?;
        let _ = cleanup_new_scope_chunks(backend, old_key, new_key);
        return Ok(RekeyRecovery::Discarded);
    }
    if journal.phase == PHASE_ROLLING_BACK {
        lock.ensure_held()?;
        let previous_catalog = resolve_previous_catalog(backend, old_key, new_key, &journal)?;
        rollback_locked(
            backend,
            old_key,
            new_key,
            previous_catalog.as_deref(),
            &mut journal,
            lock,
        )?;
        lock.ensure_held()?;
        cleanup_new_scope_chunks(backend, old_key, new_key).context(
            "rollback completed under the old key, but new-scope chunk cleanup failed; \
             rerun recovery to finish cleanup",
        )?;
        lock.ensure_held()?;
        cleanup_rekey_prefix(backend).context(
            "rollback completed under the old key, but staging cleanup failed; \
             rerun recovery to finish cleanup",
        )?;
        return Ok(RekeyRecovery::RolledBack);
    }
    lock.ensure_held()?;
    if journal.phase == PHASE_COMMITTING {
        verify_staged_journal(backend, new_key, &journal)
            .context("pending rekey staging is incomplete or corrupt; refusing to modify remote")?;
        lock.ensure_held()?;
        execute_commit(backend, &journal, lock)?;
        verify_library_contents(backend, new_key)?;
        journal.phase = PHASE_COMMITTED.to_string();
        write_journal(backend, &journal)?;
    } else {
        verify_library_contents(backend, new_key)?;
    }
    let previous_catalog = resolve_previous_catalog(backend, old_key, new_key, &journal)?;
    let report = journal
        .report
        .clone()
        .context("pending rekey journal has no report")?;
    lock.ensure_held()?;
    cleanup_rekey_prefix(backend).context(
        "rekey recovery completed, but staging cleanup failed; rerun recovery to finish cleanup",
    )?;
    Ok(RekeyRecovery::Completed(RekeyOutcome {
        report,
        previous_catalog,
        recovered: true,
    }))
}

/// Resume or discard an interrupted rotation. `old_key` is needed to verify
/// and discard an uncommitted preparation; `new_key` decrypts staged data and
/// verifies the recovered library.
pub fn recover_rekey(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
) -> Result<RekeyRecovery> {
    ensure!(
        old_key != new_key,
        "recovery requires two different library keys"
    );
    let lock = acquire_cloud_lock(backend)?;
    recover_locked(backend, old_key, new_key, &lock)
}

/// Re-encrypt every library-key encrypted object under `new_key`. See the
/// module documentation for the validation and recovery guarantees.
pub fn rekey(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
) -> Result<RekeyOutcome> {
    ensure!(
        old_key != new_key,
        "new library key must differ from the current key"
    );
    let lock = acquire_cloud_lock(backend)?;
    match recover_locked(backend, old_key, new_key, &lock)? {
        RekeyRecovery::Completed(outcome) => return Ok(outcome),
        RekeyRecovery::Discarded | RekeyRecovery::None | RekeyRecovery::RolledBack => {}
    }
    let state = preflight_sources(backend, old_key, new_key)?;
    let previous_catalog = state.catalog_bytes.clone();
    verify_rekey_backend(backend)?;
    lock.ensure_held()?;
    let (mut journal, report) = match prepare_rekey(backend, old_key, new_key, &state) {
        Ok(prepared) => prepared,
        Err(error) => {
            let cleanup = lock
                .ensure_held()
                .and_then(|()| cleanup_rekey_prefix(backend))
                .and_then(|()| cleanup_new_scope_chunks(backend, old_key, new_key));
            return match cleanup {
                Ok(()) => Err(error
                    .context("rekey preparation failed; the old key still decrypts the library")),
                Err(cleanup_error) => Err(error.context(format!(
                    "rekey preparation failed and staging cleanup also failed: {cleanup_error:#}; \
                     the old key is still current"
                ))),
            };
        }
    };
    let committed = (|| -> Result<()> {
        lock.ensure_held()?;
        execute_commit(backend, &journal, &lock)?;
        verify_library_contents(backend, new_key)?;
        journal.phase = PHASE_COMMITTED.to_string();
        write_journal(backend, &journal)?;
        Ok(())
    })();
    if let Err(error) = committed {
        if let Err(lock_error) = lock.ensure_held() {
            return Err(error.context(format!(
                "rekey could not verify cloud lock ownership before rollback ({lock_error:#}); \
                 rerun `sivtr sync rekey --yes` to recover"
            )));
        }
        return match rollback_locked(
            backend,
            old_key,
            new_key,
            previous_catalog.as_deref(),
            &mut journal,
            &lock,
        )
        .and_then(|()| {
            lock.ensure_held()?;
            cleanup_new_scope_chunks(backend, old_key, new_key)?;
            lock.ensure_held()?;
            cleanup_rekey_prefix(backend)
        }) {
            Ok(()) => {
                Err(error.context("rekey was rolled back; the old key still decrypts the library"))
            }
            Err(rollback_error) => Err(error.context(format!(
                "rekey failed and rollback did not complete: {rollback_error:#}; \
                 rerun `sivtr sync rekey --yes` to recover"
            ))),
        };
    }
    if let Err(cleanup_error) = cleanup_rekey_prefix(backend) {
        return Err(cleanup_error.context(
            "rekey committed under the new key, but staging cleanup failed; \
             rerun `sivtr sync rekey --yes` to finish recovery and install the key",
        ));
    }
    Ok(RekeyOutcome {
        report,
        previous_catalog,
        recovered: false,
    })
}

/// Delete unreferenced chunks that belong to the new key's session scopes,
/// e.g. after a failed or rolled-back rotation.
fn cleanup_new_scope_chunks(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
) -> Result<()> {
    let mut new_scopes = BTreeSet::new();
    let mut old_scopes = BTreeSet::new();
    let catalog = read_catalog(backend, old_key)?;
    for entry in &catalog.sessions {
        let old_session = session_key(old_key, &entry.provider, &entry.session_id);
        let new_session = session_key(new_key, &entry.provider, &entry.session_id);
        old_scopes.insert(chunk_scope(&old_session, &entry.session_id));
        new_scopes.insert(chunk_scope(&new_session, &entry.session_id));
    }
    for object in backend.list(versions::VERSION_PREFIX)? {
        let (canonical_id, content_hash) = versions::parse_version_key(&object.key)?;
        let bytes = backend
            .get(&object.key)?
            .with_context(|| format!("version `{}` disappeared during cleanup", object.key))?;
        let (manifest, _compressed) = decode_version_object_checked(
            &bytes,
            old_key,
            canonical_id,
            content_hash,
            &object.key,
        )?;
        let entry = &manifest.entry;
        let old_session = session_key(old_key, &entry.provider, &entry.session_id);
        let new_session = session_key(new_key, &entry.provider, &entry.session_id);
        old_scopes.insert(chunk_scope(&old_session, &entry.session_id));
        new_scopes.insert(chunk_scope(&new_session, &entry.session_id));
    }
    new_scopes.retain(|scope| !old_scopes.contains(scope));
    if new_scopes.is_empty() {
        return Ok(());
    }
    for object in backend.list("objects/")? {
        if let Some(scope) = chunk_scope_from_key(&object.key) {
            if new_scopes.contains(scope) {
                backend.delete(&object.key)?;
            }
        }
    }
    Ok(())
}

/// Restore the remote library to `old_key` after a rotation committed but the
/// new key could not be installed. Reconstructs old-key objects from the
/// new-key objects, restores the previous catalog, removes new-key object
/// names and new-scope chunks, and verifies the old key reads everything.
pub fn rollback_rekey(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
    previous_catalog: Option<&[u8]>,
) -> Result<()> {
    ensure!(
        old_key != new_key,
        "rollback requires two different library keys"
    );
    let lock = acquire_cloud_lock(backend)?;
    lock.ensure_held()?;
    let mut journal = match read_journal(backend)? {
        Some(mut journal) => {
            if journal.previous_catalog_backup.is_none() {
                if let Some(bytes) = previous_catalog {
                    let key = backup_key(&journal.rotation_id);
                    journal.previous_catalog_backup = Some(key.clone());
                    journal.previous_catalog_present = true;
                    write_journal(backend, &journal)?;
                    backend.put(&key, bytes)?;
                }
            } else if let (Some(key), Some(bytes)) =
                (&journal.previous_catalog_backup, previous_catalog)
            {
                if backend.get(key)?.is_none() {
                    backend.put(key, bytes)?;
                }
                journal.previous_catalog_present = true;
            }
            journal
        }
        None => {
            let rotation_id = uuid::Uuid::now_v7().to_string();
            let mut journal =
                RekeyJournal::new_rolling_back(&rotation_id, previous_catalog.is_some());
            if previous_catalog.is_some() {
                journal.previous_catalog_backup = Some(backup_key(&rotation_id));
            }
            write_journal(backend, &journal)?;
            if let Some(bytes) = previous_catalog {
                let key = journal
                    .previous_catalog_backup
                    .as_ref()
                    .context("rollback journal has no catalog backup path")?;
                backend.put(key, bytes)?;
            }
            journal
        }
    };
    lock.ensure_held()?;
    let previous = resolve_previous_catalog(backend, old_key, new_key, &journal)?;
    rollback_locked(
        backend,
        old_key,
        new_key,
        previous.as_deref(),
        &mut journal,
        &lock,
    )?;
    lock.ensure_held()?;
    cleanup_new_scope_chunks(backend, old_key, new_key).context(
        "rollback completed under the old key, but new-scope chunk cleanup failed; \
         rerun recovery to finish cleanup",
    )?;
    lock.ensure_held()?;
    cleanup_rekey_prefix(backend).context(
        "rollback completed under the old key, but staging cleanup failed; \
         rerun recovery to finish cleanup",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_id_validation_rejects_path_traversal() {
        assert!(is_safe_rotation_id("0190-test_id"));
        assert!(!is_safe_rotation_id(""));
        assert!(!is_safe_rotation_id("../escape"));
        assert!(!is_safe_rotation_id("a/b"));
    }
}
