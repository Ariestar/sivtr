//! Share use cases shared by the CLI, daemon, and web adapter.
//!
//! Transport details stay in [`super::hosted`] and `sivtr_core::cloud`; this
//! module owns the local registry writes and the ordering between remote
//! effects and local bookkeeping.

use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Duration, Utc};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

use crate::cloud::{self, CapabilityScope, CloudBackend, CloudSettings, ShareSelection};
use crate::record::WorkRef;
use crate::workspace;

use super::attached::{self, AttachedCapability};
use super::hosted::{self, HostedShare};
use super::random_id;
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
    cloud::audit::record_best_effort(
        "share.create",
        &record.id,
        Some(format!(
            "hosted {}",
            record.scope.clone().unwrap_or_default()
        )),
    );
    Ok(share)
}

/// Build a hosted link from a capability scope against the local archive.
pub fn create_hosted_share_with_scope(
    conn: &Connection,
    scope: &CapabilityScope,
    expires_at: Option<DateTime<Utc>>,
    id: Option<String>,
) -> Result<HostedShare> {
    let selection = ShareSelection::from_scope(conn, scope)?;
    create_hosted_share(&selection, expires_at, id)
}

/// Build a hosted link from explicit record/part anchors.
pub fn create_hosted_share_with_anchors(
    conn: &Connection,
    anchors: &[WorkRef],
    expires_at: Option<DateTime<Utc>>,
    id: Option<String>,
) -> Result<HostedShare> {
    let selection = ShareSelection::from_anchors(conn, anchors)?;
    create_hosted_share(&selection, expires_at, id)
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
    cloud::audit::record_best_effort("share.create", &id, Some(format!("device {recipient}")));
    Ok(id)
}

/// Create a device capability using the library key from `settings`.
pub fn create_device_share_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    recipient: &str,
    scope: CapabilityScope,
    id: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
) -> Result<String> {
    let library_key = cloud::load_library_key(&settings.key_file)?;
    create_device_share(backend, &library_key, recipient, scope, id, expires_at)
}

#[derive(Debug, Default, serde::Serialize)]
pub struct PruneExpiredReport {
    pub hosted: usize,
    pub device: usize,
    pub errors: Vec<String>,
}

/// Revoke every locally expired hosted/device share. Expired capabilities are
/// already rejected on attach; this removes their remote objects and registry
/// records instead of leaving them as `expired` forever.
pub fn prune_expired(backend: Option<&dyn CloudBackend>) -> Result<PruneExpiredReport> {
    let mut report = PruneExpiredReport::default();
    for record in ShareStore::open().list()? {
        if record.status() != "expired" {
            continue;
        }
        match record.kind {
            ShareKind::Hosted => match revoke_share(&record.id, None) {
                Ok(_) => report.hosted += 1,
                Err(error) => report.errors.push(format!("{}: {error:#}", record.id)),
            },
            ShareKind::Device => match backend {
                Some(backend) => match revoke_share(&record.id, Some(backend)) {
                    Ok(_) => report.device += 1,
                    Err(error) => report.errors.push(format!("{}: {error:#}", record.id)),
                },
                None => report
                    .errors
                    .push(format!("{}: cloud remote is not configured", record.id)),
            },
        }
    }
    cloud::audit::record_best_effort(
        "share.prune_expired",
        "shares",
        Some(format!(
            "hosted {} / device {} / errors {}",
            report.hosted,
            report.device,
            report.errors.len()
        )),
    );
    Ok(report)
}

/// Create a device capability whose payload contains only the selected
/// records/parts. The recipient sees synthetic `cap-*` session ids so the
/// excerpt cannot overwrite a full local session.
pub fn create_device_selection_share(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    recipient: &str,
    anchors: &[WorkRef],
    id: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
) -> Result<String> {
    ensure!(!anchors.is_empty(), "share selection is empty");
    let recipient_key = cloud::load_public_key(backend, recipient)?;
    let library_key = cloud::load_library_key(&settings.key_file)?;
    let id = id.map(str::to_string).unwrap_or_else(|| random_id("cap-"));
    ensure!(
        !id.starts_with("cap-web-"),
        "the `cap-web-` prefix is reserved for hosted links"
    );
    let conn = crate::archive::open()?;
    let selection = ShareSelection::from_anchors(&conn, anchors)?;
    cloud::create_selection_capability(
        backend,
        &library_key,
        &recipient_key,
        &selection,
        &id,
        expires_at,
    )?;
    let record = ShareRecord {
        id: id.clone(),
        kind: ShareKind::Device,
        scope: Some(selection.scope.label()),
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
    cloud::audit::record_best_effort(
        "share.create",
        &id,
        Some(format!("device selection {recipient}")),
    );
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
    cloud::audit::record_best_effort("share.revoke", id, Some("device".to_string()));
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

/// Load or create the recipient key at `override_path` (default
/// `<home>/recipient.key`) and register its public half.
pub fn register_device_with_key(
    backend: &dyn CloudBackend,
    device: &str,
    override_path: Option<&Path>,
) -> Result<()> {
    let path = recipient_key_path(override_path);
    let secret = load_or_create_recipient_key(&path)?;
    register_device(backend, device, &secret)?;
    cloud::audit::record_best_effort("device.register", device, None);
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RegisteredDevice {
    pub device: String,
    pub key_fingerprint: String,
}

/// List public keys registered for recipient devices on the cloud remote.
pub fn list_devices(backend: &dyn CloudBackend) -> Result<Vec<RegisteredDevice>> {
    let mut devices = Vec::new();
    for object in backend.list("peers")? {
        let Some(device) = object
            .key
            .strip_prefix("peers/")
            .and_then(|key| key.strip_suffix(".pub"))
        else {
            continue;
        };
        if device.is_empty() {
            continue;
        }
        let key = backend
            .get(&object.key)?
            .with_context(|| format!("device `{device}` has no readable public key"))?;
        let digest = Sha256::digest(&key);
        devices.push(RegisteredDevice {
            device: device.to_string(),
            key_fingerprint: crate::cloud::hex_digest(&digest)[..16].to_string(),
        });
    }
    devices.sort_by(|left, right| left.device.cmp(&right.device));
    Ok(devices)
}

/// Remove a device's registered public key. Existing capabilities naming the
/// device stop working for new attaches; callers decide whether live shares
/// must be revoked first.
pub fn revoke_device(backend: &dyn CloudBackend, device: &str) -> Result<()> {
    ensure!(
        !device.is_empty() && device != "." && device != ".." && !device.contains(['/', '\\']),
        "invalid device name"
    );
    let key = format!("peers/{device}.pub");
    ensure!(
        backend.get(&key)?.is_some(),
        "device `{device}` is not registered"
    );
    backend.delete(&key)?;
    cloud::audit::record_best_effort("device.revoke", device, None);
    Ok(())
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
    cloud::audit::record_best_effort("share.attach", capability_id, Some(remote.to_string()));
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

/// Attach a capability using the recipient key at `override_path` and the
/// configured remote from `settings`.
pub fn attach_capability_with_settings(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    capability_id: &str,
    override_path: Option<&Path>,
) -> Result<cloud::SyncPullReport> {
    let path = recipient_key_path(override_path);
    ensure!(
        path.exists(),
        "recipient key is missing; run `sivtr share register` first"
    );
    let secret = cloud::load_recipient_key(&path)?;
    let conn = crate::archive::open()?;
    attach_capability(&conn, backend, &settings.remote, capability_id, &secret)
}

/// Parse a positive duration such as `10m`, `2h`, or `1d` into seconds.
pub fn parse_duration_secs(value: &str) -> Result<i64> {
    let split = value
        .find(|character: char| !character.is_ascii_digit())
        .context("Duration must include a unit, such as 10m, 2h, or 1d")?;
    let amount: i64 = value[..split].parse().context("Invalid duration amount")?;
    let multiplier = match &value[split..] {
        "s" => 1,
        "m" => 60,
        "h" => 60 * 60,
        "d" => 24 * 60 * 60,
        _ => bail!("Unsupported duration unit; use s, m, h, or d"),
    };
    amount
        .checked_mul(multiplier)
        .filter(|seconds| *seconds > 0)
        .context("Duration must be positive")
}

/// Parse a share lifetime. Accepts RFC3339 timestamps (web) and CLI presets
/// such as `2h`, `1d`, `3d`, `7d`, `30d`.
pub fn parse_share_expiry(value: &str) -> Result<DateTime<Utc>> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Ok(parsed.with_timezone(&Utc));
    }
    let seconds = parse_duration_secs(value).with_context(|| {
        "share expiry must be RFC3339 or a duration such as 2h, 1d, 3d, 7d, 30d"
    })?;
    Ok(Utc::now() + Duration::seconds(seconds))
}

/// Revoke a hosted link with a caller-supplied token, then drop matching
/// registry and recovery records.
pub fn revoke_hosted_with_token(service: &str, id: &str, token: &str) -> Result<RevokeReport> {
    hosted::revoke_hosted(service, id, token)?;
    let store = ShareStore::open();
    cloud::audit::record_best_effort("share.revoke", id, Some("hosted token".to_string()));
    let mut errors = Vec::new();
    if let Err(error) = store.remove_if_token(id, token) {
        errors.push(format!("registry: {error}"));
    }
    match store.recovery_records() {
        Ok(records) => {
            for (path, record) in records {
                // The same id may exist on another service; only drop the
                // recovery credential that belongs to this revoke.
                if record.id == id
                    && record.revoke_token.as_deref() == Some(token)
                    && record.service.as_deref() == Some(service)
                {
                    if let Err(error) = store.remove_recovery(&path) {
                        errors.push(format!("recovery: {error}"));
                    }
                }
            }
        }
        Err(error) => errors.push(format!("recovery: {error}")),
    }
    Ok(RevokeReport {
        mode: "hosted",
        local_cleanup_error: (!errors.is_empty()).then(|| errors.join("; ")),
    })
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
    cloud::audit::record_best_effort("share.revoke", id, Some("hosted".to_string()));
    Ok(())
}

fn format_expiry(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::{list_devices, parse_share_expiry, register_device_with_key, revoke_device};
    use crate::cloud::LocalDirBackend;

    #[test]
    fn devices_can_be_listed_and_revoked() {
        let directory = tempfile::tempdir().expect("create temporary backend");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let key_path = directory.path().join("recipient.key");
        register_device_with_key(&backend, "alice", Some(&key_path)).expect("register device");
        let devices = list_devices(&backend).expect("list devices");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].device, "alice");
        assert_eq!(devices[0].key_fingerprint.len(), 16);
        revoke_device(&backend, "alice").expect("revoke device");
        assert!(list_devices(&backend).expect("list devices").is_empty());
        assert!(revoke_device(&backend, "alice").is_err());
    }

    #[test]
    fn parses_rfc3339_and_preset_expiries() {
        let absolute = parse_share_expiry("2030-01-02T03:04:05Z").expect("parse rfc3339");
        assert_eq!(
            absolute.timestamp(),
            chrono::DateTime::parse_from_rfc3339("2030-01-02T03:04:05Z")
                .expect("reference timestamp")
                .timestamp()
        );
        assert!(parse_share_expiry("2h").is_ok());
        assert!(parse_share_expiry("10m").is_ok());
        assert!(parse_share_expiry("10").is_err());
    }
}
