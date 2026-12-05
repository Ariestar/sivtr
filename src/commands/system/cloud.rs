//! Cloud sync and capability sharing command handlers.

use std::env;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use sivtr_cloud::{backend_for_settings, normalize_remote, StoredCredentials};
use sivtr_core::cloud::{self, CapabilityScope, CloudSettings};
use sivtr_core::share::{self, attached};
use sivtr_core::workspace;

use crate::cli::{
    ShareAction, ShareAttachArgs, ShareCommand, ShareCreateArgs, ShareListArgs, ShareRegisterArgs,
    ShareRevokeArgs, SyncAction, SyncCommand, SyncCredentialsAction, SyncCredentialsCommand,
    SyncCredentialsDeleteArgs, SyncCredentialsSetArgs, SyncCredentialsStatusArgs, SyncGcArgs,
    SyncInitArgs, SyncRemoteArgs,
};

pub fn execute_sync(command: &SyncCommand) -> Result<()> {
    match &command.action {
        SyncAction::Init(args) => sync_init(args),
        SyncAction::Now(args) => sync_now(args),
        SyncAction::Status(args) => sync_status(args),
        SyncAction::Gc(args) => sync_gc(args),
        SyncAction::Credentials(command) => sync_credentials(command),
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
    let recipient_key = share::recipient_key_path(None);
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
    let attached = attached::load_sessions()?;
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

fn share_register(args: &ShareRegisterArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = resolve_share_settings(
        remote.as_deref(),
        "fresh home requires --remote when registering a device",
    )?;
    let backend = backend_for_settings(&settings)?;
    let path = share::recipient_key_path(key_file.as_deref().map(Path::new));
    let secret = share::load_or_create_recipient_key(&path)?;
    share::register_device(backend.as_ref(), &args.device, &secret)?;
    if args.json {
        print_json(&serde_json::json!({ "device": args.device }))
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
    let scope = CapabilityScope::parse(&args.scope)?;
    let expires_at = args.expires.as_deref().map(expiry_datetime).transpose()?;
    let settings = load_settings(None)?;
    let backend = backend_for_settings(&settings)?;
    let library_key = cloud::load_library_key(&settings.key_file)?;
    let id = share::create_device_share(
        backend.as_ref(),
        &library_key,
        recipient,
        scope,
        args.id.as_deref(),
        expires_at,
    )?;
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": id,
            "expires_at": expires_at.map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        }))?;
    } else {
        println!("capability created: {id}");
        println!("attach with: sivtr share attach {id}");
    }
    Ok(())
}

fn hosted_share_create(args: &ShareCreateArgs) -> Result<()> {
    let scope = CapabilityScope::parse(&args.scope)?;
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
    let share = share::create_hosted_share(&selection, expires_at, id)?;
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
    let share = share::create_hosted_share(&selection, Some(expires_at), None)?;
    Ok((share.id, share.url, label))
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

pub(crate) fn web_share_attach(
    remote: Option<&str>,
    capability_id: &str,
    key_file: Option<&str>,
) -> Result<serde_json::Value> {
    let settings = resolve_share_settings(
        remote,
        "fresh home requires --remote when attaching a capability",
    )?;
    let backend = backend_for_settings(&settings)?;
    let recipient_path = share::recipient_key_path(key_file.map(Path::new));
    ensure!(
        recipient_path.exists(),
        "recipient key is missing; run `sivtr share register` first"
    );
    let secret = cloud::load_recipient_key(&recipient_path)?;
    let conn = crate::remote::state_access::open_archive()?;
    let report = share::attach_capability(
        &conn,
        backend.as_ref(),
        &settings.remote,
        capability_id,
        &secret,
    )?;
    Ok(serde_json::to_value(report)?)
}

fn share_attach(args: &ShareAttachArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let value = web_share_attach(remote.as_deref(), &args.capability_id, key_file.as_deref())?;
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
    let mut shares = share::list_shares()?;
    shares.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    if args.json {
        print_json(&serde_json::json!({
            "shares": shares,
            "recovery": share::recovery_records()?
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
    for (path, record) in share::recovery_records()? {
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
        let service = args.service.clone().unwrap_or_else(share::service_url);
        share::revoke_hosted(&service, &args.capability_id, token)?;
        let store = share::ShareStore::open();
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
    let backend = if args.capability_id.starts_with("cap-web-") {
        None
    } else {
        let settings = load_settings(args.remote.as_deref())?;
        Some(backend_for_settings(&settings)?)
    };
    let report = share::revoke_share(&args.capability_id, backend.as_deref())?;
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": args.capability_id,
            "revoked": true,
            "mode": report.mode,
            "local_cleanup_error": report.local_cleanup_error,
        }))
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

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scopes() {
        assert_eq!(CapabilityScope::parse("all").unwrap(), CapabilityScope::All);
        assert_eq!(
            CapabilityScope::parse("session:abc").unwrap(),
            CapabilityScope::Session("abc".into())
        );
        assert!(CapabilityScope::parse("bad").is_err());
    }

    #[test]
    fn rejects_unknown_backend() {
        assert!(sivtr_cloud::backend_for_remote("gs://bucket", None, None, None).is_err());
    }
}
