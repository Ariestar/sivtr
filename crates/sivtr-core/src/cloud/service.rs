//! Cloud application services shared by the CLI and daemon/web adapters.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde::Serialize;

use super::{
    create_library_key, device_id, garbage_collect, load_library_key, load_settings, now_rfc3339,
    read_catalog, recipient_public_key, reclaim_cache, register_public_key, save_settings,
    settings_path, CapabilityScope, CloudBackend, CloudSettings, GcReport, SyncPullReport,
    SyncPushReport, SyncStatus, CATALOG_KEY,
};
use crate::share::service::{load_or_create_recipient_key, recipient_key_path};
use crate::studio::drive::syncops::{self, PushMode};
use crate::studio::drive::{self, DriveEnv};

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
    let library_key = load_library_key(&settings.key_file)?;
    if backend.get(CATALOG_KEY)?.is_some() {
        read_catalog(backend, &library_key).context(
            "remote catalog uses a different library key; run `sivtr sync key import` with that library's key first",
        )?;
    }
    let recipient_path = recipient_key_path(None);
    let recipient_secret = load_or_create_recipient_key(&recipient_path)?;
    register_public_key(backend, device_id, &recipient_public_key(&recipient_secret))?;
    save_settings(settings)
}

pub(crate) fn drive_env<'a>(
    backend: &'a dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    remote: &str,
    include_attachments: bool,
    excluded_sessions: BTreeSet<(String, String)>,
) -> DriveEnv<'a> {
    DriveEnv {
        backend,
        key: *key,
        device_id: device_id.to_string(),
        remote: remote.to_string(),
        account_attachments: crate::studio::drive::policy::Attachments::from_include(
            include_attachments,
        ),
        excluded_sessions,
    }
}

pub fn sync_now(
    conn: &mut Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    attached: &BTreeSet<(String, String)>,
    include_attachments: bool,
    prune: bool,
) -> Result<SyncNowReport> {
    // Manual sync is the explicit override of auto-sync: it pushes every
    // session that may upload, while local-only and attachment-strip still
    // apply through the shared drive policy decision.
    let env = drive_env(
        backend,
        key,
        device_id,
        "",
        include_attachments,
        attached.clone(),
    );
    let result = syncops::push(conn, &env, PushMode::All)?;
    ensure!(
        result.version_errors.is_empty(),
        "catalog pushed, but version publication failed: {}",
        result.version_errors.join("; ")
    );
    let pushed = result.push;
    let pulled = syncops::pull(conn, &env, PushMode::All, None)?.pull;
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

/// Run one Studio drive request against this home's archive and a caller-owned
/// backend. Lets CLI, daemon, and web adapters share the drive policy path
/// instead of re-implementing offload, restore, or status.
pub fn drive_with_conn(
    conn: &Connection,
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    request: serde_json::Value,
) -> Result<serde_json::Value> {
    let env = drive_env(
        backend,
        key,
        &device_id()?,
        &settings.remote,
        settings.include_attachments,
        crate::share::attached::load_sessions()?,
    );
    drive::execute_with_env(conn, &env, request)
}

#[derive(Debug, Default, Serialize)]
pub struct RetentionReport {
    pub candidates: usize,
    pub offloaded: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

/// Offload local sessions older than `days` after verifying their remote copy.
/// With `apply == false`, only count candidates. The drive policy is the sole
/// decision point: local-only, offline-pinned, non-evictable, and `forever`
/// sessions are never reclaimed here; stripped text-only copies may be
/// reclaimed while any local attachment keeps the session local.
pub fn offload_older_than_days(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    days: u64,
    apply: bool,
) -> Result<RetentionReport> {
    ensure!(days > 0, "retention days must be positive");
    let days = u32::try_from(days).context("retention days are too large")?;
    let key = load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    let env = drive_env(
        backend,
        &key,
        &device_id()?,
        &settings.remote,
        settings.include_attachments,
        crate::share::attached::load_sessions()?,
    );
    let view = syncops::retention(&conn, &env, Some(days), apply)?;
    if apply && view.offloaded > 0 {
        super::audit::record_best_effort(
            "retention.offload",
            &settings.remote,
            Some(format!("{} session(s) older than {days}d", view.offloaded)),
        );
    }
    Ok(RetentionReport {
        candidates: view.candidates,
        offloaded: view.offloaded,
        skipped: view.skipped,
        errors: view.errors,
    })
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
