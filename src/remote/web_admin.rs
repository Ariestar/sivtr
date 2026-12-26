use std::path::PathBuf;

use anyhow::Result;
use serde_json::{json, Value};
use sivtr_cloud::{
    web_credentials_delete, web_credentials_set, web_credentials_status, CloudRuntime,
};
use sivtr_core::archive::db_path;
use sivtr_core::cloud::CapabilityScope;
use sivtr_core::share::{self, attached};
use sivtr_core::storage;
use sivtr_core::workspace::home_dir;

pub fn system_info() -> Result<Value> {
    let home = home_dir();
    let archive = sivtr_core::archive::db_path();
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

pub fn config_read() -> Result<Value> {
    Ok(serde_json::to_value(sivtr_core::config::read_text()?)?)
}

pub fn config_write(text: &str) -> Result<Value> {
    sivtr_core::config::write_text(text)?;
    Ok(json!({ "saved": true }))
}

pub fn storage_report() -> Result<Value> {
    Ok(serde_json::to_value(storage::report_with_offloaded(
        &home_dir(),
    )?)?)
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
            let prune = storage::prune_cache(&home_dir(), include_bm25, apply)?;
            Ok(serde_json::to_value(prune)?)
        }
        other => anyhow::bail!("Unsupported storage action `{other}`"),
    }
}

pub fn session_offload(provider: &str, session_id: &str) -> Result<Value> {
    let runtime = CloudRuntime::with_overrides(None, None)?;
    let report = sivtr_core::archive::ops::session_offload(
        &runtime.settings,
        runtime.backend(),
        provider,
        session_id,
    )?;
    Ok(serde_json::to_value(report)?)
}

pub fn session_restore(provider: &str, session_id: &str) -> Result<Value> {
    let runtime = CloudRuntime::with_overrides(None, None)?;
    let report = sivtr_core::archive::ops::session_restore(
        &runtime.settings,
        runtime.backend(),
        provider,
        session_id,
    )?;
    Ok(serde_json::to_value(report)?)
}

pub fn cloud_catalog(query: Option<&str>, limit: usize) -> Result<Value> {
    let runtime = CloudRuntime::with_overrides(None, None)?;
    let sessions =
        sivtr_core::cloud::catalog_sessions(&runtime.settings, runtime.backend(), query, limit)?;
    Ok(serde_json::to_value(sessions)?)
}

pub fn cloud_status(remote_override: Option<&str>, key_file: Option<&str>) -> Result<Value> {
    let Some(runtime) = CloudRuntime::optional(remote_override, key_file)? else {
        return Ok(Value::Null);
    };
    Ok(serde_json::to_value(runtime.sync_status()?)?)
}

pub fn cloud_sync(
    remote_override: Option<&str>,
    key_file: Option<&str>,
    prune: bool,
) -> Result<Value> {
    let runtime = CloudRuntime::with_overrides(remote_override, key_file)?;
    Ok(serde_json::to_value(runtime.sync_now(prune)?)?)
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
    let mut shares: Vec<share::ShareSummary> = share::list_shares()?
        .iter()
        .map(share::ShareRecord::summary)
        .collect();
    shares.extend(share::attached::summaries()?);
    shares.extend(
        crate::remote::state::StateStore::open_default()?
            .shares()?
            .iter()
            .map(crate::remote::state::ShareInfo::summary),
    );
    shares.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    Ok(serde_json::to_value(shares)?)
}

pub fn capability_create(
    scope: &str,
    recipient: &str,
    id: Option<&str>,
    expires_at: Option<&str>,
    include_attachments: bool,
) -> Result<Value> {
    let parsed_scope = CapabilityScope::parse(scope)?;
    let expires = expires_at.map(share::parse_share_expiry).transpose()?;
    let created = crate::app::share::create(
        crate::app::share::SelectionInput::Scope(parsed_scope),
        crate::app::share::Delivery::Device(recipient.to_string()),
        include_attachments,
        expires,
        id.map(str::to_string),
    )?;
    let crate::app::share::Created::Device(id) = created else {
        anyhow::bail!("device share returned a hosted link");
    };
    Ok(json!({ "capability_id": id, "expires_at": expires_at }))
}

/// Create a hosted read-only web link from the desktop console. `scope` uses the same
/// `all` / `session:<id>` / `provider:<name>` grammar as the CLI.
pub fn hosted_share_create(
    scope: &str,
    id: Option<&str>,
    expires_at: Option<&str>,
    include_attachments: bool,
) -> Result<Value> {
    let parsed_scope = CapabilityScope::parse(scope)?;
    let expires = expires_at.map(share::parse_share_expiry).transpose()?;
    let created = crate::app::share::create(
        crate::app::share::SelectionInput::Scope(parsed_scope),
        crate::app::share::Delivery::Hosted,
        include_attachments,
        expires,
        id.map(str::to_string),
    )?;
    let crate::app::share::Created::Hosted(share) = created else {
        anyhow::bail!("hosted share returned a device capability");
    };
    Ok(json!({
        "capability_id": share.id,
        "url": share.url,
        "mode": "hosted",
        "expires_at": expires_at,
    }))
}

pub fn capability_revoke(id: &str, remote_override: Option<&str>) -> Result<Value> {
    if crate::remote::state::StateStore::open_default().is_ok_and(|store| store.share(id).is_ok()) {
        anyhow::bail!(
            "`{id}` is a peer workspace share; revoke its grant with `sivtr share grants` / `sivtr share revoke --peer`"
        );
    }
    let report = if attached::is_attached(id) {
        share::revoke_share(id, None)?
    } else {
        let runtime = if id.starts_with("cap-web-") {
            None
        } else {
            let remote = match remote_override {
                Some(remote) => Some(sivtr_cloud::normalize_remote(remote)?),
                None => attached::attached_remote(id).ok().flatten(),
            };
            Some(CloudRuntime::for_share(remote.as_deref())?)
        };
        share::revoke_share(id, runtime.as_ref().map(CloudRuntime::backend))?
    };
    Ok(json!({
        "revoked": id,
        "mode": report.mode,
        "local_cleanup_error": report.local_cleanup_error,
    }))
}
