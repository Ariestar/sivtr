//! Shared Thread request execution for CLI and daemon adapters. Core planning
//! never reads cloud credentials; this adapter supplies the configured cloud
//! backend for sync and device snapshot shares over non-file remotes. Explicit
//! node ACP execution is handled inside the core envelope with node/cwd/consent
//! validation, so CLI, daemon and direct callers share one implementation.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use sivtr_cloud::CloudRuntime;
use sivtr_core::thread::{self, share, sync};

#[derive(Default)]
struct StreamJobState {
    updates: Vec<Value>,
    result: Option<Value>,
    error: Option<String>,
    done: bool,
}

type StreamJob = Arc<Mutex<StreamJobState>>;
static STREAM_JOBS: LazyLock<Mutex<HashMap<String, StreamJob>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static STREAM_SEQ: AtomicU64 = AtomicU64::new(1);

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
        "thread_continue_stream_start" => start_continue_stream(conn, &fields),
        "thread_stream_poll" => poll_stream(&fields),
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

/// Execute a streaming continuation synchronously, forwarding each ACP
/// notification to `on_update` (used by CLI `--stream`).
pub fn execute_request_streaming(
    conn: &Connection,
    request: Value,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    let map = request
        .as_object()
        .context("thread request must be a JSON object")?;
    let op = string_field(map, "op").context("thread request is missing `op`")?;
    if matches!(op.as_str(), "thread_continue" | "thread_continue_stream") {
        return thread::continue_streaming(conn, map, on_update);
    }
    execute_request(conn, request)
}

fn start_continue_stream(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    if fields.get("command").is_none() {
        bail!("`command` is required to start a streaming ACP continuation");
    }
    let plan = thread::plan_continue(conn, fields)?;
    let job_id = format!("stream-{}", STREAM_SEQ.fetch_add(1, Ordering::Relaxed));
    let state: StreamJob = Arc::new(Mutex::new(StreamJobState::default()));
    {
        let mut jobs = STREAM_JOBS
            .lock()
            .map_err(|_| anyhow::anyhow!("stream job registry lock poisoned"))?;
        jobs.insert(job_id.clone(), Arc::clone(&state));
    }
    let job_fields = fields.clone();
    let worker_state = Arc::clone(&state);
    std::thread::spawn(move || {
        let outcome = (|| -> Result<Value> {
            let conn = sivtr_core::archive::open()
                .context("failed to open archive for streaming continuation")?;
            thread::continue_streaming(&conn, &job_fields, &mut |update| {
                let mut state = worker_state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("stream job state lock poisoned"))?;
                state.updates.push(update.clone());
                Ok(())
            })
        })();
        if let Ok(mut state) = worker_state.lock() {
            match outcome {
                Ok(value) => state.result = Some(value),
                Err(error) => state.error = Some(format!("{error:#}")),
            }
            state.done = true;
        }
    });
    let mode = plan.mode;
    let reason = plan.reason.clone();
    Ok(json!({
        "op": "thread_continue_stream_start",
        "job_id": job_id,
        "plan": plan,
        "mode": mode,
        "reason": reason,
    }))
}

fn poll_stream(fields: &Map<String, Value>) -> Result<Value> {
    let job_id = string_field(fields, "job_id").context("thread_stream_poll requires `job_id`")?;
    let cursor = fields.get("cursor").and_then(Value::as_u64).unwrap_or(0) as usize;
    let job = {
        let jobs = STREAM_JOBS
            .lock()
            .map_err(|_| anyhow::anyhow!("stream job registry lock poisoned"))?;
        jobs.get(&job_id).cloned()
    }
    .ok_or_else(|| anyhow::anyhow!("not_found: unknown stream job `{job_id}`"))?;
    let state = job
        .lock()
        .map_err(|_| anyhow::anyhow!("stream job state lock poisoned"))?;
    let start = cursor.min(state.updates.len());
    let updates = state.updates[start..].to_vec();
    let status = if state.done {
        if state.error.is_some() {
            "error"
        } else {
            "done"
        }
    } else {
        "running"
    };
    let mut out = json!({
        "op": "thread_stream_poll",
        "job_id": job_id,
        "status": status,
        "updates": updates,
        "next_cursor": state.updates.len(),
    });
    if let Some(error) = &state.error {
        out["error"] = json!(error);
    }
    if let Some(result) = &state.result {
        out["result"] = result.clone();
    }
    Ok(out)
}
