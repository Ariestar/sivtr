use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{json, Value};
use sivtr_cloud::{
    backend_for_settings, settings_for_init, web_credentials_delete, web_credentials_set,
    web_credentials_status,
};
use sivtr_core::archive::{db_path, store};
use sivtr_core::cloud::CapabilityScope;
use sivtr_core::share::{self, attached};
use sivtr_core::storage;
use sivtr_core::workspace::home_dir;

pub fn system_info() -> Result<Value> {
    let home = home_dir();
    let archive = home.join("cache").join("archive.db");
    let archive_bytes = [
        archive.clone(),
        PathBuf::from(format!("{}-wal", archive.display())),
        PathBuf::from(format!("{}-shm", archive.display())),
    ]
    .iter()
    .map(|path| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0))
    .sum::<u64>();
    let config = home.join("config.toml");
    let cloud = home.join("cloud.toml");
    // Diagnostics must still render when cloud.toml is incomplete or invalid;
    // strict `CloudSettings` loading is for cloud operations, not this view.
    let cloud_table = std::fs::read_to_string(&cloud)
        .ok()
        .and_then(|text| toml::from_str::<toml::Table>(&text).ok())
        .unwrap_or_default();
    let setting = |key: &str| {
        cloud_table
            .get(key)
            .and_then(toml::Value::as_str)
            .map(str::to_string)
    };
    let env = |key: &str| std::env::var(key).ok();
    Ok(json!({
        "home": home,
        "archiveDb": archive,
        "archiveBytes": archive_bytes,
        "configPath": config,
        "cloudConfigPath": cloud,
        "hasConfig": config.exists(),
        "hasCloud": cloud.exists(),
        "s3": {
            "region": setting("s3_region").or_else(|| env("SIVTR_S3_REGION")).or_else(|| env("AWS_REGION")),
            "endpoint": setting("s3_endpoint").or_else(|| env("SIVTR_S3_ENDPOINT")).or_else(|| env("AWS_ENDPOINT_URL")),
            "hasAccessKey": env("AWS_ACCESS_KEY_ID").is_some(),
            "hasSecretKey": env("AWS_SECRET_ACCESS_KEY").is_some(),
            "hasSessionToken": env("AWS_SESSION_TOKEN").is_some(),
        },
        "cloudSettings": {
            "credentialProfile": setting("credential_profile"),
            "s3Region": setting("s3_region"),
            "s3Endpoint": setting("s3_endpoint"),
        },
        "stats": super::web_data::stats()?,
    }))
}

fn config_path() -> PathBuf {
    home_dir().join("config.toml")
}

pub fn config_read() -> Result<Value> {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(json!({ "text": text, "exists": true })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(json!({ "text": "", "exists": false }))
        }
        Err(error) => Err(error).with_context(|| format!("Failed to read {}", path.display())),
    }
}

pub fn config_create(text: &str) -> Result<Value> {
    use std::io::Write;
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            file.write_all(text.as_bytes())
                .with_context(|| format!("Failed to write {}", path.display()))?;
            Ok(json!({ "created": true }))
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Ok(json!({ "created": false }))
        }
        Err(error) => Err(error).with_context(|| format!("Failed to create {}", path.display())),
    }
}

pub fn config_write(text: &str) -> Result<Value> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    let temporary = format!("{}.web.tmp", path.display());
    std::fs::write(&temporary, text).with_context(|| format!("Failed to write {}", temporary))?;
    std::fs::rename(&temporary, &path)
        .with_context(|| format!("Failed to replace {}", path.display()))?;
    Ok(json!({ "saved": true }))
}

pub fn storage_report() -> Result<Value> {
    let mut report = serde_json::to_value(storage::report(&home_dir())?)
        .context("Failed to encode storage report")?;
    let conn = sivtr_core::archive::open()?;
    report["offloaded_sessions"] = serde_json::to_value(store::list_offloaded(&conn)?)
        .context("Failed to encode offloaded sessions")?;
    Ok(report)
}

pub fn storage_action(
    action: &str,
    dry_run: bool,
    include_bm25: bool,
    apply: bool,
) -> Result<Value> {
    match action {
        "vacuum" => {
            let report = storage::vacuum(&db_path(), dry_run)?;
            Ok(serde_json::to_value(report)?)
        }
        "prune-cache" => {
            let cache_dir = home_dir().join("cache");
            let entries = storage::prune_cache_files(&cache_dir, include_bm25)?;
            if apply {
                let (removed, freed) = storage::remove_cache_files(&cache_dir, &entries)?;
                Ok(json!({ "removed": removed, "freed_bytes": freed, "entries": entries }))
            } else {
                Ok(json!({ "removed": 0, "freed_bytes": 0, "entries": entries }))
            }
        }
        other => anyhow::bail!("Unsupported storage action `{other}`"),
    }
}

pub fn cloud_status(remote_override: Option<&str>, key_file: Option<&str>) -> Result<Value> {
    let Some(settings) =
        sivtr_core::cloud::settings_with_optional_overrides(remote_override, key_file)?
    else {
        return Ok(Value::Null);
    };
    let backend = backend_for_settings(&settings)?;
    let view = sivtr_core::cloud::sync_status_with_settings(&settings, backend.as_ref())?;
    Ok(serde_json::to_value(view)?)
}

pub fn cloud_sync(
    remote_override: Option<&str>,
    key_file: Option<&str>,
    prune: bool,
) -> Result<Value> {
    let settings = sivtr_core::cloud::settings_with_overrides(remote_override, key_file)?;
    let backend = backend_for_settings(&settings)?;
    let report = sivtr_core::cloud::sync_now_with_settings(&settings, backend.as_ref(), prune)?;
    Ok(serde_json::to_value(report)?)
}

pub fn cloud_gc(
    remote_override: Option<&str>,
    key_file: Option<&str>,
    grace_hours: u64,
    dry_run: bool,
) -> Result<Value> {
    let settings = sivtr_core::cloud::settings_with_overrides(remote_override, key_file)?;
    let backend = backend_for_settings(&settings)?;
    let report =
        sivtr_core::cloud::gc_with_settings(&settings, backend.as_ref(), grace_hours, dry_run)?;
    Ok(serde_json::to_value(report)?)
}

pub fn share_register(remote: Option<&str>, device: &str, key_file: Option<&str>) -> Result<Value> {
    let remote = remote.map(sivtr_cloud::normalize_remote).transpose()?;
    let settings = sivtr_core::cloud::settings_for_share(remote.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    share::register_device_with_key(backend.as_ref(), device, key_file.map(Path::new))?;
    Ok(json!({ "device": device }))
}

pub fn share_attach(
    remote: Option<&str>,
    capability_id: &str,
    key_file: Option<&str>,
) -> Result<Value> {
    let remote = remote.map(sivtr_cloud::normalize_remote).transpose()?;
    let settings = sivtr_core::cloud::settings_for_share(remote.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let report = share::attach_capability_with_settings(
        &settings,
        backend.as_ref(),
        capability_id,
        key_file.map(Path::new),
    )?;
    Ok(serde_json::to_value(report)?)
}

pub fn sync_init(
    remote: &str,
    key_file: Option<&str>,
    credential_profile: Option<&str>,
    s3_region: Option<&str>,
    s3_endpoint: Option<&str>,
) -> Result<Value> {
    let settings = settings_for_init(
        remote,
        key_file.map(PathBuf::from),
        credential_profile.map(str::to_string),
        s3_region.map(str::to_string),
        s3_endpoint.map(str::to_string),
    )?;
    let backend = backend_for_settings(&settings)?;
    sivtr_core::cloud::init_with_settings(&settings, backend.as_ref())?;
    Ok(serde_json::to_value(settings)?)
}

pub fn credentials_status(profile: &str) -> Result<Value> {
    Ok(json!({
        "profile": profile,
        "configured": web_credentials_status(profile)?,
    }))
}

pub fn credentials_set(
    profile: &str,
    access_key_id: &str,
    secret_access_key: &str,
    session_token: Option<&str>,
) -> Result<Value> {
    web_credentials_set(profile, access_key_id, secret_access_key, session_token)?;
    Ok(json!({ "profile": profile, "configured": true }))
}

pub fn credentials_delete(profile: &str) -> Result<Value> {
    web_credentials_delete(profile)?;
    Ok(json!({ "profile": profile, "configured": false }))
}

pub fn capabilities() -> Result<Value> {
    let mut values: Vec<Value> = share::list_shares()?.iter().map(share_value).collect();
    for (id, entry) in attached::list()? {
        values.push(json!({
            "id": id,
            "scope": entry.scope,
            "recipient": entry.remote,
            "permission": "read",
            "createdAt": "—",
            "expiresAt": null,
            "status": "active",
            "direction": "incoming",
            "mode": "device",
        }));
    }
    Ok(Value::Array(values))
}

fn share_value(record: &share::ShareRecord) -> Value {
    let recipient = record.recipient.clone().unwrap_or_else(|| {
        if record.kind == share::ShareKind::Hosted {
            "web link".to_string()
        } else {
            "—".to_string()
        }
    });
    json!({
        "id": record.id,
        "scope": record.scope.clone().unwrap_or_else(|| "—".to_string()),
        "recipient": recipient,
        "permission": "read",
        "createdAt": if record.created_at.is_empty() { "—" } else { record.created_at.as_str() },
        "expiresAt": record.expires_at,
        "status": record.status(),
        "direction": "outgoing",
        "mode": record.kind.as_str(),
        "url": record.url,
        "sizeBytes": record.size_bytes,
    })
}

pub fn capability_create(
    scope: &str,
    recipient: &str,
    id: Option<&str>,
    expires_at: Option<&str>,
) -> Result<Value> {
    let settings = sivtr_core::cloud::settings_for_share(None)?;
    let backend = backend_for_settings(&settings)?;
    let parsed_scope = CapabilityScope::parse(scope)?;
    let expires = expires_at.map(share::parse_share_expiry).transpose()?;
    let id = share::create_device_share_with_settings(
        &settings,
        backend.as_ref(),
        recipient,
        parsed_scope,
        id,
        expires,
    )?;
    Ok(json!({ "capability_id": id, "expires_at": expires_at }))
}

/// Create a hosted read-only web link from the web app. `scope` uses the same
/// `all` / `session:<id>` / `provider:<name>` grammar as the CLI.
pub fn hosted_share_create(
    scope: &str,
    id: Option<&str>,
    expires_at: Option<&str>,
) -> Result<Value> {
    let parsed_scope = CapabilityScope::parse(scope)?;
    let expires = expires_at.map(share::parse_share_expiry).transpose()?;
    let conn = sivtr_core::archive::open()?;
    let share = share::create_hosted_share_with_scope(
        &conn,
        &parsed_scope,
        expires,
        id.map(str::to_string),
    )?;
    Ok(json!({
        "capability_id": share.id,
        "url": share.url,
        "mode": "hosted",
        "expires_at": expires_at,
    }))
}

pub fn capability_revoke(id: &str, remote_override: Option<&str>) -> Result<Value> {
    let backend = if id.starts_with("cap-web-") {
        None
    } else {
        let remote = match remote_override {
            Some(remote) => Some(sivtr_cloud::normalize_remote(remote)?),
            None => attached::attached_remote(id).ok().flatten(),
        };
        let settings = sivtr_core::cloud::settings_for_share(remote.as_deref())?;
        Some(backend_for_settings(&settings)?)
    };
    let report = share::revoke_share(id, backend.as_deref())?;
    Ok(json!({
        "revoked": id,
        "mode": report.mode,
        "local_cleanup_error": report.local_cleanup_error,
    }))
}
