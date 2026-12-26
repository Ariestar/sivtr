//! Previewable, precisely confirmed remote version cleanup and orphan
//! chunk/attachment reclamation.
//!
//! Cleanup never edits the catalog, so tombstones (deletion markers), the
//! current catalog head, and its chunks stay untouched. Every version selected
//! for deletion is re-evaluated against one set of protection rules:
//!
//! - the current catalog content hash for that canonical session;
//! - sessions with drive policy `placement: pinned` or `retention: forever`;
//! - live share capability pins that reference any chunk/attachment of the
//!   version, or the version manifest itself;
//! - local archive copies with changes not uploaded to the catalog (or local
//!   attachment references that are incomplete);
//! - frozen replica objects, metadata snapshots, and organization sync
//!   documents, which live in their own prefixes and are never deletion
//!   candidates.
//!
//! Orphan objects under `objects/` are only eligible when no remaining
//! catalog entry, remaining version, or capability pin references them, and
//! when they are older than the configured grace window. A preview is
//! read-only (it takes no lock and writes nothing). Apply takes the cloud lock,
//! recomputes the preview, requires the exact preview digest, and aborts if
//! the catalog, any version ciphertext, protection state, or orphan set
//! changed between preview and apply.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, SystemTime};

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::*;
use crate::archive::store;
use crate::record::global_session_id_for;
use crate::studio::drive::policy::{
    AccountPolicy, EffectivePolicy, Placement, PolicySnapshot, Retention,
};

const CLEANUP_FORMAT: &str = "sivtr-version-cleanup-v1";

/// Exact address of one remote version for cleanup.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionSelector {
    pub canonical_id: String,
    pub content_hash: String,
}

/// One version with its protection decision.
#[derive(Debug, Clone, Serialize)]
pub struct VersionCleanupCandidate {
    pub canonical_id: String,
    pub content_hash: String,
    pub provider: String,
    pub session_id: String,
    pub generation: u64,
    pub saved_at: String,
    pub record_count: usize,
    pub bytes: u64,
    pub object_bytes: u64,
    pub protected: bool,
    pub reasons: Vec<String>,
}

/// One unreferenced chunk/attachment object eligible for reclamation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrphanObject {
    pub key: String,
    pub bytes: u64,
    /// `attachment` when the object appeared in an attachment manifest,
    /// otherwise `chunk`.
    pub kind: &'static str,
}

/// Protected classes counted during cleanup. Frozen replicas, snapshots,
/// organization documents, tombstones, and shared pins are reported so a
/// preview explains what is deliberately kept outside the deletion set.
#[derive(Debug, Clone, Default, Serialize)]
pub struct VersionCleanupProtection {
    pub current_versions: usize,
    pub pinned_sessions: usize,
    pub forever_sessions: usize,
    pub shared_versions: usize,
    pub unsynced_sessions: usize,
    pub capability_pins: usize,
    pub replicas: usize,
    pub snapshots: usize,
    pub org_documents: usize,
    pub tombstones: usize,
    pub retained_orphans: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionCleanupPreview {
    pub generation: u64,
    pub session: Option<String>,
    /// Confirmation digest for the exact `delete` and `orphans` sets.
    pub preview: String,
    pub versions: Vec<VersionCleanupCandidate>,
    pub delete: Vec<VersionCleanupCandidate>,
    pub protected: Vec<VersionCleanupCandidate>,
    pub orphans: Vec<OrphanObject>,
    pub orphan_bytes: u64,
    pub protection: VersionCleanupProtection,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionCleanupReport {
    pub generation: u64,
    pub session: Option<String>,
    pub preview: String,
    pub applied: bool,
    pub deleted_versions: Vec<VersionCleanupCandidate>,
    pub deleted_version_bytes: u64,
    pub deleted_orphans: Vec<OrphanObject>,
    pub deleted_orphan_bytes: u64,
    pub remaining_versions: usize,
    pub protection: VersionCleanupProtection,
}

/// Parameters for one preview or confirmed cleanup.
#[derive(Debug, Clone)]
pub struct VersionCleanupOptions {
    /// Restrict listing and selectors to one canonical session id.
    pub session: Option<String>,
    /// Versions to delete. Apply requires at least one selector.
    pub selectors: Vec<VersionSelector>,
    /// Keep unreferenced objects newer than this window.
    pub grace: Duration,
    /// Include unreferenced chunks/attachments in the preview/apply set.
    pub reclaim_orphans: bool,
}

struct VersionRecord {
    object_key: String,
    canonical_id: String,
    content_hash: String,
    manifest: VersionManifest,
    version: RemoteVersion,
    ciphertext_sha256: String,
    object_bytes: u64,
}

struct CleanupState {
    catalog: Catalog,
    versions: Vec<VersionRecord>,
    shared_pins: BTreeSet<String>,
    policies: PolicySnapshot,
    tombstones: BTreeMap<(String, String), Tombstone>,
}

struct BuiltCleanup {
    preview: VersionCleanupPreview,
}

fn old_enough(modified: Option<SystemTime>, grace: Duration, now: SystemTime) -> bool {
    match modified {
        Some(modified) => now
            .duration_since(modified)
            .map(|age| age >= grace)
            .unwrap_or(false),
        None => grace.is_zero(),
    }
}

fn load_state(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    include_attachments: bool,
) -> Result<CleanupState> {
    let catalog = read_catalog(backend, key)?;
    ensure!(
        catalog.generation > 0,
        "remote catalog is missing; refusing version cleanup"
    );

    let mut capability_objects = backend.list("caps/")?;
    capability_objects.sort_by(|left, right| left.key.cmp(&right.key));
    let mut shared_pins = BTreeSet::new();
    for capability in &capability_objects {
        let id = capability
            .key
            .strip_prefix("caps/")
            .and_then(|name| name.strip_suffix(".enc"))
            .filter(|id| !id.is_empty() && !id.contains('/'))
            .with_context(|| format!("invalid capability object `{}`", capability.key))?;
        let pin = read_capability_pin(backend, key, id)?.with_context(|| {
            format!("capability `{id}` has no pin; revoke or recreate it before cleanup")
        })?;
        shared_pins.extend(pin.object_keys);
    }

    let account = AccountPolicy::from_include_attachments(include_attachments);
    let policies = PolicySnapshot::load(conn, account)?;

    let mut versions = Vec::new();
    for raw in versions::load_version_objects(backend, key)? {
        let version = versions::remote_version(&raw.manifest);
        let object_bytes = raw.ciphertext.len() as u64;
        versions.push(VersionRecord {
            object_key: raw.object_key,
            canonical_id: raw.canonical_id,
            content_hash: raw.content_hash,
            manifest: raw.manifest,
            version,
            ciphertext_sha256: raw.ciphertext_sha256,
            object_bytes,
        });
    }
    versions.sort_by(|left, right| {
        left.canonical_id
            .cmp(&right.canonical_id)
            .then_with(|| left.version.generation.cmp(&right.version.generation))
            .then_with(|| left.version.saved_at.cmp(&right.version.saved_at))
            .then_with(|| left.content_hash.cmp(&right.content_hash))
    });

    let tombstones = catalog
        .tombstones
        .iter()
        .map(|tombstone| {
            (
                (tombstone.provider.clone(), tombstone.session_id.clone()),
                tombstone.clone(),
            )
        })
        .collect();

    Ok(CleanupState {
        catalog,
        versions,
        shared_pins,
        policies,
        tombstones,
    })
}

fn effective_policy(state: &CleanupState, canonical_id: &str) -> EffectivePolicy {
    state.policies.resolve(canonical_id)
}

fn unsynced_reason(
    conn: &Connection,
    state: &CleanupState,
    canonical_id: &str,
    provider: &str,
    session_id: &str,
    effective: &EffectivePolicy,
) -> Result<Option<&'static str>> {
    let Some(row) = store::session_row_by_key(conn, provider, session_id)? else {
        return Ok(None);
    };
    if crate::archive::session_log::session_has_attachments(conn, row.row_id)?
        && !crate::archive::session_log::session_attachments_complete(conn, row.row_id)?
    {
        return Ok(Some("local attachment references are incomplete"));
    }
    let local_hash = session_hash_for_row(conn, &row, effective.include_attachments())?;
    let current = state
        .catalog
        .sessions
        .iter()
        .find(|entry| entry.provider == provider && entry.session_id == session_id);
    if let Some(entry) = current {
        if local_hash != entry.content_hash {
            return Ok(Some("local changes are not uploaded"));
        }
        if crate::archive::session_log::session_has_attachments(conn, row.row_id)?
            && effective.include_attachments()
            && entry.attachments.is_empty()
        {
            return Ok(Some("local attachments are not uploaded"));
        }
        return Ok(None);
    }
    if let Some(tombstone) = state
        .tombstones
        .get(&(provider.to_string(), session_id.to_string()))
    {
        if local_hash != tombstone.content_hash {
            return Ok(Some("local changes are not uploaded"));
        }
        return Ok(None);
    }
    let _ = canonical_id;
    Ok(Some("local session is not in the cloud catalog"))
}

fn candidate(record: &VersionRecord, reasons: Vec<String>) -> VersionCleanupCandidate {
    let protected = !reasons.is_empty();
    VersionCleanupCandidate {
        canonical_id: record.canonical_id.clone(),
        content_hash: record.content_hash.clone(),
        provider: record.manifest.provider.clone(),
        session_id: record.manifest.session_id.clone(),
        generation: record.version.generation,
        saved_at: record.version.saved_at.clone(),
        record_count: record.version.record_count,
        bytes: record.version.bytes,
        object_bytes: record.object_bytes,
        protected,
        reasons,
    }
}

fn validate_selectors(options: &VersionCleanupOptions, state: &CleanupState) -> Result<()> {
    if let Some(session) = &options.session {
        versions::validate_canonical_id(session)?;
    }
    let mut seen = BTreeSet::new();
    for selector in &options.selectors {
        versions::validate_canonical_id(&selector.canonical_id)?;
        versions::validate_content_hash(&selector.content_hash)?;
        if let Some(session) = &options.session {
            ensure!(
                selector.canonical_id == *session,
                "selected version `{}` belongs to `{}` instead of `{session}`",
                selector.content_hash,
                selector.canonical_id
            );
        }
        ensure!(
            seen.insert((selector.canonical_id.clone(), selector.content_hash.clone())),
            "version selector `{}/{}` is repeated",
            selector.canonical_id,
            selector.content_hash
        );
    }
    let known: BTreeSet<(&str, &str)> = state
        .versions
        .iter()
        .map(|record| (record.canonical_id.as_str(), record.content_hash.as_str()))
        .collect();
    for selector in &options.selectors {
        ensure!(
            known.contains(&(
                selector.canonical_id.as_str(),
                selector.content_hash.as_str()
            )),
            "version `{}` was not found for session `{}`",
            selector.content_hash,
            selector.canonical_id
        );
    }
    Ok(())
}

fn build_cleanup(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    include_attachments: bool,
    options: &VersionCleanupOptions,
) -> Result<BuiltCleanup> {
    let state = load_state(conn, backend, key, include_attachments)?;
    validate_selectors(options, &state)?;

    let current_by_canonical: HashMap<String, &SessionEntry> = state
        .catalog
        .sessions
        .iter()
        .map(|entry| {
            (
                global_session_id_for(&entry.provider, &entry.session_id),
                entry,
            )
        })
        .collect();

    let mut protection = VersionCleanupProtection {
        capability_pins: state.shared_pins.len(),
        replicas: backend.list(crate::studio::replica::PREFIX)?.len(),
        snapshots: backend.list(crate::studio::replica::SNAPSHOT_PREFIX)?.len(),
        org_documents: backend.list(crate::studio::replica::ORG_PREFIX)?.len(),
        tombstones: state.catalog.tombstones.len(),
        ..VersionCleanupProtection::default()
    };

    let selected: BTreeSet<(String, String)> = options
        .selectors
        .iter()
        .map(|selector| (selector.canonical_id.clone(), selector.content_hash.clone()))
        .collect();

    let mut pinned_sessions = BTreeSet::new();
    let mut forever_sessions = BTreeSet::new();
    let mut unsynced_sessions = BTreeSet::new();
    let mut unsynced_cache: HashMap<String, Option<&'static str>> = HashMap::new();
    let mut all_candidates = Vec::new();
    let mut delete_candidates = Vec::new();
    let mut protected_candidates = Vec::new();
    let mut deleted_object_keys = Vec::new();

    for record in &state.versions {
        let canonical = &record.canonical_id;
        let effective = effective_policy(&state, canonical);
        let mut reasons = Vec::new();
        if effective.placement == Placement::Pinned {
            pinned_sessions.insert(canonical.clone());
            reasons.push("offline-pinned".to_string());
        }
        if effective.retention == Retention::Forever {
            forever_sessions.insert(canonical.clone());
            reasons.push("retention forever".to_string());
        }
        if current_by_canonical
            .get(canonical)
            .is_some_and(|entry| entry.content_hash == record.content_hash)
        {
            reasons.push("current version".to_string());
        }
        let chunk_keys = versions::entry_object_keys(key, &record.manifest.entry)
            .context("failed to derive version object keys for cleanup protection")?;
        if state.shared_pins.contains(&record.object_key)
            || chunk_keys
                .iter()
                .any(|object_key| state.shared_pins.contains(object_key))
        {
            reasons.push("shared reference".to_string());
        }
        let unsynced = match unsynced_cache.get(canonical) {
            Some(reason) => *reason,
            None => {
                let reason = unsynced_reason(
                    conn,
                    &state,
                    canonical,
                    &record.manifest.provider,
                    &record.manifest.session_id,
                    &effective,
                )?;
                unsynced_cache.insert(canonical.clone(), reason);
                reason
            }
        };
        if let Some(reason) = unsynced {
            unsynced_sessions.insert(canonical.clone());
            reasons.push(reason.to_string());
        }
        reasons.sort();
        reasons.dedup();
        let candidate = candidate(record, reasons);
        if candidate
            .reasons
            .iter()
            .any(|reason| reason == "current version")
        {
            protection.current_versions += 1;
        }
        if candidate
            .reasons
            .iter()
            .any(|reason| reason == "shared reference")
        {
            protection.shared_versions += 1;
        }
        let is_selected = selected.contains(&(canonical.clone(), record.content_hash.clone()));
        if options
            .session
            .as_deref()
            .is_none_or(|session| session == canonical)
        {
            all_candidates.push(candidate.clone());
        }
        if is_selected {
            if candidate.protected {
                protected_candidates.push(candidate.clone());
            } else {
                delete_candidates.push(candidate.clone());
                deleted_object_keys.push(record.object_key.clone());
            }
        }
    }
    protection.pinned_sessions = pinned_sessions.len();
    protection.forever_sessions = forever_sessions.len();
    protection.unsynced_sessions = unsynced_sessions.len();

    delete_candidates.sort_by(|left, right| {
        left.canonical_id
            .cmp(&right.canonical_id)
            .then_with(|| left.content_hash.cmp(&right.content_hash))
    });
    protected_candidates.sort_by(|left, right| {
        left.canonical_id
            .cmp(&right.canonical_id)
            .then_with(|| left.content_hash.cmp(&right.content_hash))
    });
    let mut orphans = Vec::new();
    if options.reclaim_orphans {
        let excluded: BTreeSet<String> = deleted_object_keys.iter().cloned().collect();
        let mut referenced = versions::protected_object_keys_excluding(backend, key, &excluded)
            .context("refusing version cleanup because remaining version history is unreadable")?;
        for entry in &state.catalog.sessions {
            let session_key = session_key(key, &entry.provider, &entry.session_id);
            referenced.extend(super::sync::chunk_keys_for_entry(entry, &session_key)?);
        }
        referenced.extend(state.shared_pins.iter().cloned());
        let mut attachment_keys = BTreeSet::new();
        for record in &state.versions {
            attachment_keys.extend(versions::entry_attachment_object_keys(
                key,
                &record.manifest.entry,
            )?);
        }
        for entry in &state.catalog.sessions {
            attachment_keys.extend(versions::entry_attachment_object_keys(key, entry)?);
        }
        let now = SystemTime::now();
        let mut objects = backend.list("objects/")?;
        objects.sort_by(|left, right| left.key.cmp(&right.key));
        for object in objects {
            if referenced.contains(&object.key) {
                continue;
            }
            if !old_enough(object.modified, options.grace, now) {
                protection.retained_orphans += 1;
                continue;
            }
            orphans.push(OrphanObject {
                kind: if attachment_keys.contains(&object.key) {
                    "attachment"
                } else {
                    "chunk"
                },
                key: object.key,
                bytes: object.size,
            });
        }
    }
    let orphan_bytes = orphans
        .iter()
        .map(|orphan| orphan.bytes)
        .fold(0_u64, u64::saturating_add);

    let digest_versions: Vec<_> = all_candidates
        .iter()
        .zip(
            state
                .versions
                .iter()
                .filter(|record| {
                    options
                        .session
                        .as_deref()
                        .is_none_or(|session| session == record.canonical_id)
                })
                .map(|record| record.ciphertext_sha256.clone()),
        )
        .map(|(candidate, ciphertext_sha256)| {
            serde_json::json!({
                "canonical_id": candidate.canonical_id,
                "content_hash": candidate.content_hash,
                "generation": candidate.generation,
                "saved_at": candidate.saved_at,
                "ciphertext_sha256": ciphertext_sha256,
                "protected": candidate.protected,
                "reasons": candidate.reasons,
            })
        })
        .collect();
    let digest_material = serde_json::json!({
        "format": CLEANUP_FORMAT,
        "generation": state.catalog.generation,
        "session": options.session,
        "reclaim_orphans": options.reclaim_orphans,
        "versions": digest_versions,
        "delete": delete_candidates.iter().map(|candidate| {
            serde_json::json!({
                "canonical_id": candidate.canonical_id,
                "content_hash": candidate.content_hash,
            })
        }).collect::<Vec<_>>(),
        "orphans": orphans.iter().map(|orphan| {
            serde_json::json!({
                "key": orphan.key,
                "bytes": orphan.bytes,
                "kind": orphan.kind,
            })
        }).collect::<Vec<_>>(),
    });
    let preview_digest = sha256_hex(
        &serde_json::to_vec(&digest_material).context("failed to encode cleanup preview")?,
    );

    Ok(BuiltCleanup {
        preview: VersionCleanupPreview {
            generation: state.catalog.generation,
            session: options.session.clone(),
            preview: preview_digest,
            versions: all_candidates,
            delete: delete_candidates,
            protected: protected_candidates,
            orphans,
            orphan_bytes,
            protection,
        },
    })
}

/// Read-only preview. Writes nothing to the remote and takes no cloud lock.
pub fn preview_version_cleanup(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    include_attachments: bool,
    options: &VersionCleanupOptions,
) -> Result<VersionCleanupPreview> {
    Ok(build_cleanup(conn, backend, key, include_attachments, options)?.preview)
}

/// Delete exactly the previewed versions and orphan objects after the remote
/// state re-validates to the same digest. Protected, current, missing, or
/// concurrently modified targets abort without deleting anything.
pub fn apply_version_cleanup(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    include_attachments: bool,
    options: &VersionCleanupOptions,
    confirmation: &str,
) -> Result<VersionCleanupReport> {
    ensure!(
        !options.selectors.is_empty(),
        "select at least one version to delete"
    );
    ensure!(
        !confirmation.trim().is_empty(),
        "confirmation digest is required"
    );
    let lock = acquire_cloud_lock(backend)?;
    validate_library_write_locked(backend, key, None)?;
    let built = build_cleanup(conn, backend, key, include_attachments, options)?;
    let preview = built.preview;
    ensure!(
        preview.preview == confirmation,
        "remote state changed since the preview; run the preview again before applying"
    );
    ensure!(
        preview.protected.is_empty(),
        "refusing to delete protected version(s): {}",
        preview
            .protected
            .iter()
            .map(|candidate| format!(
                "{}/{} ({})",
                candidate.canonical_id,
                candidate.content_hash,
                candidate.reasons.join(", ")
            ))
            .collect::<Vec<_>>()
            .join("; ")
    );
    ensure!(
        !preview.delete.is_empty(),
        "no versions matched the selection"
    );

    let mut backups = Vec::with_capacity(preview.delete.len());
    for candidate in &preview.delete {
        let object_key = versions::version_key(&candidate.canonical_id, &candidate.content_hash)?;
        let bytes = backend.get(&object_key)?.with_context(|| {
            format!(
                "version `{}/{}` disappeared before deletion",
                candidate.canonical_id, candidate.content_hash
            )
        })?;
        backups.push((object_key, bytes));
    }

    let mut deleted_versions = Vec::with_capacity(preview.delete.len());
    for (index, candidate) in preview.delete.iter().enumerate() {
        let (object_key, _) = &backups[index];
        lock.ensure_held()?;
        if let Err(error) = backend.delete(object_key) {
            let mut restore_error = None;
            for (restore_key, restore_bytes) in backups.iter().take(index) {
                if let Err(restore) = backend.put(restore_key, restore_bytes) {
                    restore_error = Some(format!("{restore_key}: {restore:#}"));
                    break;
                }
            }
            return Err(match restore_error {
                Some(restore) => error.context(format!(
                    "failed to delete version `{object_key}`; restoring earlier versions also failed: {restore}"
                )),
                None => error.context("failed to delete version; earlier deletions were restored"),
            });
        }
        deleted_versions.push(candidate.clone());
    }
    let deleted_version_bytes = deleted_versions
        .iter()
        .map(|candidate| candidate.object_bytes)
        .fold(0_u64, u64::saturating_add);

    let mut deleted_orphans = Vec::with_capacity(preview.orphans.len());
    for orphan in &preview.orphans {
        lock.ensure_held()?;
        backend
            .delete(&orphan.key)
            .with_context(|| format!("failed to delete orphan object `{}`", orphan.key))?;
        deleted_orphans.push(orphan.clone());
    }
    let deleted_orphan_bytes = deleted_orphans
        .iter()
        .map(|orphan| orphan.bytes)
        .fold(0_u64, u64::saturating_add);
    let remaining_versions = backend.list(versions::VERSION_PREFIX)?.len();

    Ok(VersionCleanupReport {
        generation: preview.generation,
        session: preview.session,
        preview: preview.preview,
        applied: true,
        deleted_versions,
        deleted_version_bytes,
        deleted_orphans,
        deleted_orphan_bytes,
        remaining_versions,
        protection: preview.protection,
    })
}
