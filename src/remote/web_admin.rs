use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sivtr_cloud::{
    backend_for_settings, web_credentials_delete, web_credentials_set, web_credentials_status,
};
use sivtr_core::archive::{db_path, store};
use sivtr_core::storage;
use sivtr_core::workspace::home_dir;

use crate::commands::system::cloud;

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

fn caps_dir() -> PathBuf {
    home_dir().join("caps")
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
    let Some(mut settings) = sivtr_core::cloud::load_settings()? else {
        return Ok(Value::Null);
    };
    if let Some(remote) = remote_override {
        settings.remote = remote.to_string();
    }
    if let Some(key_file) = key_file {
        settings.key_file = PathBuf::from(key_file);
    }
    let backend = backend_for_settings(&settings)?;
    let key = sivtr_core::cloud::load_library_key(&settings.key_file)?;
    let connection = sivtr_core::archive::open()?;
    let report = sivtr_core::cloud::sync_status(&connection, backend.as_ref(), &key)?;
    Ok(json!({
        "generation": report.generation,
        "local_sessions": report.local_sessions,
        "remote_sessions": report.remote_sessions,
        "missing": report.missing,
        "changed": report.changed,
        "device_id": report.device_id,
        "created_at": report.created_at,
        "remote": settings.remote,
        "logical_bytes": report.logical_bytes,
        "stored_bytes": report.stored_bytes,
        "unique_chunks": report.unique_chunks,
    }))
}

pub fn cloud_sync(
    remote_override: Option<&str>,
    key_file: Option<&str>,
    prune: bool,
) -> Result<Value> {
    cloud::web_sync_now(remote_override, key_file, prune)
}

pub fn cloud_gc(
    remote_override: Option<&str>,
    key_file: Option<&str>,
    grace_hours: u64,
    dry_run: bool,
) -> Result<Value> {
    let mut settings = cloud::load_settings(remote_override)?;
    if let Some(key_file) = key_file {
        settings.key_file = PathBuf::from(key_file);
    }
    let backend = backend_for_settings(&settings)?;
    let key = sivtr_core::cloud::load_library_key(&settings.key_file)?;
    let report = sivtr_core::cloud::garbage_collect(
        backend.as_ref(),
        &key,
        std::time::Duration::from_secs(grace_hours.saturating_mul(3600)),
        dry_run,
    )?;
    Ok(serde_json::to_value(report)?)
}

pub fn share_register(remote: Option<&str>, device: &str, key_file: Option<&str>) -> Result<Value> {
    cloud::web_share_register(remote, device, key_file)
}

pub fn share_attach(
    remote: Option<&str>,
    capability_id: &str,
    key_file: Option<&str>,
) -> Result<Value> {
    cloud::web_share_attach(remote, capability_id, key_file)
}

pub fn sync_init(
    remote: &str,
    key_file: Option<&str>,
    credential_profile: Option<&str>,
    s3_region: Option<&str>,
    s3_endpoint: Option<&str>,
) -> Result<Value> {
    cloud::web_sync_init(remote, key_file, credential_profile, s3_region, s3_endpoint)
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
    let mut values: Vec<Value> = sivtr_core::share_registry::ShareStore::open()
        .list()?
        .iter()
        .map(share_value)
        .collect();
    if let Ok(entries) = std::fs::read_dir(caps_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("toml") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|value| value.to_str()) else {
                continue;
            };
            let text = std::fs::read_to_string(&path)?;
            let table = toml::from_str::<toml::Table>(&text).unwrap_or_default();
            let field = |key: &str| table.get(key).and_then(toml::Value::as_str);
            values.push(json!({
                "id": id,
                "scope": field("scope").unwrap_or("—"),
                "recipient": field("recipient").unwrap_or("—"),
                "permission": if field("permission") == Some("copy") { "copy" } else { "read" },
                "createdAt": field("created_at").unwrap_or("—"),
                "expiresAt": field("expires_at"),
                "status": "active",
                "direction": "incoming",
                "mode": "device",
            }));
        }
    }
    Ok(Value::Array(values))
}

fn share_value(record: &sivtr_core::share_registry::ShareRecord) -> Value {
    let recipient = record.recipient.clone().unwrap_or_else(|| {
        if record.kind == sivtr_core::share_registry::ShareKind::Hosted {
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
    let settings = cloud::load_settings(None)?;
    let backend = backend_for_settings(&settings)?;
    let library_key = sivtr_core::cloud::load_library_key(&settings.key_file)?;
    let parsed_scope = cloud::parse_scope(scope)?;
    let recipient_key = sivtr_core::cloud::load_public_key(backend.as_ref(), recipient)?;
    let expires = expires_at
        .map(|value| {
            DateTime::parse_from_rfc3339(value)
                .map(|value| value.with_timezone(&Utc))
                .with_context(|| format!("invalid capability expiry `{value}`"))
        })
        .transpose()?;
    let id = id
        .map(str::to_string)
        .unwrap_or_else(|| format!("cap-{}", cloud::random_token(12)));
    sivtr_core::cloud::create_capability(
        backend.as_ref(),
        &library_key,
        &recipient_key,
        parsed_scope,
        &id,
        expires,
    )?;
    let record = sivtr_core::share_registry::ShareRecord {
        id: id.clone(),
        kind: sivtr_core::share_registry::ShareKind::Device,
        scope: Some(scope.to_string()),
        recipient: Some(recipient.to_string()),
        url: None,
        service: None,
        revoke_token: None,
        size_bytes: None,
        created_at: Utc::now().to_rfc3339(),
        expires_at: expires_at.map(str::to_string),
    };
    if let Err(error) = sivtr_core::share_registry::ShareStore::open().upsert(record) {
        return match sivtr_core::cloud::revoke_capability(backend.as_ref(), &id) {
            Ok(()) => Err(error.context(
                "capability was revoked because the local share registry could not record it",
            )),
            Err(cleanup_error) => Err(error.context(format!(
                "capability is live; the local registry write failed and the remote revoke also failed: {cleanup_error:#}"
            ))),
        };
    }
    Ok(json!({ "capability_id": id, "expires_at": expires_at }))
}

/// Create a hosted read-only web link from the web app. `scope` uses the same
/// `all` / `session:<id>` / `provider:<name>` grammar as the CLI.
pub fn hosted_share_create(
    scope: &str,
    id: Option<&str>,
    expires_at: Option<&str>,
) -> Result<Value> {
    let parsed_scope = cloud::parse_scope(scope)?;
    let expires = expires_at
        .map(|value| {
            DateTime::parse_from_rfc3339(value)
                .map(|value| value.with_timezone(&Utc))
                .with_context(|| format!("invalid share expiry `{value}`"))
        })
        .transpose()?;
    let conn = sivtr_core::archive::open()?;
    let selection = sivtr_core::cloud::ShareSelection::from_scope(&conn, &parsed_scope)?;
    let share =
        sivtr_core::share_service::create_hosted(&selection, expires, id.map(str::to_string))?;
    let record = sivtr_core::share_registry::ShareRecord {
        id: share.id.clone(),
        kind: sivtr_core::share_registry::ShareKind::Hosted,
        scope: Some(selection.scope.label()),
        recipient: None,
        url: Some(share.url.clone()),
        service: Some(share.service.clone()),
        revoke_token: Some(share.revoke_token.clone()),
        size_bytes: Some(share.bytes),
        created_at: Utc::now().to_rfc3339(),
        expires_at: expires.map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    };
    sivtr_core::share_registry::ShareStore::open().persist_hosted(&record)?;
    Ok(json!({
        "capability_id": share.id,
        "url": share.url,
        "mode": "hosted",
        "expires_at": expires_at,
    }))
}

pub fn capability_revoke(id: &str, remote_override: Option<&str>) -> Result<Value> {
    let store = sivtr_core::share_registry::ShareStore::open();
    if id.starts_with("cap-web-") {
        let mut revoked = false;
        // Recovery files are readable even when the registry itself is broken.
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
                if let Err(error) = store.remove_if_token(id, token) {
                    return Ok(json!({
                        "revoked": id,
                        "mode": "hosted",
                        "local_cleanup_error": error.to_string(),
                    }));
                }
                revoked = true;
            }
            Ok(None) => {}
            Err(_) if revoked => {}
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("hosted share {id} is not in the registry and no recovery file matched")
                });
            }
        }
        anyhow::ensure!(revoked, "hosted share {id} is not recorded");
        return Ok(json!({ "revoked": id, "mode": "hosted" }));
    }

    let remote = match remote_override {
        Some(remote) => remote.to_string(),
        None => cloud::web_attached_remote(id)?.unwrap_or_else(|| {
            sivtr_core::cloud::load_settings()
                .ok()
                .flatten()
                .map(|settings| settings.remote)
                .unwrap_or_default()
        }),
    };
    anyhow::ensure!(!remote.is_empty(), "cloud sync is not initialized");
    let mut settings =
        sivtr_core::cloud::load_settings()?.unwrap_or_else(|| sivtr_core::cloud::CloudSettings {
            remote: String::new(),
            key_file: PathBuf::new(),
            credential_profile: None,
            s3_region: None,
            s3_endpoint: None,
        });
    settings.remote = remote;
    let backend = backend_for_settings(&settings)?;
    sivtr_core::cloud::revoke_capability(backend.as_ref(), id)?;
    cloud::web_forget_attached(id);
    // Remote revocation already succeeded; report local cleanup separately.
    let cleanup_error = store.remove(id).err().map(|error| error.to_string());
    Ok(json!({ "revoked": id, "local_cleanup_error": cleanup_error }))
}
