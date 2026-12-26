//! Cloud settings and initialization services shared by the CLI, daemon and
//! web adapters. Thread replication lives in `crate::thread::sync`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde::Serialize;

use super::{
    attachment_manifest_for_entry, chunk_key, chunk_scope, create_library_key,
    create_recipient_key, decode_attachment_payload, decode_chunk, ensure_capability_active,
    load_recipient_key, load_settings, now_rfc3339, read_capability, recipient_public_key,
    register_public_key, save_settings, session_hash_with, settings_path, CapabilityPayload,
    ChunkCodec, CloudBackend, CloudSettings, SessionEntry,
};
use crate::archive::store;

/// Last automatic sync outcome written by the daemon capture loop.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AutoSyncStatus {
    pub last_attempt: Option<String>,
    pub last_success: Option<String>,
    pub last_error: Option<String>,
    pub next_retry: Option<String>,
}

const AUTO_SYNC_ATTEMPT: &str = "cloud_auto_last_attempt";
const AUTO_SYNC_SUCCESS: &str = "cloud_auto_last_success";
const AUTO_SYNC_ERROR: &str = "cloud_auto_last_error";
const AUTO_SYNC_NEXT_RETRY: &str = "cloud_auto_next_retry";

/// Record one automatic cloud pass. A success clears the error and retry time.
pub fn record_auto_sync(
    conn: &Connection,
    error: Option<&str>,
    next_retry: Option<&str>,
) -> Result<()> {
    let now = now_rfc3339();
    crate::archive::store::meta_set(conn, AUTO_SYNC_ATTEMPT, &now)?;
    match error {
        Some(error) => {
            crate::archive::store::meta_set(conn, AUTO_SYNC_ERROR, error)?;
            crate::archive::store::meta_set(
                conn,
                AUTO_SYNC_NEXT_RETRY,
                next_retry.unwrap_or_default(),
            )?;
        }
        None => {
            crate::archive::store::meta_set(conn, AUTO_SYNC_SUCCESS, &now)?;
            crate::archive::store::meta_delete(conn, AUTO_SYNC_ERROR)?;
            crate::archive::store::meta_delete(conn, AUTO_SYNC_NEXT_RETRY)?;
        }
    }
    Ok(())
}

pub fn auto_sync_status(conn: &Connection) -> Result<AutoSyncStatus> {
    Ok(AutoSyncStatus {
        last_attempt: crate::archive::store::meta_get(conn, AUTO_SYNC_ATTEMPT)?,
        last_success: crate::archive::store::meta_get(conn, AUTO_SYNC_SUCCESS)?,
        last_error: crate::archive::store::meta_get(conn, AUTO_SYNC_ERROR)?,
        next_retry: crate::archive::store::meta_get(conn, AUTO_SYNC_NEXT_RETRY)?,
    })
}

/// Resolve settings with optional CLI/web overrides. Returns `None` when this
/// home has no `cloud.toml`, letting read-only callers render an uninitialized
/// state instead of failing.
pub fn settings_with_optional_overrides(
    remote_override: Option<&str>,
    key_file: Option<&str>,
) -> Result<Option<CloudSettings>> {
    let Some(mut settings) = load_settings()? else {
        return Ok(None);
    };
    if let Some(remote) = remote_override {
        settings.remote = remote.to_string();
    }
    if let Some(key_file) = key_file {
        settings.key_file = key_file.into();
    }
    Ok(Some(settings))
}

/// Resolve cloud settings with optional CLI/web overrides. A missing
/// `cloud.toml` is an error; callers deciding whether cloud sync is optional
/// should call [`settings_with_optional_overrides`] or [`load_settings`].
pub fn settings_with_overrides(
    remote_override: Option<&str>,
    key_file: Option<&str>,
) -> Result<CloudSettings> {
    settings_with_optional_overrides(remote_override, key_file)?
        .context("cloud sync is not initialized; run `sivtr sync init`")
}

/// Resolve settings for a share command. A fresh home may pass `--remote`
/// without running `sync init`; share register/attach only need the remote.
pub fn settings_for_share(remote_override: Option<&str>) -> Result<CloudSettings> {
    let mut settings = load_settings()?.unwrap_or(CloudSettings {
        remote: String::new(),
        key_file: PathBuf::new(),
        credential_profile: None,
        s3_region: None,
        s3_endpoint: None,
        include_attachments: true,
    });
    if let Some(remote) = remote_override {
        settings.remote = remote.to_string();
    }
    ensure!(
        !settings.remote.is_empty(),
        "cloud sync is not initialized; run `sivtr sync init` or pass --remote"
    );
    Ok(settings)
}

/// Initialize the local library key and device public key, then persist the
/// settings. The caller supplies an already-constructed backend.
pub fn init(settings: &CloudSettings, backend: &dyn CloudBackend, device_id: &str) -> Result<()> {
    ensure!(
        load_settings()?.is_none(),
        "cloud sync is already initialized; remove {}",
        settings_path().display()
    );
    create_library_key(&settings.key_file)?;
    let recipient_path = crate::workspace::home_dir().join("recipient.key");
    let recipient_secret = if recipient_path.exists() {
        load_recipient_key(&recipient_path)?
    } else {
        create_recipient_key(&recipient_path)?
    };
    register_public_key(backend, device_id, &recipient_public_key(&recipient_secret))?;
    save_settings(settings)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncConflict {
    pub provider: String,
    pub session_id: String,
    pub kind: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncPullReport {
    pub generation: u64,
    pub sessions_added: usize,
    pub sessions_unchanged: usize,
    pub records_added: usize,
    pub conflicts: Vec<String>,
    pub conflict_details: Vec<SyncConflict>,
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

fn download_attachments(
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

/// Hydrate one scoped capability payload into the local archive as captured
/// import records. This is the receiving side of device snapshot shares; the
/// disclosed records are later materialized into Threads by migration.
pub fn sync_pull_capability(
    conn: &Connection,
    backend: &dyn CloudBackend,
    capability_id: &str,
    payload: &CapabilityPayload,
) -> Result<SyncPullReport> {
    let capability = read_capability(backend, capability_id)?
        .with_context(|| format!("capability `{capability_id}` was revoked"))?;
    ensure_capability_active(&capability)?;
    let replace: BTreeSet<(String, String)> = crate::share::attached::load_sessions()?;
    let mut report = SyncPullReport::default();
    for scoped in &payload.sessions {
        let entry = &scoped.entry;
        let map_key = (entry.provider.clone(), entry.session_id.clone());
        if store::session_row_by_key(conn, &entry.provider, &entry.session_id)?.is_some()
            && !replace.contains(&map_key)
        {
            let message = format!("{}/{} differs locally", entry.provider, entry.session_id);
            report.conflicts.push(message.clone());
            report.conflict_details.push(SyncConflict {
                provider: entry.provider.clone(),
                session_id: entry.session_id.clone(),
                kind: "content",
                message,
            });
            continue;
        }
        let json = download_session(backend, &scoped.session_key, entry)?;
        let attachments = if entry.attachments.is_empty() {
            Vec::new()
        } else {
            download_attachments(backend, &scoped.session_key, entry)?
        };
        let records: Vec<crate::record::WorkRecord> =
            super::catalog::parse_jsonl(&json, &entry.session_id)?;
        ensure!(
            records.len() == entry.record_count,
            "shared session {}/{} declares {} records but contains {}",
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
            "shared session {}/{} content hash mismatch",
            entry.provider,
            entry.session_id
        );
        let workspace_key = entry.workspace_key.clone();
        let (_, row) = store::upsert_cloud_backed(
            conn,
            &crate::archive::store::SessionUpsert {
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
                "Failed to restore shared session {}/{}",
                entry.provider, entry.session_id
            )
        })?;
        if entry.starred {
            store::set_session_starred(conn, &entry.provider, &entry.session_id, true)?;
        }
        if !attachments.is_empty() {
            crate::archive::session_log::replace_session_attachments(
                conn,
                row.row_id,
                &attachments,
            )?;
        }
        report.sessions_added += 1;
        report.records_added += records.len();
    }
    Ok(report)
}
