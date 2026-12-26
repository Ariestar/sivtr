use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{json, Value};
use sivtr_cloud::{
    credentials_delete as keychain_delete, credentials_set as keychain_set,
    credentials_status as keychain_status, CloudRuntime, CloudSetupInput,
};
use sivtr_core::archive::db_path;
use sivtr_core::storage;
use sivtr_core::workspace::home_dir;

fn archive_stats() -> Value {
    let path = db_path();
    let Ok(connection) = sivtr_core::archive::open_read_only_at(&path) else {
        return json!({"records": 0, "workspaces": 0});
    };
    let records = connection
        .query_row("SELECT COUNT(*) FROM records", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap_or(0);
    let workspaces = connection
        .query_row(
            "SELECT COUNT(DISTINCT cwd) FROM sessions_native WHERE cwd IS NOT NULL AND cwd != ''",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap_or(0);
    json!({"records": records, "workspaces": workspaces})
}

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
        "stats": archive_stats(),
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

pub fn cloud_status(remote_override: Option<&str>, key_file: Option<&str>) -> Result<Value> {
    let Some(runtime) = CloudRuntime::optional(remote_override, key_file)? else {
        return Ok(Value::Null);
    };
    crate::commands::system::cloud::thread_status(&runtime)
}

pub fn cloud_setup_status() -> Result<Value> {
    Ok(serde_json::to_value(sivtr_cloud::setup::status()?)?)
}

pub fn cloud_setup_apply(
    remote: &str,
    credential_profile: Option<&str>,
    s3_region: Option<&str>,
    s3_endpoint: Option<&str>,
    include_attachments: bool,
    generate_key_if_missing: bool,
) -> Result<Value> {
    let input = CloudSetupInput {
        remote: remote.to_string(),
        key_file: None,
        credential_profile: credential_profile.map(str::to_string),
        s3_region: s3_region.map(str::to_string),
        s3_endpoint: s3_endpoint.map(str::to_string),
        include_attachments,
        generate_key_if_missing,
    };
    Ok(serde_json::to_value(sivtr_cloud::setup::apply(&input)?)?)
}

pub fn cloud_test(
    remote: &str,
    credential_profile: Option<&str>,
    s3_region: Option<&str>,
    s3_endpoint: Option<&str>,
) -> Result<Value> {
    let input = CloudSetupInput {
        remote: remote.to_string(),
        key_file: None,
        credential_profile: credential_profile.map(str::to_string),
        s3_region: s3_region.map(str::to_string),
        s3_endpoint: s3_endpoint.map(str::to_string),
        include_attachments: true,
        generate_key_if_missing: false,
    };
    Ok(serde_json::to_value(sivtr_cloud::setup::test_connection(
        &input,
    )?)?)
}

pub fn cloud_key_generate() -> Result<Value> {
    Ok(serde_json::to_value(
        sivtr_cloud::setup::generate_library_key()?,
    )?)
}

pub fn cloud_key_import(path: &str) -> Result<Value> {
    Ok(serde_json::to_value(
        sivtr_cloud::setup::import_library_key(Path::new(path))?,
    )?)
}

pub fn credentials_status(profile: &str) -> Result<Value> {
    Ok(json!({
        "profile": profile,
        "configured": keychain_status(profile)?,
    }))
}

pub fn credentials_set(
    profile: &str,
    access_key_id: &str,
    secret_access_key: &str,
    session_token: Option<&str>,
) -> Result<Value> {
    keychain_set(profile, access_key_id, secret_access_key, session_token)?;
    Ok(json!({ "profile": profile, "configured": true }))
}

pub fn credentials_delete(profile: &str) -> Result<Value> {
    keychain_delete(profile)?;
    Ok(json!({ "profile": profile, "configured": false }))
}
