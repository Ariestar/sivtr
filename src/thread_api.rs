//! Shared Thread request execution for CLI and daemon adapters. Core planning
//! never reads cloud credentials; this adapter supplies the configured cloud
//! backend for sync and device snapshot shares over non-file remotes. Explicit
//! node ACP execution is handled inside the core envelope with node/cwd/consent
//! validation, so CLI, daemon and direct callers share one implementation.

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::{Map, Value};
use sivtr_cloud::CloudRuntime;
use sivtr_core::thread::{self, share, sync};

fn string_field(fields: &Map<String, Value>, key: &str) -> Option<String> {
    fields.get(key).and_then(Value::as_str).map(str::to_string)
}

fn bool_field(fields: &Map<String, Value>, key: &str) -> bool {
    fields.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn cloud_env_from_fields<'a>(
    fields: &Map<String, Value>,
    runtime: &'a CloudRuntime,
) -> Result<(sync::ThreadSyncEnv<'a>, [u8; 32])> {
    let key = runtime
        .library_key()
        .context("failed to load the cloud library key")?;
    let env = sync::ThreadSyncEnv {
        backend: runtime.backend(),
        key,
        device_id: sivtr_core::cloud::device_id()?,
        remote: runtime.settings.remote.clone(),
    };
    let _ = fields;
    Ok((env, key))
}

/// Execute one local Thread request with the adapter capabilities available to
/// trusted CLI/daemon callers (configured cloud backend and explicit-node ACP).
pub fn execute_request(conn: &Connection, request: Value) -> Result<Value> {
    let map = request
        .as_object()
        .context("thread request must be a JSON object")?;
    let op = string_field(map, "op").context("thread request is missing `op`")?;
    let fields = map.clone();
    match op.as_str() {
        "thread_sync" | "sync" => {
            let direction = sync::request_direction(&request)?;
            let remote = string_field(&fields, "remote");
            let key_file = string_field(&fields, "key_file");
            let runtime = CloudRuntime::optional(remote.as_deref(), key_file.as_deref())?.context(
                "cloud sync is not initialized; run `sivtr sync init --remote <url>` first",
            )?;
            let (env, _) = cloud_env_from_fields(&fields, &runtime)?;
            sync::execute_with_env(conn, &env, &direction)
        }
        "thread_share" | "share"
            if bool_field(&fields, "confirm")
                && (string_field(&fields, "mode").as_deref() == Some("device")
                    || string_field(&fields, "recipient").is_some()) =>
        {
            let remote = string_field(&fields, "remote");
            let key_file = string_field(&fields, "key_file");
            let runtime = CloudRuntime::optional(remote.as_deref(), key_file.as_deref())?.context(
                "cloud sync is not initialized; configure a remote before device sharing",
            )?;
            let (env, _) = cloud_env_from_fields(&fields, &runtime)?;
            share::publish_with_env(conn, &fields, &env)
        }
        _ => thread::execute(conn, request),
    }
}
