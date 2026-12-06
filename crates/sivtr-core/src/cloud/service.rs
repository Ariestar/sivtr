//! Cloud application services shared by the CLI and daemon/web adapters.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use chrono::Utc;
use rusqlite::Connection;
use serde::Serialize;

use super::{
    create_library_key, delete_remote_session, device_id, garbage_collect, load_library_key,
    load_settings, now_rfc3339, recipient_public_key, reclaim_cache, register_public_key,
    save_settings, settings_path, sync_pull, sync_pull_session, sync_push_excluding, sync_status,
    take_remote_session, verify_remote_session, CapabilityScope, CloudBackend, CloudSettings,
    GcReport, SyncPullReport, SyncPushReport, SyncStatus,
};
use crate::share::service::{load_or_create_recipient_key, recipient_key_path};

#[derive(Debug, Serialize)]
pub struct SyncNowReport {
    pub pushed: SyncPushReport,
    pub pulled: SyncPullReport,
    pub reclaimed: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncStatusView {
    pub remote: String,
    #[serde(flatten)]
    pub status: SyncStatus,
    pub auto_sync: AutoSyncStatus,
}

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
    let recipient_path = recipient_key_path(None);
    let recipient_secret = load_or_create_recipient_key(&recipient_path)?;
    register_public_key(backend, device_id, &recipient_public_key(&recipient_secret))?;
    save_settings(settings)
}

/// Initialize with settings already resolved by the adapter.
pub fn init_with_settings(settings: &CloudSettings, backend: &dyn CloudBackend) -> Result<()> {
    init(settings, backend, &device_id()?)
}

pub fn sync_now(
    conn: &mut Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    attached: &BTreeSet<(String, String)>,
    prune: bool,
) -> Result<SyncNowReport> {
    let pushed = sync_push_excluding(conn, backend, key, device_id, attached)?;
    let pulled = sync_pull(conn, backend, key)?;
    let reclaimed = if prune {
        Some(reclaim_cache(conn, backend, key, &CapabilityScope::All)?)
    } else {
        None
    };
    Ok(SyncNowReport {
        pushed,
        pulled,
        reclaimed,
    })
}

/// Run one sync pass with settings already resolved by the adapter.
pub fn sync_now_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    prune: bool,
) -> Result<SyncNowReport> {
    let key = load_library_key(&settings.key_file)?;
    let mut conn = crate::archive::open()?;
    let attached = crate::share::attached::load_sessions()?;
    let report = sync_now(&mut conn, backend, &key, &device_id()?, &attached, prune)?;
    super::audit::record_best_effort(
        "sync.now",
        &settings.remote,
        Some(format!(
            "pushed {} / pulled {}",
            report.pushed.sessions_written, report.pulled.sessions_added
        )),
    );
    Ok(report)
}

pub fn sync_status_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
) -> Result<SyncStatusView> {
    let key = load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    Ok(SyncStatusView {
        remote: settings.remote.clone(),
        status: sync_status(&conn, backend, &key)?,
        auto_sync: auto_sync_status(&conn)?,
    })
}

#[derive(Debug, Default, Serialize)]
pub struct RetentionReport {
    pub candidates: usize,
    pub offloaded: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

/// Offload local sessions older than `days` after verifying their remote copy.
/// With `apply == false`, only count candidates.
pub fn offload_older_than_days(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    days: u64,
    apply: bool,
) -> Result<RetentionReport> {
    ensure!(days > 0, "retention days must be positive");
    let cutoff = Utc::now() - chrono::Duration::days(i64::try_from(days).unwrap_or(i64::MAX));
    let key = load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    let offloaded = crate::archive::store::offloaded_keys(&conn, None)?;
    let mut report = RetentionReport::default();
    for row in crate::archive::store::list_session_rows(&conn, None, None, None)? {
        if offloaded.contains(&(row.provider.clone(), row.session_id.clone())) {
            continue;
        }
        let timestamp = row.ended_at.as_deref().or(row.started_at.as_deref());
        let Some(timestamp) = timestamp else {
            continue;
        };
        let Ok(timestamp) = chrono::DateTime::parse_from_rfc3339(timestamp) else {
            continue;
        };
        if timestamp.with_timezone(&Utc) >= cutoff {
            continue;
        }
        report.candidates += 1;
        if !apply {
            continue;
        }
        let result = verify_remote_session(&conn, backend, &key, &row.provider, &row.session_id)
            .and_then(|()| {
                crate::archive::store::offload_session(&conn, &row.provider, &row.session_id)
            });
        match result {
            Ok(_) => {
                report.offloaded += 1;
                super::audit::record_best_effort(
                    "retention.offload",
                    &format!("{}/{}", row.provider, row.session_id),
                    Some(format!("older than {days}d")),
                );
            }
            Err(error) => {
                report.skipped += 1;
                report
                    .errors
                    .push(format!("{}/{}: {error:#}", row.provider, row.session_id));
            }
        }
    }
    Ok(report)
}

/// Delete one session remotely and locally, recording a tombstone.
pub fn delete_session_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    provider: &str,
    session_id: &str,
) -> Result<bool> {
    let key = load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    let removed = delete_remote_session(&conn, backend, &key, provider, session_id)?;
    if removed {
        super::audit::record_best_effort("sync.delete", &format!("{provider}/{session_id}"), None);
    }
    Ok(removed)
}

/// Overwrite one local session with the remote catalog copy.
pub fn take_remote_session_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    provider: &str,
    session_id: &str,
) -> Result<SyncPullReport> {
    let key = load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    let report = take_remote_session(&conn, backend, &key, provider, session_id)?;
    crate::archive::store::clear_offloaded(&conn, provider, session_id)?;
    super::audit::record_best_effort(
        "sync.resolve",
        &format!("{provider}/{session_id}"),
        Some("take-remote".to_string()),
    );
    Ok(report)
}

/// Hydrate one catalog session even when it was never offloaded. Clears the
/// offload tombstone only when the pull has no conflicts.
pub fn pull_session_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    provider: &str,
    session_id: &str,
) -> Result<SyncPullReport> {
    let key = load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    let report = sync_pull_session(&conn, backend, &key, provider, session_id)?;
    super::audit::record_best_effort("sync.pull", &format!("{provider}/{session_id}"), None);
    if report.conflicts.is_empty() {
        crate::archive::store::clear_offloaded(&conn, provider, session_id)?;
    }
    Ok(report)
}

pub fn gc(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    grace_hours: u64,
    dry_run: bool,
) -> Result<GcReport> {
    garbage_collect(
        backend,
        key,
        std::time::Duration::from_secs(grace_hours.saturating_mul(3600)),
        dry_run,
    )
}

pub fn gc_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    grace_hours: u64,
    dry_run: bool,
) -> Result<GcReport> {
    let key = load_library_key(&settings.key_file)?;
    let report = gc(backend, &key, grace_hours, dry_run)?;
    super::audit::record_best_effort(
        "sync.gc",
        &settings.remote,
        Some(format!("deleted {} objects", report.deleted)),
    );
    Ok(report)
}
