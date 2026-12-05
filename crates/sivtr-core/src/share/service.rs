//! Share use cases shared by the CLI, daemon, and web adapter.
//!
//! Transport details stay in [`super::hosted`] and `sivtr_core::cloud`; this
//! module owns the local registry writes and the ordering between remote
//! effects and local bookkeeping.

use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

use crate::cloud::{self, CapabilityScope, CloudBackend, ShareSelection};
use crate::workspace;

use super::attached::{self, AttachedCapability};
use super::hosted::{self, HostedShare};
use super::registry::{ShareKind, ShareRecord, ShareStore};

#[derive(Debug, Clone, serde::Serialize)]
pub struct RevokeReport {
    pub mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_cleanup_error: Option<String>,
}

pub fn list_shares() -> Result<Vec<ShareRecord>> {
    ShareStore::open().list()
}

pub fn recipient_key_path(override_path: Option<&Path>) -> PathBuf {
    override_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| workspace::home_dir().join("recipient.key"))
}

pub fn load_or_create_recipient_key(path: &Path) -> Result<[u8; 32]> {
    if path.exists() {
        cloud::load_recipient_key(path)
    } else {
        cloud::create_recipient_key(path)
    }
}

pub fn recovery_records() -> Result<Vec<(std::path::PathBuf, ShareRecord)>> {
    ShareStore::open().recovery_records()
}

pub fn create_hosted_share(
    selection: &ShareSelection,
    expires_at: Option<DateTime<Utc>>,
    id: Option<String>,
) -> Result<HostedShare> {
    let share = hosted::create_hosted(selection, expires_at, id)?;
    let record = ShareRecord {
        id: share.id.clone(),
        kind: ShareKind::Hosted,
        scope: Some(selection.scope.label()),
        recipient: None,
        url: Some(share.url.clone()),
        service: Some(share.service.clone()),
        revoke_token: Some(share.revoke_token.clone()),
        size_bytes: Some(share.bytes),
        created_at: Utc::now().to_rfc3339(),
        expires_at: expires_at.map(format_expiry),
    };
    ShareStore::open().persist_hosted(&record)?;
    Ok(share)
}

pub fn create_device_share(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient: &str,
    scope: CapabilityScope,
    id: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
) -> Result<String> {
    let recipient_key = cloud::load_public_key(backend, recipient)?;
    let id = id.map(str::to_string).unwrap_or_else(|| random_id("cap-"));
    ensure!(
        !id.starts_with("cap-web-"),
        "the `cap-web-` prefix is reserved for hosted links"
    );
    cloud::create_capability(
        backend,
        library_key,
        &recipient_key,
        scope.clone(),
        &id,
        expires_at,
    )?;
    let record = ShareRecord {
        id: id.clone(),
        kind: ShareKind::Device,
        scope: Some(scope.label()),
        recipient: Some(recipient.to_string()),
        url: None,
        service: None,
        revoke_token: None,
        size_bytes: None,
        created_at: Utc::now().to_rfc3339(),
        expires_at: expires_at.map(format_expiry),
    };
    if let Err(error) = ShareStore::open().upsert(record) {
        return match cloud::revoke_capability(backend, &id) {
            Ok(()) => Err(error.context(
                "capability was revoked because the local share registry could not record it",
            )),
            Err(cleanup_error) => Err(error.context(format!(
                "capability is live; the local registry write failed and the remote revoke also failed: {cleanup_error:#}"
            ))),
        };
    }
    Ok(id)
}

pub fn revoke_share(id: &str, backend: Option<&dyn CloudBackend>) -> Result<RevokeReport> {
    if id.starts_with("cap-web-") {
        revoke_hosted(id)?;
        return Ok(RevokeReport {
            mode: "hosted",
            local_cleanup_error: None,
        });
    }
    let backend = backend.context("cloud sync is not initialized")?;
    cloud::revoke_capability(backend, id)?;
    attached::forget(id);
    let local_cleanup_error = ShareStore::open().remove(id).err().map(|e| e.to_string());
    Ok(RevokeReport {
        mode: "device",
        local_cleanup_error,
    })
}

pub fn register_device(
    backend: &dyn CloudBackend,
    device: &str,
    recipient_secret: &[u8; 32],
) -> Result<()> {
    cloud::register_public_key(
        backend,
        device,
        &cloud::recipient_public_key(recipient_secret),
    )
}

pub fn attach_capability(
    conn: &Connection,
    backend: &dyn CloudBackend,
    remote: &str,
    capability_id: &str,
    recipient_secret: &[u8; 32],
) -> Result<cloud::SyncPullReport> {
    ensure!(
        !capability_id.starts_with("cap-web-"),
        "hosted web links are read-only and cannot be attached; share with `--to <device>` for device import"
    );
    let capability = cloud::read_capability(backend, capability_id)?
        .with_context(|| format!("capability `{capability_id}` is unavailable"))?;
    let payload = cloud::unwrap_capability(&capability, recipient_secret)?;
    let sessions: Vec<(String, String)> = payload
        .sessions
        .iter()
        .map(|scoped| {
            (
                scoped.entry.provider.clone(),
                scoped.entry.session_id.clone(),
            )
        })
        .collect();
    attached::record_sessions(&sessions)?;
    let report = cloud::sync_pull_capability(conn, backend, capability_id, &payload)?;
    attached::write(
        capability_id,
        &AttachedCapability {
            remote: remote.to_string(),
            scope: capability.scope.label(),
            sessions,
        },
    )?;
    Ok(report)
}

fn revoke_hosted(id: &str) -> Result<()> {
    let store = ShareStore::open();
    let mut revoked = false;
    // A failed registry write during creation leaves a recovery file instead.
    // Read those first so a corrupt registry cannot block recovery.
    for (path, record) in store.recovery_records()? {
        if record.id != id {
            continue;
        }
        let service = record.service.clone().unwrap_or_else(hosted::service_url);
        let token = record
            .revoke_token
            .as_deref()
            .context("recovered hosted share has no revoke token")?;
        hosted::revoke_hosted(&service, id, token)?;
        store.remove_recovery(&path)?;
        revoked = true;
    }
    match store.get(id) {
        Ok(Some(record)) => {
            let service = record.service.clone().unwrap_or_else(hosted::service_url);
            let token = record
                .revoke_token
                .as_deref()
                .context("hosted share has no revoke token")?;
            hosted::revoke_hosted(&service, id, token)?;
            store.remove_if_token(id, token)?;
            revoked = true;
        }
        Ok(None) => {}
        Err(_) if revoked => {
            // The recovery record was enough; the registry itself stays broken.
        }
        Err(error) => {
            return Err(error).with_context(|| {
                format!("hosted share {id} is not in the registry and no recovery file matched")
            });
        }
    }
    ensure!(revoked, "hosted share {id} is not recorded; cannot revoke");
    Ok(())
}

fn format_expiry(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn random_id(prefix: &str) -> String {
    let mut data = [0_u8; 12];
    if getrandom::fill(&mut data).is_err() {
        return format!("{prefix}{}", uuid::Uuid::new_v4().simple());
    }
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(data))
}
