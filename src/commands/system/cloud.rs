//! Cloud sync and capability sharing command handlers.

use std::env;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use keyring::Entry;
use object_store::{
    aws::{AmazonS3Builder, AmazonS3ConfigKey},
    path::Path as ObjectPath,
    ObjectStore, ObjectStoreExt, PutMode, PutOptions,
};
use serde::{Deserialize, Serialize};
use sivtr_core::cloud::{self, CapabilityScope, CloudBackend, CloudSettings, LocalDirBackend};
use sivtr_core::workspace;

use crate::cli::{
    ShareAction, ShareAttachArgs, ShareCommand, ShareCreateArgs, ShareListArgs, ShareRegisterArgs,
    ShareRevokeArgs, SyncAction, SyncCommand, SyncCredentialsAction, SyncCredentialsCommand,
    SyncCredentialsDeleteArgs, SyncCredentialsSetArgs, SyncCredentialsStatusArgs, SyncGcArgs,
    SyncInitArgs, SyncRemoteArgs,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct AttachedCapability {
    remote: String,
    scope: String,
    sessions: Vec<(String, String)>,
}

pub fn execute_sync(command: &SyncCommand) -> Result<()> {
    match &command.action {
        SyncAction::Init(args) => sync_init(args),
        SyncAction::Now(args) => sync_now(args),
        SyncAction::Status(args) => sync_status(args),
        SyncAction::Gc(args) => sync_gc(args),
        SyncAction::Credentials(command) => sync_credentials(command),
    }
}

const CREDENTIAL_SERVICE: &str = "sivtr-cloud";

#[derive(Debug, Serialize, Deserialize)]
struct StoredCredentials {
    access_key_id: String,
    secret_access_key: String,
    #[serde(default)]
    session_token: Option<String>,
}

fn credential_entry(profile: &str) -> Result<Entry> {
    Entry::new(CREDENTIAL_SERVICE, profile)
        .with_context(|| format!("Failed to open OS keychain profile `{profile}`"))
}

fn load_credentials(profile: &str) -> Result<Option<StoredCredentials>> {
    match credential_entry(profile)?.get_password() {
        Ok(secret) => Ok(Some(
            serde_json::from_str(&secret).context("Stored cloud credentials are invalid")?,
        )),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => {
            Err(error).with_context(|| format!("Failed to read keychain profile `{profile}`"))
        }
    }
}

fn sync_credentials(command: &SyncCredentialsCommand) -> Result<()> {
    match &command.action {
        SyncCredentialsAction::Set(args) => credentials_set(args),
        SyncCredentialsAction::Status(args) => credentials_status(args),
        SyncCredentialsAction::Delete(args) => credentials_delete(args),
    }
}

fn credentials_set(args: &SyncCredentialsSetArgs) -> Result<()> {
    let bytes = std::fs::read(&args.from_file).with_context(|| {
        format!(
            "Failed to read credential file {}",
            args.from_file.display()
        )
    })?;
    let credentials: StoredCredentials =
        serde_json::from_slice(&bytes).context("Credential file must contain JSON")?;
    let value =
        crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebCredentialsSet {
            profile: args.profile.clone(),
            access_key_id: credentials.access_key_id,
            secret_access_key: credentials.secret_access_key,
            session_token: credentials.session_token,
        })?;
    if args.json {
        print_json(&value)?;
    } else {
        println!("credentials stored in OS keychain: {}", args.profile);
    }
    Ok(())
}

fn credentials_status(args: &SyncCredentialsStatusArgs) -> Result<()> {
    let value = crate::remote::ipc::web(
        crate::remote::protocol::LocalRequest::WebCredentialsStatus {
            profile: args.profile.clone(),
        },
    )?;
    if args.json {
        print_json(&value)?;
    } else {
        println!(
            "{}: {}",
            args.profile,
            if value["configured"].as_bool().unwrap_or(false) {
                "configured"
            } else {
                "not configured"
            }
        );
    }
    Ok(())
}

fn credentials_delete(args: &SyncCredentialsDeleteArgs) -> Result<()> {
    let value = crate::remote::ipc::web(
        crate::remote::protocol::LocalRequest::WebCredentialsDelete {
            profile: args.profile.clone(),
        },
    )?;
    if args.json {
        print_json(&value)?;
    } else {
        println!("credentials deleted from OS keychain: {}", args.profile);
    }
    Ok(())
}

pub(crate) fn web_credentials_status(profile: &str) -> Result<bool> {
    Ok(load_credentials(profile)?.is_some())
}

pub(crate) fn web_credentials_set(
    profile: &str,
    access_key_id: &str,
    secret_access_key: &str,
    session_token: Option<&str>,
) -> Result<()> {
    ensure!(
        !access_key_id.trim().is_empty(),
        "access_key_id is required"
    );
    ensure!(
        !secret_access_key.trim().is_empty(),
        "secret_access_key is required"
    );
    let credentials = StoredCredentials {
        access_key_id: access_key_id.trim().to_string(),
        secret_access_key: secret_access_key.trim().to_string(),
        session_token: session_token
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
    };
    credential_entry(profile)?
        .set_password(&serde_json::to_string(&credentials)?)
        .with_context(|| format!("Failed to store keychain profile `{profile}`"))?;
    Ok(())
}

pub(crate) fn web_credentials_delete(profile: &str) -> Result<()> {
    match credential_entry(profile)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error).context("Failed to delete keychain profile"),
    }
}

pub fn execute_share(command: &ShareCommand) -> Result<()> {
    match &command.action {
        ShareAction::Register(args) => share_register(args),
        ShareAction::Create(args) => share_create(args),
        ShareAction::Attach(args) => share_attach(args),
        ShareAction::Revoke(args) => share_revoke(args),
        ShareAction::List(args) => share_list(args),
    }
}

pub(crate) fn web_sync_init(
    remote: &str,
    key_file: Option<&str>,
    credential_profile: Option<&str>,
    s3_region: Option<&str>,
    s3_endpoint: Option<&str>,
) -> Result<serde_json::Value> {
    ensure!(
        cloud::load_settings()?.is_none(),
        "cloud sync is already initialized; remove {}",
        cloud::settings_path().display()
    );
    let settings = CloudSettings {
        remote: normalize_remote(remote)?,
        key_file: key_file
            .map(PathBuf::from)
            .unwrap_or_else(|| workspace::home_dir().join("cloud.key")),
        credential_profile: credential_profile.map(str::to_string),
        s3_region: s3_region.map(str::to_string),
        s3_endpoint: s3_endpoint.map(str::to_string),
    };
    let backend = backend_for_settings(&settings)?;
    cloud::create_library_key(&settings.key_file)?;
    let recipient_key = recipient_key_path(None);
    if !recipient_key.exists() {
        cloud::create_recipient_key(&recipient_key)?;
    }
    cloud::register_public_key(
        backend.as_ref(),
        &device_id()?,
        &cloud::recipient_public_key(&cloud::load_recipient_key(&recipient_key)?),
    )?;
    cloud::save_settings(&settings)?;
    Ok(serde_json::to_value(settings)?)
}

fn sync_init(args: &SyncInitArgs) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebSyncInit {
        remote: normalize_remote(&args.remote)?,
        key_file: args.key_file.as_ref().map(absolute_cli_path).transpose()?,
        credential_profile: args.credential_profile.clone(),
        s3_region: args.s3_region.clone(),
        s3_endpoint: args.s3_endpoint.clone(),
    })?;
    if args.json {
        print_json(&value)
    } else {
        println!("cloud sync initialized");
        println!("remote: {}", value["remote"].as_str().unwrap_or(""));
        println!("key file: {}", value["key_file"].as_str().unwrap_or(""));
        Ok(())
    }
}

fn absolute_cli_path(path: &PathBuf) -> Result<String> {
    let absolute = std::path::absolute(path)?;
    absolute
        .to_str()
        .map(str::to_string)
        .context("--key-file path is not valid UTF-8")
}

fn sync_now(args: &SyncRemoteArgs) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebCloudSync {
        remote: args.remote.as_deref().map(normalize_remote).transpose()?,
        key_file: args.key_file.as_ref().map(absolute_cli_path).transpose()?,
        prune: args.prune,
    })?;
    if args.json {
        print_json(&value)?;
        return Ok(());
    }
    let pushed = &value["pushed"];
    let pulled = &value["pulled"];
    println!(
        "sync generation {}: {} pushed, {} removed, {} added, {} unchanged",
        pushed["generation"].as_u64().unwrap_or(0),
        pushed["sessions_written"].as_u64().unwrap_or(0),
        pushed["sessions_removed"].as_u64().unwrap_or(0),
        pulled["sessions_added"].as_u64().unwrap_or(0),
        pulled["sessions_unchanged"].as_u64().unwrap_or(0)
    );
    if let Some(conflicts) = pulled["conflicts"].as_array() {
        for conflict in conflicts {
            if let Some(conflict) = conflict.as_str() {
                println!("conflict: {conflict}");
            }
        }
    }
    Ok(())
}

pub(crate) fn web_sync_now(
    remote_override: Option<&str>,
    key_file: Option<&str>,
    prune: bool,
) -> Result<serde_json::Value> {
    let mut settings = load_settings(remote_override)?;
    if let Some(key_file) = key_file {
        settings.key_file = PathBuf::from(key_file);
    }
    let backend = backend_for_settings(&settings)?;
    let key = cloud::load_library_key(&settings.key_file)?;
    let mut conn = crate::remote::state_access::open_archive()?;
    let attached = load_attached_sessions()?;
    let pushed =
        cloud::sync_push_excluding(&conn, backend.as_ref(), &key, &device_id()?, &attached)?;
    let pulled = cloud::sync_pull(&conn, backend.as_ref(), &key)?;
    let reclaimed = if prune {
        Some(cloud::reclaim_cache(
            &mut conn,
            backend.as_ref(),
            &key,
            &CapabilityScope::All,
        )?)
    } else {
        None
    };
    Ok(serde_json::json!({
        "pushed": pushed,
        "pulled": pulled,
        "reclaimed": reclaimed,
    }))
}

fn sync_status(args: &SyncRemoteArgs) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebCloudStatus {
        remote: args.remote.as_deref().map(normalize_remote).transpose()?,
        key_file: args.key_file.as_ref().map(absolute_cli_path).transpose()?,
    })?;
    if value.is_null() {
        bail!("cloud sync is not initialized; run `sivtr sync init`");
    }
    if args.json {
        print_json(&value)?;
        return Ok(());
    }
    println!(
        "remote generation: {}",
        value["generation"].as_u64().unwrap_or(0)
    );
    println!(
        "sessions: {} local, {} remote",
        value["local_sessions"].as_u64().unwrap_or(0),
        value["remote_sessions"].as_u64().unwrap_or(0)
    );
    println!(
        "storage: {} bytes referenced by the catalog, {} bytes logical, {} unique chunks",
        value["stored_bytes"].as_u64().unwrap_or(0),
        value["logical_bytes"].as_u64().unwrap_or(0),
        value["unique_chunks"].as_u64().unwrap_or(0)
    );
    for missing in value["missing"].as_array().into_iter().flatten() {
        if let Some(missing) = missing.as_str() {
            println!("missing: {missing}");
        }
    }
    for changed in value["changed"].as_array().into_iter().flatten() {
        if let Some(changed) = changed.as_str() {
            println!("changed: {changed}");
        }
    }
    Ok(())
}

fn sync_gc(args: &SyncGcArgs) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebCloudGc {
        remote: args.remote.as_deref().map(normalize_remote).transpose()?,
        key_file: args.key_file.as_ref().map(absolute_cli_path).transpose()?,
        grace_hours: args.grace_hours,
        dry_run: args.dry_run,
    })?;
    if args.json {
        print_json(&value)
    } else {
        println!(
            "generation {}: {} scanned, {} referenced, {} orphaned, {} retained",
            value["generation"].as_u64().unwrap_or(0),
            value["scanned"].as_u64().unwrap_or(0),
            value["referenced"].as_u64().unwrap_or(0),
            value["orphaned"].as_u64().unwrap_or(0),
            value["retained"].as_u64().unwrap_or(0)
        );
        if args.dry_run {
            println!(
                "eligible for deletion: {} objects, {} bytes",
                value["deleted"].as_u64().unwrap_or(0),
                value["bytes_deleted"].as_u64().unwrap_or(0)
            );
        } else {
            println!(
                "deleted: {} objects, {} bytes",
                value["deleted"].as_u64().unwrap_or(0),
                value["bytes_deleted"].as_u64().unwrap_or(0)
            );
        }
        Ok(())
    }
}

fn resolve_share_settings(
    remote_override: Option<&str>,
    missing_message: &str,
) -> Result<CloudSettings> {
    let mut settings = cloud::load_settings()?.unwrap_or(CloudSettings {
        remote: String::new(),
        key_file: PathBuf::new(),
        credential_profile: None,
        s3_region: None,
        s3_endpoint: None,
    });
    if let Some(remote) = remote_override {
        settings.remote = remote.to_string();
    }
    ensure!(!settings.remote.is_empty(), "{missing_message}");
    Ok(settings)
}

pub(crate) fn web_share_register(
    remote: Option<&str>,
    device: &str,
    key_file: Option<&str>,
) -> Result<serde_json::Value> {
    let settings = resolve_share_settings(
        remote,
        "fresh home requires --remote when registering a device",
    )?;
    let backend = backend_for_settings(&settings)?;
    let path = recipient_key_path(key_file.map(Path::new));
    let secret = if path.exists() {
        cloud::load_recipient_key(&path)?
    } else {
        cloud::create_recipient_key(&path)?
    };
    cloud::register_public_key(
        backend.as_ref(),
        device,
        &cloud::recipient_public_key(&secret),
    )?;
    Ok(serde_json::json!({ "device": device }))
}

fn share_register(args: &ShareRegisterArgs) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebShareRegister {
        remote: args.remote.as_deref().map(normalize_remote).transpose()?,
        device: args.device.clone(),
        key_file: args.key_file.as_ref().map(absolute_cli_path).transpose()?,
    })?;
    if args.json {
        print_json(&value)
    } else {
        println!("registered device: {}", args.device);
        Ok(())
    }
}

fn share_create(args: &ShareCreateArgs) -> Result<()> {
    if let Some(recipient) = &args.to {
        return device_share_create(args, recipient);
    }
    hosted_share_create(args)
}

fn device_share_create(args: &ShareCreateArgs, recipient: &str) -> Result<()> {
    ensure!(
        !args
            .id
            .as_deref()
            .is_some_and(|id| id.starts_with("cap-web-")),
        "the `cap-web-` prefix is reserved for hosted links"
    );
    let expires_at = args
        .expires
        .as_deref()
        .map(expiry_datetime)
        .transpose()?
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    let value =
        crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebCapabilityCreate {
            scope: args.scope.clone(),
            recipient: recipient.to_string(),
            id: args.id.clone(),
            expires_at,
        })?;
    if args.json {
        print_json(&value)?;
    } else {
        let id = value["capability_id"].as_str().unwrap_or("");
        println!("capability created: {id}");
        println!("attach with: sivtr share attach {id}");
    }
    Ok(())
}

fn hosted_share_create(args: &ShareCreateArgs) -> Result<()> {
    let scope = parse_scope(&args.scope)?;
    let expires_at = args.expires.as_deref().map(expiry_datetime).transpose()?;
    let (id, url) = create_hosted_share(&scope, expires_at, args.id.clone())?;
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": id,
            "url": url,
            "mode": "hosted",
        }))?;
    } else {
        println!("capability created: {id}");
        println!("url: {url}");
    }
    Ok(())
}

fn create_hosted_share(
    scope: &CapabilityScope,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    id: Option<String>,
) -> Result<(String, String)> {
    let conn = crate::remote::state_access::open_archive()?;
    let selection = cloud::ShareSelection::from_scope(&conn, scope)?;
    upload_hosted_selection(selection, expires_at, id)
}

fn upload_hosted_selection(
    selection: cloud::ShareSelection,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    id: Option<String>,
) -> Result<(String, String)> {
    let share = sivtr_core::share_service::create_hosted(&selection, expires_at, id)?;
    let record = sivtr_core::share_registry::ShareRecord {
        id: share.id.clone(),
        kind: sivtr_core::share_registry::ShareKind::Hosted,
        scope: Some(selection.scope.label()),
        recipient: None,
        url: Some(share.url.clone()),
        service: Some(share.service.clone()),
        revoke_token: Some(share.revoke_token.clone()),
        size_bytes: Some(share.bytes),
        created_at: chrono::Utc::now().to_rfc3339(),
        expires_at: expires_at
            .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    };
    sivtr_core::share_registry::ShareStore::open().persist_hosted(&record)?;
    Ok((share.id, share.url))
}

/// Create a hosted read-only web link for one archived session using the
/// configured TUI default lifetime.
pub(crate) fn share_session_to_web(session_id: &str) -> Result<(String, String, String)> {
    ensure!(!session_id.is_empty(), "session id is required");
    let (expires_at, label) = share_expiry()?;
    let (id, url) = create_hosted_share(
        &CapabilityScope::Session(session_id.to_string()),
        Some(expires_at),
        None,
    )?;
    Ok((id, url, label))
}

/// Create a hosted read-only web link for an explicit record/part selection.
pub(crate) fn share_selection_to_web(
    anchors: &[sivtr_core::record::WorkRef],
) -> Result<(String, String, String)> {
    ensure!(!anchors.is_empty(), "share selection is empty");
    let (expires_at, label) = share_expiry()?;
    let conn = crate::remote::state_access::open_archive()?;
    let selection = cloud::ShareSelection::from_anchors(&conn, anchors)?;
    let (id, url) = upload_hosted_selection(selection, Some(expires_at), None)?;
    Ok((id, url, label))
}

fn share_expiry() -> Result<(chrono::DateTime<chrono::Utc>, String)> {
    let config = sivtr_core::config::SivtrConfig::load()?;
    let label = config.share.expires;
    let expires_at = expiry_datetime(&label)
        .with_context(|| format!("invalid share.expires `{label}` in config.toml"))?;
    Ok((expires_at, label))
}

fn expiry_datetime(value: &str) -> Result<chrono::DateTime<chrono::Utc>> {
    let duration = match value {
        "2h" => chrono::Duration::hours(2),
        "1d" => chrono::Duration::days(1),
        "3d" => chrono::Duration::days(3),
        "7d" => chrono::Duration::days(7),
        "30d" => chrono::Duration::days(30),
        _ => bail!("--expires must be one of 2h, 1d, 3d, 7d, 30d"),
    };
    Ok(chrono::Utc::now() + duration)
}

fn revoke_hosted_share(id: &str) -> Result<()> {
    let store = sivtr_core::share_registry::ShareStore::open();
    let mut revoked = false;
    // A failed registry write during creation leaves a recovery file instead.
    // Read those first so a corrupt registry cannot block recovery.
    for (path, record) in store.recovery_records()? {
        if record.id != id {
            continue;
        }
        let service = record
            .service
            .clone()
            .unwrap_or_else(sivtr_core::share_service::service_url);
        let token = record
            .revoke_token
            .as_deref()
            .context("recovered hosted share has no revoke token")?;
        sivtr_core::share_service::revoke_hosted(&service, id, token)?;
        store.remove_recovery(&path)?;
        revoked = true;
    }
    match store.get(id) {
        Ok(Some(record)) => {
            let service = record
                .service
                .clone()
                .unwrap_or_else(sivtr_core::share_service::service_url);
            let token = record
                .revoke_token
                .as_deref()
                .context("hosted share has no revoke token")?;
            sivtr_core::share_service::revoke_hosted(&service, id, token)?;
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

pub(crate) fn web_share_attach(
    remote: Option<&str>,
    capability_id: &str,
    key_file: Option<&str>,
) -> Result<serde_json::Value> {
    ensure!(
        !capability_id.starts_with("cap-web-"),
        "hosted web links are read-only and cannot be attached; share with `--to <device>` for device import"
    );
    let settings = resolve_share_settings(
        remote,
        "fresh home requires --remote when attaching a capability",
    )?;
    let backend = backend_for_settings(&settings)?;
    let capability = cloud::read_capability(backend.as_ref(), capability_id)?
        .with_context(|| format!("capability `{capability_id}` is unavailable"))?;
    let recipient_path = recipient_key_path(key_file.map(Path::new));
    ensure!(
        recipient_path.exists(),
        "recipient key is missing; run `sivtr share register` first"
    );
    let payload =
        cloud::unwrap_capability(&capability, &cloud::load_recipient_key(&recipient_path)?)?;
    let attached_session_ids: Vec<(String, String)> = payload
        .sessions
        .iter()
        .map(|scoped| {
            (
                scoped.entry.provider.clone(),
                scoped.entry.session_id.clone(),
            )
        })
        .collect();
    record_attached_sessions(&attached_session_ids)?;
    let conn = crate::remote::state_access::open_archive()?;
    let report = cloud::sync_pull_capability(&conn, backend.as_ref(), capability_id, &payload)?;
    let attached = AttachedCapability {
        remote: settings.remote.clone(),
        scope: capability.scope.label(),
        sessions: payload
            .sessions
            .iter()
            .map(|scoped| {
                (
                    scoped.entry.provider.clone(),
                    scoped.entry.session_id.clone(),
                )
            })
            .collect(),
    };
    let state_path = attached_state_path(capability_id);
    if let Some(parent) = state_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&state_path, toml::to_string(&attached)?)?;
    Ok(serde_json::to_value(report)?)
}

fn share_attach(args: &ShareAttachArgs) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebShareAttach {
        remote: args.remote.as_deref().map(normalize_remote).transpose()?,
        capability_id: args.capability_id.clone(),
        key_file: args.key_file.as_ref().map(absolute_cli_path).transpose()?,
    })?;
    if args.json {
        print_json(&value)
    } else {
        println!(
            "attached {}: {} sessions added, {} unchanged",
            args.capability_id,
            value["sessions_added"].as_u64().unwrap_or(0),
            value["sessions_unchanged"].as_u64().unwrap_or(0)
        );
        if let Some(conflicts) = value["conflicts"].as_array() {
            for conflict in conflicts {
                if let Some(conflict) = conflict.as_str() {
                    println!("conflict: {conflict}");
                }
            }
        }
        Ok(())
    }
}

fn share_list(args: &ShareListArgs) -> Result<()> {
    let store = sivtr_core::share_registry::ShareStore::open();
    let mut shares = store.list()?;
    shares.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    if args.json {
        print_json(&serde_json::json!({
            "shares": shares,
            "recovery": store
                .recovery_records()?
                .into_iter()
                .map(|(path, record)| serde_json::json!({
                    "id": record.id,
                    "path": path.display().to_string(),
                    "service": record.service,
                }))
                .collect::<Vec<_>>(),
        }))?;
        return Ok(());
    }
    if shares.is_empty() {
        println!("no shares on this device");
    }
    for share in shares {
        let target = share
            .url
            .as_deref()
            .or(share.recipient.as_deref())
            .unwrap_or("-");
        let size = share
            .size_bytes
            .map(|bytes| format!("{} bytes", bytes))
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            share.id,
            share.kind.as_str(),
            share.scope.as_deref().unwrap_or("-"),
            target,
            share.status(),
            share.expires_at.as_deref().unwrap_or("-"),
            size
        );
    }
    for (path, record) in store.recovery_records()? {
        println!(
            "{}\trecovery\t-\t{}\tunrecorded\t-\t{}",
            record.id,
            record.service.as_deref().unwrap_or("-"),
            path.display()
        );
    }
    Ok(())
}

fn share_revoke(args: &ShareRevokeArgs) -> Result<()> {
    if let Some(token) = args.token.as_deref() {
        let service = args
            .service
            .clone()
            .unwrap_or_else(sivtr_core::share_service::service_url);
        sivtr_core::share_service::revoke_hosted(&service, &args.capability_id, token)?;
        let store = sivtr_core::share_registry::ShareStore::open();
        let _ = store.remove_if_token(&args.capability_id, token);
        if let Ok(recovered) = store.recovery_records() {
            for (path, record) in recovered {
                if record.id == args.capability_id {
                    let _ = store.remove_recovery(&path);
                }
            }
        }
        if args.json {
            print_json(&serde_json::json!({
                "capability_id": args.capability_id,
                "revoked": true,
                "mode": "hosted",
            }))?;
        } else {
            println!("revoked capability: {}", args.capability_id);
        }
        return Ok(());
    }
    if args.capability_id.starts_with("cap-web-") {
        revoke_hosted_share(&args.capability_id)?;
        if args.json {
            print_json(&serde_json::json!({
                "capability_id": args.capability_id,
                "revoked": true,
                "mode": "hosted",
            }))?;
        } else {
            println!("revoked capability: {}", args.capability_id);
        }
        return Ok(());
    }
    let value =
        crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebCapabilityRevoke {
            id: args.capability_id.clone(),
            remote: args.remote.as_deref().map(normalize_remote).transpose()?,
        })?;
    if args.json {
        print_json(&value)
    } else {
        println!("revoked capability: {}", args.capability_id);
        Ok(())
    }
}

pub(crate) fn load_settings(remote_override: Option<&str>) -> Result<CloudSettings> {
    let mut settings =
        cloud::load_settings()?.context("cloud sync is not initialized; run `sivtr sync init`")?;
    if let Some(remote) = remote_override {
        settings.remote = remote.to_string();
    }
    Ok(settings)
}

fn recipient_key_path(override_path: Option<&Path>) -> PathBuf {
    override_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| workspace::home_dir().join("recipient.key"))
}

pub(crate) fn web_attached_remote(id: &str) -> Result<Option<String>> {
    if attached_state_path(id).exists() {
        Ok(Some(load_attached_capability(id)?.remote))
    } else {
        Ok(None)
    }
}

pub(crate) fn web_forget_attached(id: &str) {
    let _ = std::fs::remove_file(attached_state_path(id));
}

fn attached_state_path(id: &str) -> PathBuf {
    workspace::home_dir()
        .join("caps")
        .join(format!("{id}.toml"))
}

fn attached_sessions_path() -> PathBuf {
    workspace::home_dir().join("attached-sessions.json")
}

fn load_attached_capability(id: &str) -> Result<AttachedCapability> {
    let path = attached_state_path(id);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("capability `{}` is not attached", id))?;
    toml::from_str(&text).context("Failed to read attached capability")
}

pub(crate) fn load_attached_sessions() -> Result<std::collections::BTreeSet<(String, String)>> {
    let path = attached_sessions_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(std::collections::BTreeSet::new());
        }
        Err(error) => {
            return Err(error).with_context(|| format!("Failed to read {}", path.display()));
        }
    };
    serde_json::from_str(&text).with_context(|| format!("Failed to parse {}", path.display()))
}

fn record_attached_sessions(sessions: &[(String, String)]) -> Result<()> {
    let path = attached_sessions_path();
    let mut known = load_attached_sessions()?;
    known.extend(sessions.iter().cloned());
    let entries: Vec<serde_json::Value> = known
        .iter()
        .map(|(provider, session_id)| serde_json::json!([provider, session_id]))
        .collect();
    std::fs::write(&path, serde_json::to_string_pretty(&entries)?)
        .with_context(|| format!("Failed to write {}", path.display()))
}

pub(crate) fn parse_scope(value: &str) -> Result<CapabilityScope> {
    match value {
        "all" => Ok(CapabilityScope::All),
        value if value.starts_with("session:") => {
            let id = value
                .strip_prefix("session:")
                .expect("checked by starts_with");
            ensure!(!id.is_empty(), "session scope requires an id");
            Ok(CapabilityScope::Session(id.to_string()))
        }
        value if value.starts_with("provider:") => {
            let provider = value
                .strip_prefix("provider:")
                .expect("checked by starts_with");
            ensure!(!provider.is_empty(), "provider scope requires a name");
            Ok(CapabilityScope::Provider(provider.to_string()))
        }
        _ => bail!("scope must be all, session:<id>, or provider:<name>"),
    }
}

pub(crate) fn device_id() -> Result<String> {
    let name = env::var("SIVTR_DEVICE_NAME")
        .or_else(|_| env::var("COMPUTERNAME"))
        .or_else(|_| env::var("HOSTNAME"))
        .unwrap_or_else(|_| "sivtr-device".to_string());
    let normalized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let normalized = normalized.trim_matches('-');
    ensure!(!normalized.is_empty(), "device name is empty");
    Ok(normalized.to_string())
}

pub(crate) fn random_token(bytes: usize) -> String {
    let mut data = vec![0_u8; bytes];
    getrandom::fill(&mut data).expect("OS random source unavailable");
    URL_SAFE_NO_PAD.encode(data)
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub(crate) fn normalize_remote(remote: &str) -> Result<String> {
    if let Some(path) = remote.strip_prefix("file://") {
        let path = PathBuf::from(path);
        let absolute = if path.is_absolute() {
            path
        } else {
            env::current_dir()
                .context("Failed to resolve current directory")?
                .join(path)
        };
        return Ok(format!(
            "file://{}",
            absolute.to_string_lossy().replace('\\', "/")
        ));
    }
    Ok(remote.to_string())
}

pub(crate) fn backend_for_settings(settings: &CloudSettings) -> Result<Box<dyn CloudBackend>> {
    backend_for_remote(
        &settings.remote,
        settings.credential_profile.as_deref(),
        settings.s3_region.as_deref(),
        settings.s3_endpoint.as_deref(),
    )
}

fn backend_for_remote(
    remote: &str,
    credential_profile: Option<&str>,
    region_override: Option<&str>,
    endpoint_override: Option<&str>,
) -> Result<Box<dyn CloudBackend>> {
    if let Some(path) = remote.strip_prefix("file://") {
        ensure!(!path.is_empty(), "file:// remote requires a path");
        return Ok(Box::new(LocalDirBackend::new(PathBuf::from(path))));
    }
    if let Some(rest) = remote.strip_prefix("s3://") {
        let (bucket, prefix) = match rest.split_once('/') {
            Some((bucket, prefix)) => (bucket, prefix),
            None => (rest, ""),
        };
        ensure!(!bucket.is_empty(), "s3:// remote requires a bucket");
        let region = region_override
            .map(str::to_string)
            .or_else(|| env::var("SIVTR_S3_REGION").ok())
            .or_else(|| env::var("AWS_REGION").ok())
            .unwrap_or_else(|| "auto".to_string());
        let mut builder = if credential_profile.is_some() {
            AmazonS3Builder::new()
        } else {
            AmazonS3Builder::from_env()
        }
        .with_bucket_name(bucket)
        .with_region(region);
        if let Some(profile) = credential_profile {
            let credentials = load_credentials(profile)?.with_context(|| {
                format!("credential profile `{profile}` is not configured; run `sivtr sync credentials set`")
            })?;
            builder = builder
                .with_access_key_id(credentials.access_key_id)
                .with_secret_access_key(credentials.secret_access_key);
            if let Some(token) = credentials.session_token {
                builder = builder.with_token(token);
            }
        }
        if let Some(endpoint) = endpoint_override
            .map(str::to_string)
            .or_else(|| env::var("SIVTR_S3_ENDPOINT").ok())
            .or_else(|| env::var("AWS_ENDPOINT_URL").ok())
        {
            builder = builder
                .with_config(AmazonS3ConfigKey::S3Endpoint, endpoint)
                .with_allow_http(true);
        }
        let store = builder
            .build()
            .context("Failed to configure S3-compatible cloud backend")?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("Failed to create the S3 runtime")?;
        return Ok(Box::new(S3Backend {
            store,
            prefix: prefix.trim_matches('/').to_string(),
            runtime,
        }));
    }
    bail!("unsupported cloud remote `{remote}`; use file:// or s3://");
}

struct S3Backend {
    store: object_store::aws::AmazonS3,
    prefix: String,
    runtime: tokio::runtime::Runtime,
}

impl S3Backend {
    fn path(&self, key: &str) -> ObjectPath {
        if self.prefix.is_empty() {
            ObjectPath::from(key)
        } else {
            ObjectPath::from(format!("{}/{}", self.prefix, key))
        }
    }

    fn put_with_retry(&self, key: &str, bytes: &[u8], mode: PutMode) -> Result<bool> {
        const ATTEMPTS: usize = 3;
        self.runtime.block_on(async {
            let path = self.path(key);
            let mut prior_error = None;
            // R2 can accept a PUT and still drop the connection before the response.
            for attempt in 0..ATTEMPTS {
                let options = PutOptions {
                    mode: mode.clone(),
                    ..Default::default()
                };
                match self
                    .store
                    .put_opts(&path, bytes.to_vec().into(), options)
                    .await
                {
                    Ok(_) => return Ok(true),
                    Err(object_store::Error::AlreadyExists { .. }) => {
                        // A later create may find the object written by an
                        // earlier attempt that lost its response.
                        return prior_error.map_or(Ok(false), Err);
                    }
                    Err(error) if attempt + 1 == ATTEMPTS => return Err(error.into()),
                    Err(error) => {
                        prior_error = Some(error.into());
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            }
            unreachable!("retry loop returns on every path")
        })
    }
}

impl CloudBackend for S3Backend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        self.put_with_retry(key, bytes, PutMode::Overwrite)
            .map(|_| ())
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        self.put_with_retry(key, bytes, PutMode::Create)
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.runtime.block_on(async {
            match self.store.get(&self.path(key)).await {
                Ok(result) => Ok(Some(result.bytes().await?.as_ref().to_vec())),
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(error) => Err(anyhow::Error::from(error)),
            }
        })
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.runtime.block_on(async {
            self.store
                .delete(&self.path(key))
                .await
                .map_err(anyhow::Error::from)
        })
    }

    fn list(&self, _prefix: &str) -> Result<Vec<cloud::CloudObject>> {
        bail!("garbage collection is not supported for s3:// remotes yet")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scopes() {
        assert_eq!(parse_scope("all").unwrap(), CapabilityScope::All);
        assert_eq!(
            parse_scope("session:abc").unwrap(),
            CapabilityScope::Session("abc".into())
        );
        assert!(parse_scope("bad").is_err());
    }

    #[test]
    fn rejects_unknown_backend() {
        assert!(backend_for_remote("gs://bucket", None, None, None).is_err());
    }
}
