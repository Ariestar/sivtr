//! Push, pull, verification, and garbage collection.

use anyhow::bail;

use super::*;
use crate::studio::drive::policy::{self as drive_policy, AccountPolicy, EffectivePolicy};

/// Effective drive policies for every stored override, keyed by canonical id.
/// Legacy push, pull, and status resolve through the same table so an explicit
/// `drive_policy_set` row is never bypassed by an older command.
fn drive_effective_map(
    conn: &Connection,
    account: AccountPolicy,
) -> Result<HashMap<String, EffectivePolicy>> {
    let mut policies = HashMap::new();
    for stored in drive_policy::load_all_stored(conn)? {
        let effective = drive_policy::resolve_stored(Some(&stored), account);
        policies.insert(stored.canonical_id.clone(), effective);
    }
    Ok(policies)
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
pub struct SyncConflict {
    pub provider: String,
    pub session_id: String,
    pub kind: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPullReport {
    pub generation: u64,
    pub sessions_added: usize,
    pub sessions_unchanged: usize,
    pub records_added: usize,
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub conflict_details: Vec<SyncConflict>,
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

#[cfg(test)]
pub fn sync_push(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
) -> Result<SyncPushReport> {
    sync_push_excluding_with(conn, backend, key, device_id, &BTreeSet::new(), false)
}

pub(crate) fn cache_cloud_hashes(conn: &Connection, updates: &[(store::SessionRow, String, bool)]) {
    if let Err(error) = store::store_cloud_hashes(conn, updates) {
        crate::diagnostics::warn(format!("failed to cache cloud content hashes: {error:#}"));
    }
}

pub(crate) struct SessionContent {
    canonical: Vec<u8>,
    usage_events: Vec<crate::usage::UsageEvent>,
    content_hash: String,
    preview: String,
    attachments: Vec<crate::archive::session_log::StoredAttachment>,
}

pub(crate) struct SessionParts {
    records: Vec<WorkRecord>,
    canonical: Vec<u8>,
    usage_events: Vec<crate::usage::UsageEvent>,
    usage_json: Vec<u8>,
    attachments: Vec<crate::archive::session_log::StoredAttachment>,
    attachment_manifest: Vec<u8>,
}

pub(crate) fn load_session_parts(
    conn: &Connection,
    row: &store::SessionRow,
    include_attachments: bool,
) -> Result<SessionParts> {
    let records = store::load_records_by_key(conn, &row.provider, &row.session_id, BlobMode::Full)?
        .with_context(|| {
            format!(
                "archived session {}/{} disappeared",
                row.provider, row.session_id
            )
        })?;
    let canonical = canonical_jsonl(&records)?;
    let (usage_events, usage_json) = load_session_usage(conn, &row.provider, &row.session_id)?;
    let attachments = if include_attachments
        && crate::archive::session_log::session_attachment_bytes(conn, row.row_id)?
            <= crate::cloud::MAX_ATTACHMENT_BUNDLE_BYTES
    {
        crate::archive::session_log::load_session_attachments(conn, row.row_id)?
    } else {
        Vec::new()
    };
    let attachment_manifest = attachment_manifest(&attachments)?;
    Ok(SessionParts {
        records,
        canonical,
        usage_events,
        usage_json,
        attachments,
        attachment_manifest,
    })
}

pub(crate) fn load_session_content(
    conn: &Connection,
    row: &store::SessionRow,
    include_attachments: bool,
) -> Result<SessionContent> {
    let parts = load_session_parts(conn, row, include_attachments)?;
    let content_hash = session_hash_with(
        &parts.canonical,
        &parts.usage_json,
        &parts.attachment_manifest,
    );
    let preview = session_preview(&parts.records);
    Ok(SessionContent {
        canonical: parts.canonical,
        usage_events: parts.usage_events,
        content_hash,
        preview,
        attachments: parts.attachments,
    })
}

pub(crate) fn session_hash_for_row(
    conn: &Connection,
    row: &store::SessionRow,
    include_attachments: bool,
) -> Result<String> {
    let parts = load_session_parts(conn, row, include_attachments)?;
    Ok(session_hash_with(
        &parts.canonical,
        &parts.usage_json,
        &parts.attachment_manifest,
    ))
}

pub(crate) struct SessionTarget<'a> {
    pub session_id: &'a str,
    pub source_path: &'a str,
}

pub(crate) struct SessionEntryInput<'a> {
    pub target: SessionTarget<'a>,
    pub content_hash: String,
    pub usage_events: Vec<crate::usage::UsageEvent>,
    pub preview: String,
    pub record_count: usize,
    pub chunks: Vec<ChunkRef>,
    pub attachments: Vec<AttachmentEntry>,
}

pub(crate) fn session_entry(
    row: &store::SessionRow,
    input: SessionEntryInput<'_>,
) -> Result<SessionEntry> {
    let SessionEntryInput {
        target,
        content_hash,
        usage_events,
        preview,
        record_count,
        chunks,
        attachments,
    } = input;
    Ok(SessionEntry {
        provider: row.provider.clone(),
        session_id: target.session_id.to_string(),
        source_path: target.source_path.to_string(),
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
        attachments,
    })
}

pub(crate) fn session_metadata_equal(old: &SessionEntry, row: &store::SessionRow) -> bool {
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

pub(crate) fn mark_local_cloud_backed(conn: &Connection, sessions: &[SessionEntry]) -> Result<()> {
    let remote: HashMap<(String, String), (&str, bool)> = sessions
        .iter()
        .map(|entry| {
            (
                (entry.provider.clone(), entry.session_id.clone()),
                (entry.content_hash.as_str(), !entry.attachments.is_empty()),
            )
        })
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let mut keys = Vec::new();
    for row in store::list_session_rows(conn, None, None, None)? {
        let Some((remote_hash, include_attachments)) =
            remote.get(&(row.provider.clone(), row.session_id.clone()))
        else {
            continue;
        };
        // A catalog entry carries attachments only when they were uploaded.
        // The hash for that entry was computed without the attachment
        // manifest when the list is empty, so the same per-entry flag applies
        // to either a globally inclusive or a policy-stripped push.
        let local_hash = match store::cached_cloud_hash(&cache, &row, *include_attachments) {
            Some(hash) => hash.to_owned(),
            None => session_hash_for_row(conn, &row, *include_attachments)?,
        };
        if crate::archive::session_log::session_has_attachments(conn, row.row_id)? {
            // A text-only remote copy cannot restore this session fully, and
            // a dangling local reference is never a verified replica. Do not
            // mark the row cloud-backed, so retention/offload refuses to drop
            // local attachments, including zero-byte or missing references.
            if !*include_attachments
                || !crate::archive::session_log::session_attachments_complete(conn, row.row_id)?
            {
                continue;
            }
        }
        if local_hash == *remote_hash {
            keys.push((row.provider, row.session_id, row.content_revision));
        }
    }
    store::replace_cloud_backed(conn, &keys)?;
    Ok(())
}

pub(crate) fn reconcile_paths(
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

#[cfg(test)]
pub fn sync_push_excluding(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    excluded: &BTreeSet<(String, String)>,
) -> Result<SyncPushReport> {
    sync_push_excluding_with(conn, backend, key, device_id, excluded, false)
}

pub fn sync_push_excluding_with(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    excluded: &BTreeSet<(String, String)>,
    include_attachments: bool,
) -> Result<SyncPushReport> {
    // The daemon's automatic push obeys the same stored policy as
    // `drive_push`: local-only never uploads, auto-sync-off is skipped, and a
    // stripped session uploads text only. Rows without an override keep the
    // historical defaults (upload, include per account setting).
    let account = AccountPolicy::from_include_attachments(include_attachments);
    drive_policy::ensure_schema(conn)?;
    // Snapshot archive rows and Studio policies together before selecting
    // uploads. The immediate transaction blocks a concurrent fork from becoming
    // visible between the two reads, so its LocalOnly reservation is always
    // seen before its child row can be selected.
    let (rows, policies) = {
        let tx =
            rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
                .context("lock archive for cloud push selection")?;
        let rows = store::list_session_rows(&tx, None, None, None)?;
        let policies = drive_effective_map(&tx, account)?;
        tx.commit()
            .context("release cloud push selection snapshot")?;
        (rows, policies)
    };
    sync_push_rows_with(
        conn,
        backend,
        key,
        device_id,
        rows,
        |row| {
            !excluded.contains(&(row.provider.clone(), row.session_id.clone()))
                && policies
                    .get(&row.global_id)
                    .is_none_or(|policy| policy.auto_upload())
        },
        |row| {
            policies
                .get(&row.global_id)
                .map_or(include_attachments, |policy| policy.include_attachments())
        },
        false,
    )
}

/// Push only rows the caller selects, with a per-row attachment decision.
///
/// `strict_tombstones` makes a catalog deletion authoritative: a local copy
/// that still exists (even with different content) is never re-uploaded.
/// Ordinary push keeps the historical rule that changed local content may
/// recreate a deleted session.
#[allow(clippy::too_many_arguments)]
pub fn sync_push_selected_with<F, G>(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    include: F,
    include_attachments: G,
    strict_tombstones: bool,
) -> Result<SyncPushReport>
where
    F: Fn(&store::SessionRow) -> bool,
    G: Fn(&store::SessionRow) -> bool,
{
    let rows = store::list_session_rows(conn, None, None, None)?;
    sync_push_rows_with(
        conn,
        backend,
        key,
        device_id,
        rows,
        include,
        include_attachments,
        strict_tombstones,
    )
}

#[allow(clippy::too_many_arguments)]
fn sync_push_rows_with<F, G>(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    rows: Vec<store::SessionRow>,
    include: F,
    include_attachments: G,
    strict_tombstones: bool,
) -> Result<SyncPushReport>
where
    F: Fn(&store::SessionRow) -> bool,
    G: Fn(&store::SessionRow) -> bool,
{
    let _lock = acquire_cloud_lock(backend)?;
    let previous = read_catalog(backend, key)?;
    let mut sessions_by_key: BTreeMap<(String, String), SessionEntry> = previous
        .sessions
        .iter()
        .cloned()
        .map(|entry| ((entry.provider.clone(), entry.session_id.clone()), entry))
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let local_keys: HashSet<(String, String)> = rows
        .iter()
        .map(|row| (row.provider.clone(), row.session_id.clone()))
        .collect();
    let local_paths: HashMap<(String, String), (String, String)> = rows
        .iter()
        .filter(|row| !row.source_path.is_empty())
        .filter(|row| include(row))
        .map(|row| {
            (
                (row.provider.clone(), row.source_path.clone()),
                (row.provider.clone(), row.session_id.clone()),
            )
        })
        .collect();
    let mut tombstones: BTreeMap<(String, String), Tombstone> = previous
        .tombstones
        .iter()
        .cloned()
        .map(|tombstone| {
            (
                (tombstone.provider.clone(), tombstone.session_id.clone()),
                tombstone,
            )
        })
        .collect();
    let mut removed_keys = HashSet::new();
    for key in reconcile_paths(&mut sessions_by_key, &local_keys, &local_paths) {
        if let Some(entry) = previous
            .sessions
            .iter()
            .find(|entry| entry.provider == key.0 && entry.session_id == key.1)
        {
            tombstones.insert(
                key.clone(),
                Tombstone {
                    provider: key.0.clone(),
                    session_id: key.1.clone(),
                    content_hash: entry.content_hash.clone(),
                    removed_at: now_rfc3339(),
                },
            );
        }
        removed_keys.insert(key);
    }

    let mut chunks_uploaded = 0usize;
    let mut chunks_reused = 0usize;
    let mut bytes_uploaded = 0u64;
    let mut sessions_written = 0usize;
    let mut cache_updates = Vec::new();

    for row in rows {
        let map_key = (row.provider.clone(), row.session_id.clone());
        if !include(&row) {
            continue;
        }
        if strict_tombstones && tombstones.contains_key(&map_key) {
            continue;
        }
        let include_attachments = include_attachments(&row);
        if include_attachments {
            let attachment_bytes =
                crate::archive::session_log::session_attachment_bytes(conn, row.row_id)?;
            if attachment_bytes > crate::cloud::MAX_ATTACHMENT_BUNDLE_BYTES {
                crate::diagnostics::warn(format!(
                    "skipping {}/{}: attachments are {} MiB, over the {} MiB cloud limit",
                    row.provider,
                    row.session_id,
                    attachment_bytes / (1024 * 1024),
                    crate::cloud::MAX_ATTACHMENT_BUNDLE_BYTES / (1024 * 1024)
                ));
                continue;
            }
        }
        let old = sessions_by_key.get(&map_key).cloned();
        let cached = store::cached_cloud_hash(&cache, &row, include_attachments)
            .map(str::to_owned)
            .filter(|_| {
                old.as_ref()
                    .is_some_and(|old| !old.attachments.is_empty() == include_attachments)
            });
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
                let loaded = load_session_content(conn, &row, include_attachments)?;
                let hash = loaded.content_hash.clone();
                cache_updates.push((row.clone(), hash.clone(), include_attachments));
                content = Some(loaded);
                hash
            }
        };

        if let Some(tombstone) = tombstones.get(&map_key) {
            if strict_tombstones || tombstone.content_hash == content_hash {
                // The remote deletion is newer than this local copy; do not
                // resurrect the session.
                continue;
            }
            tombstones.remove(&map_key);
        }

        let content_matches_old = old
            .as_ref()
            .is_some_and(|old| old.content_hash == content_hash);
        // Compare while holding the catalog lock. A second device must not
        // overwrite a head it never pulled, even during a manual sync.
        if strict_tombstones && !content_matches_old {
            if let Some(remote) = &old {
                let head = drive_policy::head(conn, &row.global_id)?;
                if !head.is_some_and(|(hash, _)| hash == remote.content_hash) {
                    crate::diagnostics::warn(format!(
                        "{}/{} has a different cloud head; pull and resolve before pushing",
                        row.provider, row.session_id
                    ));
                    continue;
                }
            }
        }
        if content_matches_old
            && session_metadata_equal(
                old.as_ref().context("cached cloud session disappeared")?,
                &row,
            )
        {
            continue;
        }

        let (usage_events, preview, chunks, attachments) = if content_matches_old {
            let old = old.as_ref().context("cached cloud session disappeared")?;
            (
                old.usage_events.clone(),
                old.preview.clone(),
                old.chunks.clone(),
                old.attachments.clone(),
            )
        } else {
            let content = match content {
                Some(content) => content,
                None => load_session_content(conn, &row, include_attachments)?,
            };
            let session_key = session_key(key, &row.provider, &row.session_id);
            let chunks = upload_chunks(
                backend,
                &session_key,
                &row.session_id,
                &content.canonical,
                &mut chunks_uploaded,
                &mut chunks_reused,
                &mut bytes_uploaded,
            )?;
            let attachments = upload_attachments(
                backend,
                &session_key,
                &row.session_id,
                &content.attachments,
                &mut chunks_uploaded,
                &mut chunks_reused,
                &mut bytes_uploaded,
            )?;
            (content.usage_events, content.preview, chunks, attachments)
        };
        sessions_written += 1;
        sessions_by_key.insert(
            map_key,
            session_entry(
                &row,
                SessionEntryInput {
                    target: SessionTarget {
                        session_id: &row.session_id,
                        source_path: &row.source_path,
                    },
                    content_hash,
                    usage_events,
                    preview,
                    record_count: usize::try_from(row.record_count)
                        .context("archived session record count is negative")?,
                    chunks,
                    attachments,
                },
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
        tombstones: tombstones.into_values().collect(),
    };
    let plaintext = compress(
        &serde_json::to_vec(&manifest).context("Failed to serialize cloud catalog")?,
        ChunkCodec::Zstd,
    )?;
    let envelope = encrypt(&plaintext, key, &manifest_aad())?;
    backend.put(CATALOG_KEY, &envelope)?;
    mark_local_cloud_backed(conn, &manifest.sessions).with_context(|| {
        "catalog publication succeeded but the local cloud-backed marker update failed"
    })?;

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
    let ignored = store::ignored_keys(conn)?;
    // Automatic pull skips sessions an explicit policy keeps off automatic
    // sync; an explicit `drive_pull` with mode `all` is the manual override.
    let policies = drive_effective_map(conn, AccountPolicy::default())?;
    let mut entries = Vec::new();
    for entry in sessions_in_scope(&manifest, scope) {
        let map_key = (entry.provider.clone(), entry.session_id.clone());
        if offloaded.contains(&map_key) || ignored.contains(&map_key) {
            continue;
        }
        let canonical_id = crate::record::global_session_id_for(&entry.provider, &entry.session_id);
        if policies
            .get(&canonical_id)
            .is_some_and(|policy| !policy.auto_upload())
        {
            continue;
        }
        let session_key = session_key(key, &entry.provider, &entry.session_id);
        entries.push((entry, session_key));
    }
    pull_entries(conn, backend, manifest.generation, entries)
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
    let entries: Vec<(SessionEntry, [u8; 32])> = manifest
        .sessions
        .iter()
        .filter(|entry| entry.provider == provider && entry.session_id == session_id)
        .map(|entry| {
            let key = session_key(key, &entry.provider, &entry.session_id);
            (entry.clone(), key)
        })
        .collect();
    ensure!(
        !entries.is_empty(),
        "session {provider}/{session_id} was not found in the cloud catalog"
    );
    pull_entries(conn, backend, manifest.generation, entries)
}

/// Pull exactly the selected `(provider, session_id)` entries. Used by
/// per-session policy and selective sync; the caller owns the policy
/// decisions. Conflicts are reported and never overwrite local content.
pub fn sync_pull_selected(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    selected: &BTreeSet<(String, String)>,
) -> Result<SyncPullReport> {
    let manifest = read_catalog(backend, key)?;
    ensure!(
        manifest.generation > 0,
        "no cloud catalog exists at this remote"
    );
    if selected.is_empty() {
        return Ok(SyncPullReport {
            generation: manifest.generation,
            sessions_added: 0,
            sessions_unchanged: 0,
            records_added: 0,
            conflicts: Vec::new(),
            conflict_details: Vec::new(),
        });
    }
    let entries: Vec<(SessionEntry, [u8; 32])> = manifest
        .sessions
        .iter()
        .filter(|entry| selected.contains(&(entry.provider.clone(), entry.session_id.clone())))
        .map(|entry| {
            let session_key = session_key(key, &entry.provider, &entry.session_id);
            (entry.clone(), session_key)
        })
        .collect();
    ensure!(
        entries.len() == selected.len(),
        "cloud catalog is missing {} of {} selected session(s); run `sivtr sync now` or refresh the catalog",
        selected.len() - entries.len(),
        selected.len()
    );
    pull_entries(conn, backend, manifest.generation, entries)
}

/// Overwrite one local session with the remote copy. Used by an explicit
/// `take-remote` conflict resolution, not by ordinary pulls.
pub fn take_remote_session(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    provider: &str,
    session_id: &str,
) -> Result<SyncPullReport> {
    let manifest = read_catalog(backend, key)?;
    let entry = manifest
        .sessions
        .iter()
        .find(|entry| entry.provider == provider && entry.session_id == session_id)
        .with_context(|| format!("{provider}/{session_id} is not in the cloud catalog"))?;
    let entry_key = session_key(key, provider, session_id);
    let json = download_session(backend, &entry_key, entry)?;
    let records = parse_jsonl(&json, session_id)?;
    ensure!(
        records.len() == entry.record_count,
        "cloud session {provider}/{session_id} declares {} records but contains {}",
        entry.record_count,
        records.len()
    );
    ensure!(
        session_hash(&json, &serde_json::to_vec(&entry.usage_events)?) == entry.content_hash,
        "cloud session {provider}/{session_id} content hash mismatch"
    );
    let workspace_key = entry.workspace_key.clone();
    let (_, row) = store::upsert_cloud_backed(
        conn,
        &SessionUpsert {
            provider,
            session_id,
            source_path: Path::new(&entry.source_path),
            cwd: entry.cwd.as_deref(),
            workspace_key: &workspace_key,
            title: entry.title.as_deref(),
            stamp: (0, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &entry.usage_events,
        },
    )?;
    if entry.starred {
        store::set_session_starred(conn, provider, session_id, true)?;
    }
    store::store_cloud_hashes(
        conn,
        &[(
            row,
            entry.content_hash.clone(),
            !entry.attachments.is_empty(),
        )],
    )?;
    Ok(SyncPullReport {
        generation: manifest.generation,
        sessions_added: 1,
        sessions_unchanged: 0,
        records_added: records.len(),
        conflicts: Vec::new(),
        conflict_details: Vec::new(),
    })
}

/// Delete one session from the catalog and local archive, recording a
/// tombstone so a stale local copy cannot resurrect it on the next push.
pub fn delete_remote_session(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    provider: &str,
    session_id: &str,
) -> Result<bool> {
    let _lock = acquire_cloud_lock(backend)?;
    let mut catalog = read_catalog(backend, key)?;
    let Some(entry) = catalog
        .sessions
        .iter()
        .find(|entry| entry.provider == provider && entry.session_id == session_id)
        .cloned()
    else {
        return Ok(false);
    };
    catalog
        .sessions
        .retain(|entry| !(entry.provider == provider && entry.session_id == session_id));
    catalog.tombstones.push(Tombstone {
        provider: provider.to_string(),
        session_id: session_id.to_string(),
        content_hash: entry.content_hash,
        removed_at: now_rfc3339(),
    });
    catalog.generation = catalog.generation.saturating_add(1);
    catalog.created_at = now_rfc3339();
    let plaintext = compress(
        &serde_json::to_vec(&catalog).context("Failed to serialize catalog after delete")?,
        ChunkCodec::Zstd,
    )?;
    let envelope = encrypt(&plaintext, key, &manifest_aad())?;
    backend.put(CATALOG_KEY, &envelope)?;
    conn.execute(
        "DELETE FROM sessions WHERE id IN
             (SELECT id FROM sessions_native WHERE provider = ?1 AND session_id = ?2)",
        rusqlite::params![provider, session_id],
    )
    .context("Failed to delete the local session after removing the remote entry")?;
    store::clear_offloaded(conn, provider, session_id)?;
    Ok(true)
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
    let has_local_attachments =
        crate::archive::session_log::session_has_attachments(conn, row.row_id)?;
    // Older offload entry points (CLI/web/daemon session lifecycle) call this
    // verifier without consulting drive policy. An explicit stored override
    // still blocks them; rows without an override keep the historical rule.
    let (stored, effective) =
        drive_policy::effective(conn, &row.global_id, AccountPolicy::default())?;
    if stored.is_some() {
        if let Some(reason) = effective.offload_block(has_local_attachments) {
            bail!("session {provider}/{session_id} {reason}");
        }
    }
    let include_attachments = !entry.attachments.is_empty();
    ensure!(
        session_hash_for_row(conn, &row, include_attachments)? == entry.content_hash,
        "session {provider}/{session_id} has local changes not uploaded; run `sivtr sync now` first"
    );
    if has_local_attachments {
        ensure!(
            crate::archive::session_log::session_attachments_complete(conn, row.row_id)?,
            "session {provider}/{session_id} has attachment references without stored payloads; refusing to offload"
        );
        ensure!(
            include_attachments,
            "session {provider}/{session_id} has attachment payloads that are not in the cloud copy; refusing to offload"
        );
    }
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
    for attachment in &entry.attachments {
        for chunk in &attachment.chunks {
            let object_key = chunk_key(&chunk.hash, &scope_id)?;
            ensure!(
                backend.get(&object_key)?.is_some(),
                "remote attachment chunk {} for {provider}/{session_id} is missing; refusing to offload",
                chunk.hash
            );
        }
    }
    Ok(())
}

fn pull_entries(
    conn: &Connection,
    backend: &dyn CloudBackend,
    generation: u64,
    entries: Vec<(SessionEntry, [u8; 32])>,
) -> Result<SyncPullReport> {
    pull_entries_replacing(conn, backend, generation, entries, &BTreeSet::new())
}

fn pull_entries_replacing(
    conn: &Connection,
    backend: &dyn CloudBackend,
    generation: u64,
    entries: Vec<(SessionEntry, [u8; 32])>,
    replace: &BTreeSet<(String, String)>,
) -> Result<SyncPullReport> {
    let mut added = 0usize;
    let mut unchanged = 0usize;
    let mut records_added = 0usize;
    let mut conflicts = Vec::new();
    let mut conflict_details = Vec::new();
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

    for (entry, entry_key) in &entries {
        let map_key = (entry.provider.clone(), entry.session_id.clone());
        let replace_session = replace.contains(&map_key);
        let include_attachments = !entry.attachments.is_empty();
        if let Some(row) = local_rows.get(&map_key) {
            let local_hash = match store::cached_cloud_hash(&cache, row, include_attachments) {
                Some(hash) => hash.to_owned(),
                None => {
                    let hash = session_hash_for_row(conn, row, include_attachments)?;
                    cache_updates.push((row.clone(), hash.clone(), include_attachments));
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
                continue;
            }
            if !replace_session {
                let message = format!("{}/{} differs locally", entry.provider, entry.session_id);
                conflicts.push(message.clone());
                conflict_details.push(SyncConflict {
                    provider: entry.provider.clone(),
                    session_id: entry.session_id.clone(),
                    kind: "content",
                    message,
                });
                continue;
            }
        }

        let path_key = (entry.provider.clone(), entry.source_path.clone());
        if let Some(existing) = local_paths.get(&path_key) {
            let message = format!(
                "{}/{} source path is already archived as {}/{}",
                entry.provider, entry.session_id, existing.0, existing.1
            );
            conflicts.push(message.clone());
            conflict_details.push(SyncConflict {
                provider: entry.provider.clone(),
                session_id: entry.session_id.clone(),
                kind: "path",
                message,
            });
            continue;
        }

        let json = download_session(backend, entry_key, entry)?;
        let attachments = if !entry.attachments.is_empty() || replace_session {
            download_attachments(backend, entry_key, entry)?
        } else {
            Vec::new()
        };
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
            session_hash_with(
                &json,
                &serde_json::to_vec(&entry.usage_events)?,
                &attachment_manifest_for_entry(entry)?,
            ) == entry.content_hash,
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
        if !attachments.is_empty() || replace_session {
            crate::archive::session_log::replace_session_attachments(
                conn,
                row.row_id,
                &attachments,
            )?;
        }
        cache_updates.push((row.clone(), entry.content_hash.clone(), include_attachments));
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
        conflict_details,
    })
}

pub fn sync_pull_capability(
    conn: &Connection,
    backend: &dyn CloudBackend,
    capability_id: &str,
    payload: &CapabilityPayload,
) -> Result<SyncPullReport> {
    let capability = read_capability(backend, capability_id)?
        .with_context(|| format!("capability `{capability_id}` was revoked"))?;
    ensure_capability_active(&capability)?;
    let entries = payload
        .sessions
        .iter()
        .map(|scoped| (scoped.entry.clone(), scoped.session_key))
        .collect();
    let replace = crate::share::attached::load_sessions()?;
    pull_entries_replacing(conn, backend, 0, entries, &replace)
}

#[derive(Debug, Clone, Serialize)]
pub struct RekeyReport {
    pub sessions: usize,
    pub chunks_uploaded: usize,
    pub chunks_reused: usize,
    pub bytes_uploaded: u64,
    pub generation: u64,
}

pub struct RekeyOutcome {
    pub report: RekeyReport,
    /// Previous encrypted catalog, for rollback if the caller cannot install
    /// the new key file.
    pub previous_catalog: Option<Vec<u8>>,
}

/// Re-encrypt every catalog session and chunk under `new_key`. The old catalog
/// stays in place until the new catalog is published; the caller owns the key
/// file swap and can roll back with [`restore_catalog`].
pub fn rekey(
    backend: &dyn CloudBackend,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
) -> Result<RekeyOutcome> {
    let _lock = acquire_cloud_lock(backend)?;
    // Version history and studio replicas are encrypted with the current
    // library key and keyed by material derived from it. Rewriting only the
    // catalog and chunks would leave those objects undecryptable, so refuse
    // instead of silently orphaning or losing them.
    ensure!(
        backend.list(super::versions::VERSION_PREFIX)?.is_empty(),
        "cloud version history exists under `{}`; rekey would leave those objects \
         undecryptable. Remove the published versions or keep the current key.",
        super::versions::VERSION_PREFIX
    );
    ensure!(
        backend.list(crate::studio::replica::PREFIX)?.is_empty(),
        "encrypted studio replicas exist under `{}`; rekey would orphan \
         them. Remove or re-push them under the current key first.",
        crate::studio::replica::PREFIX
    );
    ensure!(
        backend
            .list(crate::studio::replica::SNAPSHOT_PREFIX)?
            .is_empty(),
        "encrypted studio replica metadata exists under `{}`; rekey would \
         orphan those snapshots. Remove them or keep the current key.",
        crate::studio::replica::SNAPSHOT_PREFIX
    );
    let catalog = read_catalog(backend, old_key)?;
    let previous_catalog = backend.get(CATALOG_KEY)?;
    let mut chunks_uploaded = 0usize;
    let mut chunks_reused = 0usize;
    let mut bytes_uploaded = 0u64;
    let mut entries = Vec::with_capacity(catalog.sessions.len());
    let tombstones = catalog.tombstones.clone();

    for mut entry in catalog.sessions {
        let old_session_key = session_key(old_key, &entry.provider, &entry.session_id);
        let new_session_key = session_key(new_key, &entry.provider, &entry.session_id);
        let mut jsonl = Vec::new();
        for chunk in &entry.chunks {
            let object_key = chunk_key(
                &chunk.hash,
                &chunk_scope(&old_session_key, &entry.session_id),
            )?;
            let envelope = backend
                .get(&object_key)?
                .with_context(|| format!("cloud chunk {} is missing", chunk.hash))?;
            jsonl.extend_from_slice(&decode_chunk(
                &envelope,
                &old_session_key,
                &entry.session_id,
                &chunk.hash,
                ChunkCodec::Zstd,
            )?);
        }
        let usage_json = serde_json::to_vec(&entry.usage_events)?;
        ensure!(
            session_hash_with(&jsonl, &usage_json, &attachment_manifest_for_entry(&entry)?,)
                == entry.content_hash,
            "cloud session {}/{} failed its content hash before rekey",
            entry.provider,
            entry.session_id
        );
        entry.chunks = upload_chunks(
            backend,
            &new_session_key,
            &entry.session_id,
            &jsonl,
            &mut chunks_uploaded,
            &mut chunks_reused,
            &mut bytes_uploaded,
        )?;
        let session_id = entry.session_id.clone();
        let old_scope = chunk_scope(&old_session_key, &session_id);
        for attachment in &mut entry.attachments {
            let stored = decode_attachment_payload(
                &old_session_key,
                &session_id,
                attachment,
                ChunkCodec::Zstd,
                |hash| backend.get(&chunk_key(hash, &old_scope)?),
            )?;
            attachment.chunks = upload_chunks(
                backend,
                &new_session_key,
                &session_id,
                &stored.data,
                &mut chunks_uploaded,
                &mut chunks_reused,
                &mut bytes_uploaded,
            )?;
        }
        entries.push(entry);
    }

    let manifest = Catalog {
        schema_version: SCHEMA_VERSION,
        device_id: catalog.device_id,
        generation: catalog.generation.saturating_add(1),
        created_at: now_rfc3339(),
        sessions: entries,
        tombstones,
    };
    let plaintext = compress(
        &serde_json::to_vec(&manifest).context("Failed to serialize rekeyed catalog")?,
        ChunkCodec::Zstd,
    )?;
    let envelope = encrypt(&plaintext, new_key, &manifest_aad())?;
    backend.put(CATALOG_KEY, &envelope)?;
    Ok(RekeyOutcome {
        report: RekeyReport {
            sessions: manifest.sessions.len(),
            chunks_uploaded,
            chunks_reused,
            bytes_uploaded,
            generation: manifest.generation,
        },
        previous_catalog,
    })
}

/// Restore the catalog captured before [`rekey`]. Used when the new key file
/// cannot be installed.
pub fn restore_catalog(backend: &dyn CloudBackend, previous: Option<&[u8]>) -> Result<()> {
    match previous {
        Some(bytes) => backend.put(CATALOG_KEY, bytes),
        None => backend.delete(CATALOG_KEY),
    }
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
    let policies = drive_effective_map(conn, AccountPolicy::default())?;
    for row in store::list_session_rows(conn, None, None, None)? {
        let map_key = (row.provider.clone(), row.session_id.clone());
        if keep.contains(&map_key) {
            continue;
        }
        let Some(entry) = manifest.get(&map_key) else {
            continue;
        };
        let has_local_attachments =
            crate::archive::session_log::session_has_attachments(conn, row.row_id)?;
        // An explicit policy keeps the local copy: reuse the same eligibility
        // rule as retention and explicit offload.
        if policies
            .get(&row.global_id)
            .is_some_and(|policy| !policy.may_offload(has_local_attachments))
        {
            continue;
        }
        let include_attachments = !entry.attachments.is_empty();
        let local_hash = session_hash_for_row(conn, &row, include_attachments)?;
        if local_hash != entry.content_hash {
            crate::diagnostics::warn(format!(
                "reclaim kept {}/{}: local changes are not in the cloud copy",
                row.provider, row.session_id
            ));
            continue;
        }
        if has_local_attachments {
            if !include_attachments {
                crate::diagnostics::warn(format!(
                    "reclaim kept {}/{}: attachment payloads are not in the cloud copy",
                    row.provider, row.session_id
                ));
                continue;
            }
            if !crate::archive::session_log::session_attachments_complete(conn, row.row_id)? {
                crate::diagnostics::warn(format!(
                    "reclaim kept {}/{}: attachment references are incomplete",
                    row.provider, row.session_id
                ));
                continue;
            }
        }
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
        for attachment in &entry.attachments {
            for chunk in &attachment.chunks {
                let object_key = chunk_key(&chunk.hash, &scope_id)?;
                ensure!(
                    backend.get(&object_key)?.is_some(),
                    "remote attachment chunk {} for {}/{} is missing; refusing to reclaim",
                    chunk.hash,
                    entry.provider,
                    entry.session_id
                );
            }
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
            let bytes = decode_chunk(
                &envelope,
                &session_key,
                &entry.session_id,
                &chunk.hash,
                ChunkCodec::Zstd,
            )?;
            session_bytes.extend_from_slice(&bytes);
            chunks_checked += 1;
            bytes_verified += bytes.len() as u64;
        }
        ensure!(
            session_hash_with(
                &session_bytes,
                &serde_json::to_vec(&entry.usage_events)?,
                &attachment_manifest_for_entry(entry)?,
            ) == entry.content_hash,
            "cloud session {}/{} content hash mismatch",
            entry.provider,
            entry.session_id
        );
        for attachment in &entry.attachments {
            let stored = decode_attachment_payload(
                &session_key,
                &entry.session_id,
                attachment,
                ChunkCodec::Zstd,
                |hash| {
                    let object_key = chunk_key(hash, &scope)?;
                    backend.get(&object_key)
                },
            )?;
            chunks_checked += attachment.chunks.len();
            bytes_verified += stored.data.len() as u64;
        }
    }
    Ok(VerifyReport {
        generation: manifest.generation,
        sessions: manifest.sessions.len(),
        chunks_checked,
        bytes_verified,
    })
}

#[cfg(test)]
pub fn sync_status(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<SyncStatus> {
    sync_status_with(conn, backend, key, false)
}

pub fn sync_status_with(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    include_attachments: bool,
) -> Result<SyncStatus> {
    let manifest = read_catalog(backend, key)?;
    let remote: HashMap<(&str, &str), &SessionEntry> = manifest
        .sessions
        .iter()
        .map(|entry| ((entry.provider.as_str(), entry.session_id.as_str()), entry))
        .collect();
    let cache = store::cloud_hash_map(conn)?;
    let policies = drive_effective_map(
        conn,
        AccountPolicy::from_include_attachments(include_attachments),
    )?;
    let mut missing = Vec::new();
    let mut changed = Vec::new();
    let mut local_sessions = 0usize;
    let mut cache_updates = Vec::new();

    for row in store::list_session_rows(conn, None, None, None)? {
        local_sessions += 1;
        let label = format!("{}/{}", row.provider, row.session_id);
        let effective = policies.get(&row.global_id);
        let Some(entry) = remote.get(&(row.provider.as_str(), row.session_id.as_str())) else {
            // A local-only or auto-sync-off session is intentionally absent
            // from the cloud; that is policy, not a missing upload.
            if effective.is_none_or(|policy| policy.auto_upload()) {
                missing.push(label);
            }
            continue;
        };
        let include_attachments =
            effective.map_or(include_attachments, |policy| policy.include_attachments());
        let content_hash = match store::cached_cloud_hash(&cache, &row, include_attachments) {
            Some(hash) => hash.to_owned(),
            None => {
                let hash = session_hash_for_row(conn, &row, include_attachments)?;
                cache_updates.push((row.clone(), hash.clone(), include_attachments));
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
        for chunk in entry.chunks.iter().chain(
            entry
                .attachments
                .iter()
                .flat_map(|attachment| attachment.chunks.iter()),
        ) {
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

pub(crate) fn chunk_keys_for_entry(
    entry: &SessionEntry,
    session_key: &[u8; 32],
) -> Result<Vec<String>> {
    let scope = chunk_scope(session_key, &entry.session_id);
    entry
        .chunks
        .iter()
        .chain(
            entry
                .attachments
                .iter()
                .flat_map(|attachment| attachment.chunks.iter()),
        )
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
    // Published version history stays readable: every version manifest and
    // every chunk an older copy references is protected. A corrupt manifest
    // aborts collection instead of deleting data an old version needs.
    referenced.extend(
        super::versions::protected_object_keys(backend, key)
            .context("refusing to garbage collect because version history is unreadable")?,
    );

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

pub(crate) fn load_session_usage(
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

pub(crate) fn upload_chunks(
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
                match std::thread::Builder::new().spawn_scoped(threads, move || {
                    prepare_chunk(key, session_id, piece, ChunkCodec::Zstd)
                }) {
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

fn upload_attachments(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    session_id: &str,
    attachments: &[crate::archive::session_log::StoredAttachment],
    uploaded: &mut usize,
    reused: &mut usize,
    bytes_uploaded: &mut u64,
) -> Result<Vec<AttachmentEntry>> {
    let mut entries = Vec::with_capacity(attachments.len());
    let scope = chunk_scope(key, session_id);
    for attachment in attachments {
        let (entry, envelopes) = crate::cloud::pack_attachment(attachment, |piece| {
            prepare_chunk(key, session_id, piece, ChunkCodec::Zstd)
        })?;
        for (hash, envelope) in envelopes {
            let object_key = chunk_key(&hash, &scope)?;
            if backend.put_if_absent(&object_key, &envelope)? {
                *uploaded += 1;
                *bytes_uploaded += envelope.len() as u64;
            } else {
                *reused += 1;
            }
        }
        entries.push(entry);
    }
    Ok(entries)
}

pub(crate) fn download_session(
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
        output.extend_from_slice(&decode_chunk(
            &envelope,
            key,
            &entry.session_id,
            &chunk.hash,
            ChunkCodec::Zstd,
        )?);
    }
    Ok(output)
}

pub(crate) fn decode_attachment_payload(
    key: &[u8; 32],
    session_id: &str,
    attachment: &AttachmentEntry,
    codec: ChunkCodec,
    mut load: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<crate::archive::session_log::StoredAttachment> {
    let mut data = Vec::new();
    for chunk in &attachment.chunks {
        let envelope = load(&chunk.hash)?
            .with_context(|| format!("attachment chunk {} is missing", chunk.hash))?;
        data.extend_from_slice(&decode_chunk(
            &envelope,
            key,
            session_id,
            &chunk.hash,
            codec,
        )?);
    }
    ensure!(
        data.len() as u64 == attachment.bytes,
        "attachment {} declares {} bytes but contains {}",
        attachment.hash,
        attachment.bytes,
        data.len()
    );
    ensure!(
        sha256_hex(&data) == attachment.hash,
        "attachment {} hash mismatch",
        attachment.hash
    );
    Ok(crate::archive::session_log::StoredAttachment {
        hash: attachment.hash.clone(),
        media_type: attachment.media_type.clone(),
        name: attachment.name.clone(),
        at: attachment.at.clone(),
        data,
    })
}

pub(crate) fn download_attachments(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    entry: &SessionEntry,
) -> Result<Vec<crate::archive::session_log::StoredAttachment>> {
    let scope = chunk_scope(key, &entry.session_id);
    let mut attachments = Vec::with_capacity(entry.attachments.len());
    for attachment in &entry.attachments {
        attachments.push(decode_attachment_payload(
            key,
            &entry.session_id,
            attachment,
            ChunkCodec::Zstd,
            |hash| {
                let object_key = chunk_key(hash, &scope)?;
                backend.get(&object_key)
            },
        )?);
    }
    Ok(attachments)
}
