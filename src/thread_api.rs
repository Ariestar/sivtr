//! Shared Thread request execution for CLI and daemon adapters. Core planning
//! never reads cloud credentials; this adapter supplies the configured cloud
//! backend for sync and device snapshot shares over non-file remotes. Explicit
//! node ACP execution is handled inside the core envelope with node/cwd/consent
//! validation, so CLI, daemon and direct callers share one implementation.

pub(crate) mod agents;
pub(crate) mod attention;
mod changes;
mod references;
mod terminal;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use sivtr_cloud::CloudRuntime;
use sivtr_core::thread::{self, share, sync};

const MAX_STREAM_UPDATES: usize = 4096;
const STREAM_JOB_TTL: Duration = Duration::from_secs(600);

struct StreamJobState {
    thread_id: String,
    participant: String,
    updates: VecDeque<Value>,
    dropped: u64,
    result: Option<Value>,
    error: Option<String>,
    done: bool,
    done_at: Option<Instant>,
    cancel: Arc<AtomicBool>,
}

type StreamJob = Arc<Mutex<StreamJobState>>;
static STREAM_JOBS: LazyLock<Mutex<HashMap<String, StreamJob>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn prune_stream_jobs(jobs: &mut HashMap<String, StreamJob>, now: Instant) {
    jobs.retain(|_, job| {
        let Ok(state) = job.lock() else {
            return false;
        };
        !state.done
            || state
                .done_at
                .is_some_and(|done_at| now.duration_since(done_at) < STREAM_JOB_TTL)
    });
}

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
    let mut fields = map.clone();
    if matches!(
        op.as_str(),
        "thread_continue_plan" | "thread_continue_stream_start"
    ) && (fields.contains_key("references") || fields.contains_key("reference_digest"))
    {
        references::prepare(conn, &mut fields)?;
    }
    match op.as_str() {
        "agent_catalog" => agents::execute(&fields),
        "attention_preview" => references::preview(conn, &fields),
        "attention_changes" => changes::execute(conn, &fields),
        "attention_task_activity" => attention::task_activity(conn, &fields),
        "thread_continue_plan" => thread::execute(conn, Value::Object(fields)),
        "attention_snapshot" | "attention_answer" | "attention_policy" | "attention_task" => {
            attention::execute(conn, &op, &fields)
        }
        "terminal_start" | "terminal_read" | "terminal_input" | "terminal_stop" => {
            terminal::execute(conn, &op, &fields)
        }
        "thread_continue_stream_start" => start_continue_stream(conn, &fields),
        "thread_stream_poll" => poll_stream(&fields),
        "thread_continue_stream_cancel" => cancel_stream(&fields),
        "thread_sync" => {
            let direction = sync::request_direction(&request)?;
            let remote = string_field(&fields, "remote");
            let key_file = string_field(&fields, "key_file");
            let runtime = CloudRuntime::optional(remote.as_deref(), key_file.as_deref())?.context(
                "cloud sync is not initialized; run `sivtr sync init --remote <url>` first",
            )?;
            let (env, _) = cloud_env_from_fields(&fields, &runtime)?;
            sync::execute_with_env(conn, &env, &direction)
        }
        "thread_share"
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
    let worker_conn =
        sivtr_core::archive::open().context("failed to open archive for streaming continuation")?;
    let participant = plan.participant.clone();
    let job_id;
    let cancel = Arc::new(AtomicBool::new(false));
    let state: StreamJob = Arc::new(Mutex::new(StreamJobState {
        thread_id: plan.thread_id.clone(),
        participant: participant.clone(),
        updates: VecDeque::new(),
        dropped: 0,
        result: None,
        error: None,
        done: false,
        done_at: None,
        cancel: Arc::clone(&cancel),
    }));
    {
        let mut jobs = STREAM_JOBS
            .lock()
            .map_err(|_| anyhow::anyhow!("stream job registry lock poisoned"))?;
        prune_stream_jobs(&mut jobs, Instant::now());
        for (existing_id, job) in jobs.iter() {
            let existing = job
                .lock()
                .map_err(|_| anyhow::anyhow!("stream job state lock poisoned"))?;
            if !existing.done
                && existing.thread_id == plan.thread_id
                && existing.participant == participant
            {
                bail!(
                    "a streaming continuation is already running for thread `{}` (job {existing_id})",
                    plan.thread_id
                );
            }
        }
        let title = format!("{} · {}", plan.provider, participant);
        job_id = attention::start_root(conn, &plan.thread_id, "agent", &title, &participant)?;
        jobs.insert(job_id.clone(), Arc::clone(&state));
    }
    let mut job_fields = fields.clone();
    job_fields.insert("version".into(), json!(plan.target_version));
    let root = job_id.clone();
    let thread_id = plan.thread_id.clone();
    let worker_state = Arc::clone(&state);
    let worker = std::thread::Builder::new()
        .name("sivtr-acp".into())
        .spawn(move || {
            let outcome = (|| -> Result<Value> {
                let conn = worker_conn;
                let prompt_root = root.clone();
                let prompt_cancel = cancel.clone();
                let mut observation_error = None;
                let result = sivtr_core::acp::with_interaction(
                    cancel.clone(),
                    move |params| {
                        attention::permission(&prompt_root, &thread_id, &prompt_cancel, params)
                    },
                    || {
                        thread::continue_streaming(&conn, &job_fields, &mut |update| {
                            // A derived activity view must not abort an in-flight prompt.
                            if observation_error.is_none() {
                                observation_error = attention::observe(&conn, &root, update).err();
                            }
                            let mut state = worker_state
                                .lock()
                                .map_err(|_| anyhow::anyhow!("stream job state lock poisoned"))?;
                            if state.cancel.load(Ordering::SeqCst) {
                                bail!("stream continuation cancelled");
                            }
                            if state.updates.len() >= MAX_STREAM_UPDATES {
                                state.updates.pop_front();
                                state.dropped += 1;
                            }
                            state.updates.push_back(update.clone());
                            Ok(())
                        })
                    },
                );
                let finish = match &result {
                    Ok(value) => attention::finish(
                        &conn,
                        &root,
                        "completed",
                        if value["branch"] == true {
                            "Saved to a separate version"
                        } else {
                            ""
                        },
                        value.pointer("/version/id").and_then(Value::as_str),
                    ),
                    Err(error) => attention::finish(
                        &conn,
                        &root,
                        if cancel.load(Ordering::Acquire) {
                            "cancelled"
                        } else {
                            "failed"
                        },
                        &format!("{error:#}"),
                        None,
                    ),
                };
                if let Err(error) = finish {
                    observation_error = Some(error.context("could not finish activity"));
                }
                if let Some(error) = observation_error {
                    crate::output::warning(format!("Activity history incomplete: {error:#}"));
                    return result.map(|mut value| {
                        value["activity_warning"] =
                            json!("Activity history incomplete; check daemon diagnostics");
                        value
                    });
                }
                result
            })();
            if let Ok(mut state) = worker_state.lock() {
                match outcome {
                    Ok(value) => state.result = Some(value),
                    Err(error) => state.error = Some(format!("{error:#}")),
                }
                state.done = true;
                state.done_at = Some(Instant::now());
            }
        });
    if let Err(error) = worker {
        STREAM_JOBS
            .lock()
            .map_err(|_| anyhow::anyhow!("stream job registry lock poisoned"))?
            .remove(&job_id);
        attention::finish(conn, &job_id, "failed", "Failed to start ACP worker", None)?;
        return Err(error).context("start ACP worker");
    }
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

fn cancel_stream(fields: &Map<String, Value>) -> Result<Value> {
    let job_id = string_field(fields, "job_id")
        .context("thread_continue_stream_cancel requires `job_id`")?;
    let job = {
        let mut jobs = STREAM_JOBS
            .lock()
            .map_err(|_| anyhow::anyhow!("stream job registry lock poisoned"))?;
        prune_stream_jobs(&mut jobs, Instant::now());
        jobs.get(&job_id).cloned()
    }
    .ok_or_else(|| anyhow::anyhow!("not_found: unknown stream job `{job_id}`"))?;
    let state = job
        .lock()
        .map_err(|_| anyhow::anyhow!("stream job state lock poisoned"))?;
    let requested = !state.done;
    if requested {
        state.cancel.store(true, Ordering::SeqCst);
    }
    Ok(json!({
        "op": "thread_continue_stream_cancel",
        "job_id": job_id,
        "cancel_requested": requested,
    }))
}

fn poll_stream(fields: &Map<String, Value>) -> Result<Value> {
    let job_id = string_field(fields, "job_id").context("thread_stream_poll requires `job_id`")?;
    let cursor = fields.get("cursor").and_then(Value::as_u64).unwrap_or(0);
    let job = {
        let mut jobs = STREAM_JOBS
            .lock()
            .map_err(|_| anyhow::anyhow!("stream job registry lock poisoned"))?;
        prune_stream_jobs(&mut jobs, Instant::now());
        jobs.get(&job_id).cloned()
    }
    .ok_or_else(|| anyhow::anyhow!("not_found: unknown stream job `{job_id}`"))?;
    let state = job
        .lock()
        .map_err(|_| anyhow::anyhow!("stream job state lock poisoned"))?;
    let total = state.dropped + state.updates.len() as u64;
    let start_total = cursor.min(total);
    let start = start_total.saturating_sub(state.dropped) as usize;
    let updates: Vec<Value> = state.updates.iter().skip(start).cloned().collect();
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
        "next_cursor": total,
        "cancelled": state.done && state.error.is_some() && state.cancel.load(Ordering::Acquire),
        "dropped": state.dropped,
    });
    if let Some(error) = &state.error {
        out["error"] = json!(error);
    }
    if let Some(result) = &state.result {
        out["result"] = result.clone();
    }
    Ok(out)
}
