//! Share use cases shared by the CLI, daemon, and web adapter.
//!
//! Transport details stay in [`super::hosted`] and `sivtr_core::cloud`; this
//! module owns the local registry writes and the ordering between remote
//! effects and local bookkeeping.

use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Duration, Utc};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

use crate::cloud::{
    self, CapabilityScope, CloudBackend, CloudSettings, ShareSelection, ShareSource,
};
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

/// Reject an expiry that is not strictly in the future. The hosted service
/// stops serving at the exact expiry instant, so creating an already-expired
/// share would hand the user a link that never opens.
pub fn ensure_active_expiry(expires_at: Option<DateTime<Utc>>) -> Result<()> {
    if let Some(expires_at) = expires_at {
        ensure!(
            expires_at > Utc::now(),
            "share expiry must be in the future"
        );
    }
    Ok(())
}

pub fn create_hosted_share(
    selection: &ShareSelection,
    expires_at: Option<DateTime<Utc>>,
    id: Option<String>,
) -> Result<HostedShare> {
    ensure_active_expiry(expires_at)?;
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
        source: Some(selection.source.clone()),
        revision: share.revision,
        updated_at: Some(Utc::now().to_rfc3339()),
        capability_created_at: None,
        pending_revision: None,
        pending_content_hash: None,
        content_hash: Some(cloud::selection_digest(selection)?),
        include_attachments: selection.include_attachments,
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

/// Publish one immutable Studio snapshot as a hosted link. The registry row
/// keeps `source: None`, so live refresh never rebuilds it from the archive.
pub fn create_hosted_snapshot(
    selection: &ShareSelection,
    expires_at: Option<DateTime<Utc>>,
) -> Result<(HostedShare, String)> {
    ensure_active_expiry(expires_at)?;
    let digest = cloud::selection_digest(selection)?;
    let share = hosted::create_hosted(selection, expires_at, None)?;
    let now = Utc::now();
    let created_at = format_expiry(now);
    let record = ShareRecord {
        id: share.id.clone(),
        kind: ShareKind::Hosted,
        scope: Some(selection.scope.label()),
        recipient: None,
        url: Some(share.url.clone()),
        service: Some(share.service.clone()),
        revoke_token: Some(share.revoke_token.clone()),
        size_bytes: Some(share.bytes),
        created_at,
        expires_at: expires_at.map(format_expiry),
        source: None,
        include_attachments: selection.include_attachments,
        revision: share.revision,
        updated_at: Some(format_expiry(now)),
        capability_created_at: None,
        pending_revision: None,
        pending_content_hash: None,
        content_hash: Some(digest.clone()),
    };
    ShareStore::open()
        .persist_hosted(&record)
        .context("hosted share was uploaded but the local share registry rejected it")?;
    let record_count: usize = selection
        .sessions
        .iter()
        .map(|session| session.records.len())
        .sum();
    let attachment_count: usize = selection
        .sessions
        .iter()
        .map(|session| session.attachments.len())
        .sum();
    cloud::audit::record_best_effort(
        "share.studio_snapshot",
        &share.id,
        Some(format!(
            "fixed snapshot, {record_count} records, {attachment_count} attachments, digest {digest}"
        )),
    );
    Ok((share, digest))
}

struct DeviceShareDraft<'a> {
    id: &'a str,
    scope: &'a str,
    recipient: &'a str,
    expires_at: Option<DateTime<Utc>>,
    source: ShareSource,
    revision: u64,
    capability_created_at: String,
    content_hash: Option<String>,
    audit_detail: String,
    include_attachments: bool,
}

fn persist_device_share(backend: &dyn CloudBackend, draft: DeviceShareDraft<'_>) -> Result<()> {
    let DeviceShareDraft {
        id,
        scope,
        recipient,
        expires_at,
        source,
        revision,
        capability_created_at,
        content_hash,
        audit_detail,
        include_attachments,
    } = draft;
    let record = ShareRecord {
        id: id.to_string(),
        kind: ShareKind::Device,
        scope: Some(scope.to_string()),
        recipient: Some(recipient.to_string()),
        url: None,
        service: None,
        revoke_token: None,
        size_bytes: None,
        created_at: Utc::now().to_rfc3339(),
        expires_at: expires_at.map(format_expiry),
        source: Some(source),
        revision,
        updated_at: Some(Utc::now().to_rfc3339()),
        capability_created_at: Some(capability_created_at),
        pending_revision: None,
        pending_content_hash: None,
        content_hash,
        include_attachments,
    };
    if let Err(error) = ShareStore::open().upsert(record) {
        return match cloud::revoke_capability(backend, id) {
            Ok(()) => Err(error.context(
                "capability was revoked because the local share registry could not record it",
            )),
            Err(cleanup_error) => Err(error.context(format!(
                "capability is live; the local registry write failed and the remote revoke also failed: {cleanup_error:#}"
            ))),
        };
    }
    cloud::audit::record_best_effort("share.create", id, Some(audit_detail));
    Ok(())
}

pub fn create_device_share(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient: &str,
    scope: CapabilityScope,
    include_attachments: bool,
    id: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
) -> Result<String> {
    ensure_active_expiry(expires_at)?;
    let recipient_key = cloud::load_public_key(backend, recipient)?;
    let id = id.map(str::to_string).unwrap_or_else(|| random_id("cap-"));
    ensure!(
        !id.starts_with("cap-web-"),
        "the `cap-web-` prefix is reserved for hosted links"
    );
    let local_selection = crate::archive::open()
        .context("failed to open the archive for the share selection")
        .and_then(|conn| ShareSelection::try_from_scope_with(&conn, &scope, include_attachments))
        .context("failed to build the share selection")?;
    let (capability, content_hash) = match &local_selection {
        Some(selection) => (
            cloud::create_scope_capability_from_selection(
                backend,
                library_key,
                &recipient_key,
                selection,
                &id,
                expires_at,
            )?,
            Some(cloud::selection_digest(selection)?),
        ),
        None => (
            cloud::create_capability(
                backend,
                library_key,
                &recipient_key,
                scope.clone(),
                &id,
                expires_at,
            )?,
            None,
        ),
    };
    persist_device_share(
        backend,
        DeviceShareDraft {
            id: &id,
            scope: &scope.label(),
            recipient,
            expires_at,
            source: ShareSource::Scope(scope),
            revision: capability.revision,
            capability_created_at: capability.created_at.clone(),
            content_hash,
            audit_detail: format!("device {recipient}"),
            include_attachments,
        },
    )?;
    Ok(id)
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
    include_attachments: bool,
    id: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
) -> Result<String> {
    ensure_active_expiry(expires_at)?;
    ensure!(!anchors.is_empty(), "share selection is empty");
    let recipient_key = cloud::load_public_key(backend, recipient)?;
    let library_key = cloud::load_library_key(&settings.key_file)?;
    let id = id.map(str::to_string).unwrap_or_else(|| random_id("cap-"));
    ensure!(
        !id.starts_with("cap-web-"),
        "the `cap-web-` prefix is reserved for hosted links"
    );
    let conn = crate::archive::open()?;
    let selection = ShareSelection::from_anchors_with(&conn, anchors, include_attachments)?;
    let capability = cloud::create_selection_capability(
        backend,
        &library_key,
        &recipient_key,
        &selection,
        &id,
        expires_at,
    )?;
    persist_device_share(
        backend,
        DeviceShareDraft {
            id: &id,
            scope: &selection.scope.label(),
            recipient,
            expires_at,
            source: selection.source.clone(),
            revision: capability.revision,
            capability_created_at: capability.created_at.clone(),
            content_hash: Some(cloud::selection_digest(&selection)?),
            audit_detail: format!("device selection {recipient}"),
            include_attachments,
        },
    )?;
    Ok(id)
}

#[derive(Debug, serde::Serialize)]
pub struct RefreshReport {
    pub id: String,
    pub transport: &'static str,
    pub revision: u64,
    pub changed: bool,
    pub bytes: Option<u64>,
}

#[derive(Debug, Default, serde::Serialize)]
pub struct RefreshAllReport {
    pub refreshed: usize,
    pub unchanged: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

fn refresh_expiry(record: &ShareRecord) -> Result<Option<DateTime<Utc>>> {
    let expires_at = record
        .expires_at
        .as_deref()
        .map(parse_share_expiry)
        .transpose()?;
    ensure!(
        expires_at.is_none_or(|expires| expires > Utc::now()),
        "share `{}` expired at {}",
        record.id,
        record.expires_at.as_deref().unwrap_or_default()
    );
    Ok(expires_at)
}

/// Rebuild one live share from its saved selection and republish it. Returns
/// `changed = false` when the selection digest matches the last publication.
pub fn refresh_share(
    record: &ShareRecord,
    backend: Option<&dyn CloudBackend>,
    library_key: Option<&[u8; 32]>,
) -> Result<RefreshReport> {
    ensure!(
        record.refreshable(),
        "share `{}` is a fixed snapshot and cannot be refreshed",
        record.id
    );
    let source = record
        .source
        .clone()
        .with_context(|| format!("share `{}` has no refreshable selection", record.id))?;
    let expires_at = refresh_expiry(record)?;
    let conn = crate::archive::open()?;
    let selection = match &source {
        ShareSource::Scope(scope) => {
            ShareSelection::from_scope_with(&conn, scope, record.include_attachments)?
        }
        ShareSource::Refs(refs) => {
            ShareSelection::from_anchors_with(&conn, refs, record.include_attachments)?
        }
    };
    let digest = cloud::selection_digest(&selection)?;
    if record.pending_content_hash.is_none()
        && record.content_hash.as_deref() == Some(digest.as_str())
    {
        return Ok(RefreshReport {
            id: record.id.clone(),
            transport: match record.kind {
                ShareKind::Hosted => "hosted",
                ShareKind::Device => "device",
            },
            revision: record.revision,
            changed: false,
            bytes: None,
        });
    }

    let mut confirmed = record.clone();
    let mut pending_content_hash = None;
    if record.kind == ShareKind::Hosted {
        pending_content_hash = record.pending_content_hash.clone();
        let mut pending = record.clone();
        pending.pending_revision = Some(record.revision.saturating_add(1));
        pending.pending_content_hash = Some(digest.clone());
        if !ShareStore::open().replace_if_current(record, pending.clone())? {
            anyhow::bail!(
                "share `{}` changed while it was refreshing; retry without overwriting the newer record",
                record.id
            );
        }
        confirmed = pending;
    }

    let (transport, revision, bytes) = match record.kind {
        ShareKind::Hosted => {
            let service = record
                .service
                .as_deref()
                .with_context(|| format!("hosted share `{}` has no service", record.id))?;
            let token = record
                .revoke_token
                .as_deref()
                .with_context(|| format!("hosted share `{}` has no revoke token", record.id))?;
            let share = hosted::update_hosted(
                service,
                &record.id,
                token,
                &selection,
                expires_at,
                confirmed.revision.saturating_add(1),
                pending_content_hash.as_deref(),
            )?;
            ("hosted", share.revision, Some(share.bytes))
        }
        ShareKind::Device => {
            let backend = backend.context("cloud sync is not initialized")?;
            let library_key = library_key.context("cloud library key is unavailable")?;
            let recipient = record
                .recipient
                .as_deref()
                .with_context(|| format!("device share `{}` has no recipient", record.id))?;
            let recipient_key = cloud::load_public_key(backend, recipient)?;
            let capability = match &selection.source {
                ShareSource::Scope(_) => cloud::update_scope_capability_from_selection(
                    backend,
                    library_key,
                    &recipient_key,
                    &selection,
                    &record.id,
                    expires_at,
                    record.capability_created_at.as_deref(),
                )?,
                ShareSource::Refs(_) => cloud::update_selection_capability(
                    backend,
                    library_key,
                    &recipient_key,
                    &selection,
                    &record.id,
                    expires_at,
                    record.capability_created_at.as_deref(),
                )?,
            };
            ("device", capability.revision, None)
        }
    };

    let mut updated = confirmed.clone();
    updated.scope = Some(selection.scope.label());
    updated.revision = revision;
    updated.updated_at = Some(Utc::now().to_rfc3339());
    updated.content_hash = Some(digest);
    updated.pending_revision = None;
    updated.pending_content_hash = None;
    if let Some(bytes) = bytes {
        updated.size_bytes = Some(bytes);
    }
    if !ShareStore::open().replace_if_current(&confirmed, updated)? {
        anyhow::bail!(
            "share `{}` changed while it was refreshing; retry without overwriting the newer record",
            record.id
        );
    }
    cloud::audit::record_best_effort(
        "share.refresh",
        &record.id,
        Some(format!("{transport} revision {revision}")),
    );
    Ok(RefreshReport {
        id: record.id.clone(),
        transport,
        revision,
        changed: true,
        bytes,
    })
}

/// Refresh every share that has a saved selection. Shares created before live
/// refresh have no source and are skipped.
pub fn refresh_live_shares(
    backend: Option<&dyn CloudBackend>,
    library_key: Option<&[u8; 32]>,
) -> Result<RefreshAllReport> {
    let mut report = RefreshAllReport::default();
    for record in ShareStore::open().list()? {
        if !record.refreshable() || record.status() == "expired" {
            report.skipped += 1;
            continue;
        }
        match refresh_share(&record, backend, library_key) {
            Ok(result) if result.changed => report.refreshed += 1,
            Ok(_) => report.unchanged += 1,
            Err(error) => report.errors.push(format!("{}: {error:#}", record.id)),
        }
    }
    Ok(report)
}

pub fn revoke_share(id: &str, backend: Option<&dyn CloudBackend>) -> Result<RevokeReport> {
    // An incoming attachment is local state. Removing it must never revoke the
    // owner's capability, which other devices may still be using.
    if attached::is_attached(id) {
        attached::forget(id);
        return Ok(RevokeReport {
            mode: "detached",
            local_cleanup_error: None,
        });
    }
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

/// Local control records and server-observed receiver access for one hosted
/// share. The local list comes from this device's audit log; `server_access`
/// comes only from the share service's own audit endpoint.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ShareAuditReport {
    pub id: String,
    pub transport: &'static str,
    pub fixed_snapshot: bool,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub service: String,
    pub local_events: Vec<cloud::audit::AuditEvent>,
    pub server_access: hosted::HostedAccessAudit,
}

pub fn audit_share(id: &str) -> Result<ShareAuditReport> {
    let record = ShareStore::open()
        .get(id)?
        .with_context(|| format!("share `{id}` is not recorded on this device"))?;
    let local_events = cloud::audit::read(usize::MAX)?
        .into_iter()
        .filter(|event| event.subject == id)
        .collect();
    ensure!(
        record.kind == ShareKind::Hosted,
        "server-side receive access is only recorded for hosted shares; `{id}` is a device capability"
    );
    let service = record.service.clone().unwrap_or_else(hosted::service_url);
    let token = record
        .revoke_token
        .as_deref()
        .context("hosted share has no revoke token")?;
    let server_access = hosted::fetch_access_audit(&service, id, token)?;
    Ok(ShareAuditReport {
        id: record.id.clone(),
        transport: record.kind.as_str(),
        fixed_snapshot: !record.refreshable(),
        status: record.status().to_string(),
        expires_at: record.expires_at.clone(),
        content_hash: record.content_hash.clone(),
        service,
        local_events,
        server_access,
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
    let include_attachments = payload
        .sessions
        .iter()
        .any(|session| !session.entry.attachments.is_empty());
    attached::record_sessions(&sessions)?;
    let report = cloud::sync_pull_capability(conn, backend, capability_id, &payload)?;
    cloud::audit::record_best_effort("share.attach", capability_id, Some(remote.to_string()));
    attached::write(
        capability_id,
        &AttachedCapability {
            remote: remote.to_string(),
            scope: capability.scope.label(),
            sessions,
            include_attachments,
        },
    )?;
    Ok(report)
}

/// Parse a positive duration such as `10m`, `2h`, or `1d` into seconds.
pub fn parse_duration_secs(value: &str) -> Result<i64> {
    let duration = humantime::parse_duration(value).with_context(|| {
        format!("invalid duration `{value}`; use a unit such as 10m, 2h, or 1d")
    })?;
    let seconds = i64::try_from(duration.as_secs()).context("Duration is too large")?;
    ensure!(seconds > 0, "Duration must be positive");
    ensure!(
        duration.subsec_nanos() == 0,
        "Duration must use whole seconds"
    );
    Ok(seconds)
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
    let expiry = Duration::try_seconds(seconds)
        .and_then(|delta| Utc::now().checked_add_signed(delta))
        .context("share expiry is out of the supported date range")?;
    Ok(expiry)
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

/// Publish one frozen Thread Version selection as a device capability. The
/// capability scope is a Version snapshot; recipient attachment hydrates the
/// disclosed records without touching the recipient's Thread head.
pub fn create_device_snapshot_share(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient: &str,
    selection: &ShareSelection,
    id: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
) -> Result<String> {
    ensure_active_expiry(expires_at)?;
    let recipient_key = cloud::load_public_key(backend, recipient)?;
    let id = id.map(str::to_string).unwrap_or_else(|| random_id("cap-"));
    ensure!(
        !id.starts_with("cap-web-"),
        "the `cap-web-` prefix is reserved for hosted links"
    );
    let capability = cloud::create_selection_capability(
        backend,
        library_key,
        &recipient_key,
        selection,
        &id,
        expires_at,
    )?;
    let content_hash = cloud::selection_digest(selection)?;
    let record_count: usize = selection
        .sessions
        .iter()
        .map(|session| session.records.len())
        .sum();
    let audit_detail =
        format!("fixed version snapshot, {record_count} records, digest {content_hash}");
    persist_device_share(
        backend,
        DeviceShareDraft {
            id: &capability.id,
            scope: &selection.scope.label(),
            recipient,
            expires_at,
            source: ShareSource::Scope(selection.scope.clone()),
            revision: capability.revision,
            capability_created_at: capability.created_at.clone(),
            content_hash: Some(content_hash),
            audit_detail,
            include_attachments: selection.include_attachments,
        },
    )?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::{
        attached, list_devices, parse_duration_secs, parse_share_expiry, register_device_with_key,
        revoke_device, revoke_share, AttachedCapability,
    };
    use crate::cloud::LocalDirBackend;

    #[test]
    fn revoking_an_incoming_capability_only_detaches_it() {
        let _guard = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let home = tempfile::tempdir().expect("temporary home");
        std::env::set_var("SIVTR_HOME", home.path());
        attached::write(
            "cap-incoming",
            &AttachedCapability {
                remote: "file:///remote".to_string(),
                scope: "all".to_string(),
                sessions: Vec::new(),
                include_attachments: true,
            },
        )
        .expect("write attachment");
        assert!(attached::is_attached("cap-incoming"));
        let report = revoke_share("cap-incoming", None).expect("detach");
        assert_eq!(report.mode, "detached");
        assert!(!attached::is_attached("cap-incoming"));
    }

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
        assert!(parse_share_expiry("100000000w").is_err());
    }

    #[test]
    fn duration_parser_requires_a_positive_unit() {
        assert_eq!(parse_duration_secs("10m").expect("minutes"), 600);
        assert_eq!(parse_duration_secs("2h").expect("hours"), 7_200);
        assert_eq!(parse_duration_secs("1d").expect("days"), 86_400);
        assert!(parse_duration_secs("10").is_err());
        assert!(parse_duration_secs("0s").is_err());
        assert!(parse_duration_secs("1500ms").is_err());
    }
}
