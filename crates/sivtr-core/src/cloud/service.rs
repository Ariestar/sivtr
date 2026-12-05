//! Cloud application services shared by the CLI and daemon/web adapters.

use std::collections::BTreeSet;

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde::Serialize;

use super::{
    create_library_key, garbage_collect, load_settings, recipient_public_key, reclaim_cache,
    register_public_key, save_settings, settings_path, sync_pull, sync_push_excluding,
    CapabilityScope, CloudBackend, CloudSettings, GcReport, SyncPullReport, SyncPushReport,
};
use crate::share::service::{load_or_create_recipient_key, recipient_key_path};

#[derive(Debug, Serialize)]
pub struct SyncNowReport {
    pub pushed: SyncPushReport,
    pub pulled: SyncPullReport,
    pub reclaimed: Option<usize>,
}

/// Resolve cloud settings with optional CLI/web overrides. A missing
/// `cloud.toml` is an error; callers deciding whether cloud sync is optional
/// should call [`load_settings`] themselves.
pub fn settings_with_overrides(
    remote_override: Option<&str>,
    key_file: Option<&str>,
) -> Result<CloudSettings> {
    let mut settings =
        load_settings()?.context("cloud sync is not initialized; run `sivtr sync init`")?;
    if let Some(remote) = remote_override {
        settings.remote = remote.to_string();
    }
    if let Some(key_file) = key_file {
        settings.key_file = key_file.into();
    }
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
