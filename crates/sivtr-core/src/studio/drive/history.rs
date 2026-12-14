//! Remote version history and restore-as-new-branch.
//!
//! A version freezes one catalog entry by content hash. Restoring it never
//! rewrites the current session: the archive materializes a new canonical
//! session with `relation = fork` and the old version as its content, so the
//! current head and every other branch stay intact.

use std::path::Path;

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde::Serialize;

use crate::archive::store::{self, SessionUpsert, SessionWrite};
use crate::archive::SessionOrigin;
use crate::cloud::{self, CloudBackend};
use crate::record::global_session_id_for;
use crate::session::SessionId;

use super::policy;

/// Version list plus the CAS basis for a restore.
#[derive(Debug, Clone, Serialize)]
pub struct VersionView {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    /// Recorded head after the last local push or pull.
    pub head: Option<String>,
    /// Newest content hash currently in the cloud catalog.
    pub remote_current: Option<String>,
    /// Value a restore must pass as `expected`.
    pub cas_head: String,
    pub versions: Vec<cloud::RemoteVersion>,
}

/// A materialized restore branch.
#[derive(Debug, Clone, Serialize)]
pub struct RestoredBranch {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub content_hash: String,
    pub parent_canonical_id: String,
}

/// List the remote versions for one session. `remote_current` is read from
/// the catalog so callers can explain how a restore differs from the head.
pub fn versions(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    target: &policy::Target,
) -> Result<VersionView> {
    let remote_current = remote_current(backend, key, target)?;
    let head = policy::head(conn, &target.canonical_id)?.map(|(hash, _)| hash);
    let cas_head = remote_current.clone().unwrap_or_else(|| "0".to_string());
    let versions = cloud::list_versions(backend, key, &target.canonical_id)?;
    Ok(VersionView {
        canonical_id: target.canonical_id.clone(),
        provider: target.provider.clone(),
        session_id: target.session_id.clone(),
        head,
        remote_current,
        cas_head,
        versions,
    })
}

/// Compare against the current remote catalog, not a stale device head.
fn remote_current(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    target: &policy::Target,
) -> Result<Option<String>> {
    let catalog = cloud::read_catalog(backend, key)?;
    Ok(catalog
        .sessions
        .iter()
        .find(|entry| entry.provider == target.provider && entry.session_id == target.session_id)
        .map(|entry| entry.content_hash.clone()))
}

/// Restore one version as a new local branch. The current session row and the
/// cloud catalog are never modified.
pub fn restore_branch(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    target: &policy::Target,
    content_hash: &str,
    expected: &str,
) -> Result<RestoredBranch> {
    let head = remote_current(backend, key, target)?.unwrap_or_else(|| "0".to_string());
    ensure!(
        head == expected,
        "version head changed for `{}`: expected {expected}, current {head}; call drive_versions again",
        target.canonical_id
    );
    let loaded = cloud::load_version(backend, key, &target.canonical_id, content_hash)?;
    let entry = loaded.manifest.entry;
    ensure!(
        entry.provider == target.provider && entry.session_id == target.session_id,
        "version `{content_hash}` belongs to {}/{} instead of {}/{}",
        entry.provider,
        entry.session_id,
        target.provider,
        target.session_id
    );

    // Chunk objects live under the per-session key scope, not the library
    // key; using the library key here would look for chunks that never existed.
    let entry_key = cloud::session_key(key, &entry.provider, &entry.session_id);
    let json = cloud::download_session(backend, &entry_key, &entry)?;
    let attachments = cloud::download_attachments(backend, &entry_key, &entry)?;
    let records = cloud::parse_jsonl(&json, &entry.session_id)?;
    ensure!(
        records.len() == entry.record_count,
        "cloud version {}/{} declares {} records but contains {}",
        entry.provider,
        entry.session_id,
        entry.record_count,
        records.len()
    );
    ensure!(
        cloud::session_hash_with(
            &json,
            &serde_json::to_vec(&entry.usage_events)
                .context("failed to serialize version usage events")?,
            &cloud::attachment_manifest_for_entry(&entry)?,
        ) == entry.content_hash,
        "cloud version {}/{} content hash mismatch",
        entry.provider,
        entry.session_id
    );
    let branch_session_id = SessionId::now_v7();
    let branch_canonical_id = global_session_id_for(&entry.provider, branch_session_id.as_str());
    let branch_target = policy::Target {
        canonical_id: branch_canonical_id.clone(),
        provider: entry.provider.clone(),
        session_id: branch_session_id.as_str().to_string(),
        local: true,
        offloaded: false,
    };
    // Reserve local-only before the new row becomes visible to automatic sync;
    // restoring a version must not inherit the parent's upload policy.
    policy::reserve_local(conn, &branch_target)?;
    let (_, row) = store::write_session(
        conn,
        &SessionUpsert {
            provider: &entry.provider,
            session_id: branch_session_id.as_str(),
            source_path: Path::new(""),
            cwd: entry.cwd.as_deref(),
            workspace_key: &entry.workspace_key,
            title: entry.title.as_deref(),
            stamp: (0, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &entry.usage_events,
        },
        SessionWrite {
            cloud_backed: false,
            clear_cursor: false,
            origin: SessionOrigin::ArchiveFork,
            body: None,
            attachments: &Default::default(),
            link: None,
        },
    )
    .with_context(|| {
        format!(
            "failed to materialize cloud version {}/{} as a new branch",
            entry.provider, entry.session_id
        )
    })?;

    // A cloud snapshot contains projected records, not native attachment events.
    // Persist the verified links explicitly, as in the normal pull path.
    if !attachments.is_empty() {
        crate::archive::session_store::replace_session_attachments(conn, row.row_id, &attachments)?;
    }
    let parent = SessionId::new(target.canonical_id.clone())?;
    let child = SessionId::new(row.global_id.clone())?;
    crate::archive::session_crud::set_lineage(conn, &child, &parent, "fork")?;

    policy::set_head(conn, &branch_canonical_id, &entry.content_hash)?;

    Ok(RestoredBranch {
        canonical_id: branch_canonical_id,
        provider: entry.provider,
        session_id: branch_session_id.as_str().to_string(),
        content_hash: entry.content_hash,
        parent_canonical_id: target.canonical_id.clone(),
    })
}
