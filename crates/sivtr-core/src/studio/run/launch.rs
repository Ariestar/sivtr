//! Continuation and retry attempts.
//!
//! A launch is gated by `consent: true`, validates every precondition before
//! recording intent, writes the attempt row, then starts the agent. Returned
//! ACP updates are archived as a new `acp` child session with a `resume`
//! lineage edge so they are searchable; the provider-native identity stays on
//! the source session. Failures are recorded on the attempt row and returned
//! as errors.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::record::MessageRole;
use crate::session::{Session, SessionEvent, SessionId};

use super::super::store;
use super::context::{build_preview, PreviewInput};
use super::records::{self, NewRun, RunStatus};
use super::{
    lease_until, load_revision, native_session_id, now_iso, resolve_runtime, AttachmentPolicy,
    Concurrency, RuntimeChoice, RuntimeMode, RuntimeResolution, SelectionItem,
};
use crate::studio::parse_request;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContinueRequest {
    #[serde(rename = "op")]
    _op: String,
    source: Option<String>,
    revision: Option<String>,
    runtime: Option<RuntimeChoice>,
    provider: Option<String>,
    model: Option<String>,
    cwd: Option<String>,
    command: Option<Vec<String>>,
    prompt: Option<String>,
    selection: Option<Vec<SelectionItem>>,
    budget_tokens: Option<u64>,
    attachments: Option<AttachmentPolicy>,
    apply: Option<bool>,
    consent: Option<bool>,
    concurrency: Option<Concurrency>,
    lease_seconds: Option<u64>,
    holder: Option<String>,
    allow_truncation: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetryRequest {
    #[serde(rename = "op")]
    _op: String,
    run: String,
    runtime: Option<RuntimeChoice>,
    provider: Option<String>,
    model: Option<String>,
    cwd: Option<String>,
    command: Option<Vec<String>>,
    prompt: Option<String>,
    selection: Option<Vec<SelectionItem>>,
    budget_tokens: Option<u64>,
    attachments: Option<AttachmentPolicy>,
    apply: Option<bool>,
    consent: Option<bool>,
    concurrency: Option<Concurrency>,
    lease_seconds: Option<u64>,
    holder: Option<String>,
    allow_truncation: Option<bool>,
}

struct AttemptInput {
    op: &'static str,
    loaded: super::LoadedRevision,
    resolution: RuntimeResolution,
    selection: Option<Vec<SelectionItem>>,
    budget_tokens: Option<u64>,
    attachments: AttachmentPolicy,
    model: Option<String>,
    cwd: Option<String>,
    command: Vec<String>,
    prompt: Option<String>,
    apply: bool,
    consent: bool,
    concurrency: Concurrency,
    lease_seconds: Option<u64>,
    holder: Option<String>,
    allow_truncation: bool,
    plan_row: bool,
    retry_of: Option<String>,
}

pub(crate) fn continue_session(conn: &Connection, request: Value) -> Result<Value> {
    let request: ContinueRequest = parse_request(request, "continue")?;
    let loaded = load_revision(conn, request.source.as_deref(), request.revision.as_deref())?;
    let apply = request.apply.unwrap_or(false);
    let resolution = resolve_runtime(
        conn,
        &loaded,
        request.runtime.unwrap_or(RuntimeChoice::Auto),
        request.provider.as_deref(),
        request.selection.as_deref(),
    )?;
    run_attempt(
        conn,
        AttemptInput {
            op: "continue",
            loaded,
            resolution,
            selection: request.selection,
            budget_tokens: request.budget_tokens,
            attachments: request.attachments.unwrap_or(AttachmentPolicy::Manifest),
            model: request.model,
            cwd: request.cwd,
            command: request.command.unwrap_or_default(),
            prompt: request.prompt,
            apply,
            consent: request.consent.unwrap_or(false),
            concurrency: request.concurrency.unwrap_or_default(),
            lease_seconds: request.lease_seconds,
            holder: request.holder,
            allow_truncation: request.allow_truncation.unwrap_or(false),
            plan_row: false,
            retry_of: None,
        },
    )
}

pub(crate) fn retry(conn: &Connection, request: Value) -> Result<Value> {
    let request: RetryRequest = parse_request(request, "retry")?;
    let now = now_iso();
    records::recover_expired(conn, &now, None)?;
    let prior = records::load_run(conn, &request.run)?
        .with_context(|| format!("attempt `{}` is not recorded", request.run))?;
    if prior.status == RunStatus::Running.as_str() {
        bail!(
            "attempt `{}` is still running; wait for it to finish or for its lease to expire",
            prior.run_id
        );
    }

    let loaded = load_revision(
        conn,
        Some(prior.session_id.as_str()),
        Some(prior.source_revision.as_str()),
    )?;
    let apply = request.apply.unwrap_or(false);
    let selection = request.selection.or_else(|| prior.selection.clone());
    let runtime = match request.runtime {
        Some(choice) => choice,
        None => RuntimeMode::parse(&prior.runtime)
            .map(RuntimeMode::as_choice)
            .unwrap_or(RuntimeChoice::Auto),
    };
    let provider = request
        .provider
        .or_else(|| Some(prior.provider.clone()).filter(|value| !value.is_empty()));
    let model = request.model.or_else(|| prior.model.clone());
    let cwd = request
        .cwd
        .or_else(|| Some(prior.cwd.clone()).filter(|value| !value.is_empty()));
    let command = request.command.unwrap_or_else(|| prior.command.clone());
    let prompt = request
        .prompt
        .or_else(|| Some(prior.prompt.clone()).filter(|value| !value.is_empty()));
    let budget_tokens = request.budget_tokens.or(prior.budget_tokens);
    let attachments = request.attachments.unwrap_or(prior.attachments);
    let allow_truncation = request.allow_truncation.unwrap_or(prior.allow_truncation);
    let resolution = resolve_runtime(
        conn,
        &loaded,
        runtime,
        provider.as_deref(),
        selection.as_deref(),
    )?;

    run_attempt(
        conn,
        AttemptInput {
            op: "retry",
            loaded,
            resolution,
            selection,
            budget_tokens,
            attachments,
            model,
            cwd,
            command,
            prompt,
            apply,
            consent: request.consent.unwrap_or(false),
            concurrency: request.concurrency.unwrap_or_default(),
            lease_seconds: request.lease_seconds,
            holder: request.holder,
            allow_truncation,
            plan_row: true,
            retry_of: Some(prior.run_id),
        },
    )
}

fn run_attempt(conn: &Connection, input: AttemptInput) -> Result<Value> {
    let mut cwd_path: Option<PathBuf> = None;
    if input.apply {
        if !input.consent {
            bail!("launching an agent requires `consent: true`; only the local CLI should send it");
        }
        validate_command(&input.command)?;
        let cwd = input
            .cwd
            .as_deref()
            .context("launching an agent requires an explicit `cwd`")?;
        cwd_path = Some(validate_cwd(cwd, true)?);
        if input
            .prompt
            .as_deref()
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty())
            .is_none()
        {
            bail!("launching an agent requires a non-empty `prompt` (the instruction to send)");
        }
    }
    if input.resolution.mode == RuntimeMode::Replay {
        bail!("replay attempts never launch an agent; use op `replay`");
    }

    let instruction = input
        .prompt
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let preview = build_preview(
        conn,
        &PreviewInput {
            loaded: &input.loaded,
            resolution: &input.resolution,
            selection: input.selection.as_deref(),
            budget_tokens: input.budget_tokens,
            attachments: input.attachments,
            model: input.model.as_deref(),
            instruction,
        },
    )?;
    let truncated = preview
        .get("budget")
        .and_then(|budget| budget.get("truncated"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if input.apply && truncated && !input.allow_truncation {
        let dropped = preview
            .get("budget")
            .and_then(|budget| budget.get("dropped"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        bail!(
            "the rebuilt context would be truncated ({dropped} item(s) dropped); raise `budget_tokens`, select fewer items, or pass `allow_truncation: true`"
        );
    }
    let provider = input.resolution.provider.clone();
    if input.apply && provider.is_none() {
        bail!("launching requires a target `provider` because the source session has no agent provider");
    }
    if !input.apply && !input.plan_row {
        let mut preview = attach_operation(preview, input.op, false, Value::Null)?;
        if let Value::Object(map) = &mut preview {
            map.insert(
                "launch".to_string(),
                json!({
                    "requires": ["consent", "cwd", "command", "prompt"],
                    "note": "apply=false is a plan; no agent was launched and no attempt was recorded",
                }),
            );
        }
        return Ok(preview);
    }

    let native_id = match input.resolution.mode {
        RuntimeMode::Native => Some(native_session_id(
            conn,
            &input.loaded.source,
            provider
                .as_deref()
                .context("native attempt has no provider")?,
        )?),
        _ => None,
    };
    let context_text = match input.resolution.mode {
        RuntimeMode::Native => None,
        _ => Some(
            preview
                .get("context_text")
                .and_then(Value::as_str)
                .context("the rebuilt context has no text")?
                .to_string(),
        ),
    };
    let loss: Vec<String> = preview
        .get("loss")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let prompt = input.prompt.clone().unwrap_or_default();
    let prompt = prompt.trim().to_string();
    let run_id = uuid::Uuid::now_v7().to_string();
    let status = if input.apply {
        RunStatus::Running
    } else {
        RunStatus::Planned
    };
    let lease = if input.apply {
        Some(lease_until(input.lease_seconds)?)
    } else {
        None
    };
    let new = NewRun {
        run_id: run_id.clone(),
        session_id: input.loaded.source.clone(),
        retry_of: input.retry_of,
        runtime: input.resolution.mode,
        provider: provider.clone().unwrap_or_default(),
        model: input.model.clone(),
        status,
        cwd: input.cwd.clone().unwrap_or_default(),
        command: input.command.clone(),
        prompt,
        selection: input.selection.clone(),
        budget_tokens: input.budget_tokens,
        attachments: input.attachments,
        allow_truncation: input.allow_truncation,
        source_revision: input.loaded.revision.clone(),
        started_at: now_iso(),
        lease_until: lease,
        holder: input.holder,
        loss,
    };
    records::recover_expired(conn, &new.started_at, Some(new.session_id.as_str()))?;
    records::insert_run(conn, &new, input.concurrency == Concurrency::MultiRun)?;

    if !input.apply {
        let run =
            records::load_run(conn, &run_id)?.context("the planned attempt was not stored")?;
        let run = serde_json::to_value(run).context("failed to encode the planned attempt")?;
        let mut preview = attach_operation(preview, input.op, false, run)?;
        if let Value::Object(map) = &mut preview {
            map.insert(
                "launch".to_string(),
                json!({
                    "requires": ["consent", "cwd", "command", "prompt"],
                    "note": "apply=false is a plan; no agent was launched",
                }),
            );
        }
        return Ok(preview);
    }

    let cwd = cwd_path
        .as_deref()
        .context("launching an agent requires an explicit `cwd`")?;
    let mut output = execute_launch(
        conn,
        &new,
        cwd,
        native_id.as_deref(),
        context_text.as_deref(),
    )?;
    if let Value::Object(map) = &mut output {
        map.insert("op".to_string(), json!(input.op));
        map.insert("apply".to_string(), json!(true));
    }
    Ok(output)
}

fn attach_operation(preview: Value, op: &str, apply: bool, run: Value) -> Result<Value> {
    let Value::Object(mut map) = preview else {
        bail!("internal: the context preview is not an object");
    };
    map.insert("op".to_string(), json!(op));
    map.insert("apply".to_string(), json!(apply));
    map.insert("run".to_string(), run);
    Ok(Value::Object(map))
}

fn validate_command(command: &[String]) -> Result<()> {
    if command.is_empty() {
        bail!("`command` must contain the agent executable and its ACP arguments");
    }
    for argument in command {
        if argument.is_empty() {
            bail!("command arguments must not be empty");
        }
        if argument.contains('\0') {
            bail!("command arguments must not contain NUL characters");
        }
    }
    Ok(())
}

fn validate_cwd(raw: &str, require_directory: bool) -> Result<PathBuf> {
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        bail!("`cwd` must be an absolute path, got `{raw}`");
    }
    if require_directory && !path.is_dir() {
        bail!("`cwd` `{}` is not an existing directory", path.display());
    }
    Ok(path)
}

fn execute_launch(
    conn: &Connection,
    run: &NewRun,
    cwd: &Path,
    native_id: Option<&str>,
    context_text: Option<&str>,
) -> Result<Value> {
    let run_id = run.run_id.as_str();
    let source = run.session_id.as_str();
    let prompt = run.prompt.as_str();
    let command = &run.command;
    let turn = match run.runtime {
        RuntimeMode::Native => crate::acp::resume(
            command,
            native_id.context("native attempt is missing its provider session id")?,
            cwd,
            prompt,
        ),
        RuntimeMode::Rebuild | RuntimeMode::CrossProvider => crate::acp::run(
            command,
            cwd,
            context_text.context("rebuilt attempt is missing its context text")?,
        ),
        RuntimeMode::Replay => bail!("replay attempts never launch an agent"),
    };
    let turn = match turn {
        Ok(turn) => turn,
        Err(error) => {
            let message = format!("{error:#}");
            records::mark_failed(conn, run_id, &now_iso(), &message).with_context(|| {
                format!(
                    "attempt `{run_id}` failed ({message}) and the failure could not be recorded"
                )
            })?;
            return Err(error).with_context(|| {
                format!("attempt `{run_id}` failed and is recorded in studio_runs")
            });
        }
    };

    let updates = turn.updates.len();
    let child = match archive_updates(conn, source, prompt, &turn.updates, cwd) {
        Ok(child) => child,
        Err(error) => {
            let message =
                format!("{updates} update(s) were returned but archiving failed: {error:#}");
            records::mark_failed(conn, run_id, &now_iso(), &message).with_context(|| {
                format!("attempt `{run_id}` could not record its archiving failure")
            })?;
            return Err(error).context("the agent finished but its updates could not be archived");
        }
    };
    let revision = if updates == 0 {
        None
    } else {
        match store::capture(conn, child.as_str()) {
            Ok(revision) => Some(revision),
            Err(error) => {
                let message = format!(
                    "updates were archived as `{}` but the result revision failed: {error:#}",
                    child.as_str()
                );
                records::mark_failed(conn, run_id, &now_iso(), &message).with_context(|| {
                    format!("attempt `{run_id}` could not record its revision failure")
                })?;
                return Err(error).context(
                    "the agent updates were archived but their revision could not be captured",
                );
            }
        }
    };
    records::mark_completed(
        conn,
        run_id,
        &now_iso(),
        child.as_str(),
        revision.as_deref(),
    )?;
    let run = records::load_run(conn, run_id)?
        .context("the completed attempt disappeared from studio_runs")?;
    Ok(json!({
        "run": run,
        "archived": {
            "session_id": child.as_str(),
            "revision": revision,
            "updates": updates,
        },
    }))
}

fn archive_updates(
    conn: &Connection,
    source: &str,
    prompt: &str,
    updates: &[Value],
    cwd: &Path,
) -> Result<SessionId> {
    let mut events = vec![SessionEvent::Message {
        role: crate::record::MessageRole::User,
        text: prompt.into(),
        at: None,
    }];
    events.extend(updates.iter().map(event_from_update));
    let mut session = Session::from_events(SessionId::now_v7(), "acp", events);
    session.cwd = Some(cwd.display().to_string());
    crate::studio::branch::reserve_local(conn, &session)?;
    let child = crate::archive::session_store::ingest(
        conn,
        &session,
        None,
        crate::archive::SessionOrigin::Import,
    )?;
    crate::archive::session_crud::set_lineage(
        conn,
        &child,
        &SessionId::new(source.to_string())?,
        "resume",
    )?;
    Ok(child)
}

fn event_from_update(update: &Value) -> SessionEvent {
    let inner = update
        .get("params")
        .and_then(|params| params.get("update"))
        .unwrap_or(update);
    if inner.get("sessionUpdate").and_then(Value::as_str) == Some("agent_message_chunk") {
        if let Some(text) = inner
            .get("content")
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
        {
            return SessionEvent::Message {
                role: MessageRole::Assistant,
                text: text.to_string(),
                at: None,
            };
        }
    }
    SessionEvent::Unknown {
        event_kind: "acp_update".to_string(),
        payload: update.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        execute as run_execute, seed_session, test_connection, RuntimeMode as Mode,
    };
    use super::*;
    use crate::studio::run::records;

    fn running_attempt(_conn: &Connection, source: &str, revision: &str, holder: &str) -> NewRun {
        NewRun {
            run_id: uuid::Uuid::now_v7().to_string(),
            session_id: source.to_string(),
            retry_of: None,
            runtime: Mode::Rebuild,
            provider: "claude".to_string(),
            model: None,
            status: RunStatus::Running,
            cwd: ".".to_string(),
            command: vec!["codex".to_string()],
            prompt: "continue".to_string(),
            selection: None,
            budget_tokens: None,
            attachments: AttachmentPolicy::Manifest,
            allow_truncation: true,
            source_revision: revision.to_string(),
            started_at: now_iso(),
            lease_until: Some(lease_until(Some(3600)).expect("valid run fixture")),
            holder: Some(holder.to_string()),
            loss: Vec::new(),
        }
    }

    #[test]
    fn launch_requires_explicit_consent() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "consent", &["one"], true);
        let dir = tempfile::tempdir().expect("valid run fixture");
        let error = run_execute(
            &conn,
            json!({
                "op": "continue",
                "source": source.clone(),
                "runtime": "rebuild",
                "provider": "codex",
                "cwd": dir.path().display().to_string(),
                "command": ["sivtr-nonexistent-acp-fixture"],
                "prompt": "go",
                "apply": true,
            }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("consent"));

        let runs = run_execute(&conn, json!({ "op": "runs", "session": source }))
            .expect("valid run fixture");
        assert!(runs["runs"].as_array().expect("array field").is_empty());
    }

    #[test]
    fn failed_launch_is_recorded_with_its_error() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "failed-launch", &["one"], true);
        let dir = tempfile::tempdir().expect("valid run fixture");
        let error = run_execute(
            &conn,
            json!({
                "op": "continue",
                "source": source.clone(),
                "runtime": "rebuild",
                "provider": "codex",
                "model": "gpt-5",
                "cwd": dir.path().display().to_string(),
                "command": ["sivtr-nonexistent-acp-fixture"],
                "prompt": "go",
                "apply": true,
                "consent": true,
            }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("recorded"));

        let runs = run_execute(&conn, json!({ "op": "runs", "session": source }))
            .expect("valid run fixture");
        let run = &runs["runs"][0];
        assert_eq!(run["status"], "failed");
        assert!(run["error"]
            .as_str()
            .expect("valid run fixture")
            .contains("sivtr-nonexistent-acp-fixture"));
        assert!(run["lease_until"].is_null());
    }

    #[test]
    fn lease_rejects_a_second_running_attempt() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "lease", &["one"], true);
        let revision = store::capture(&conn, &source).expect("valid run fixture");
        let seeded = running_attempt(&conn, &source, &revision, "device-b");
        records::insert_run(&conn, &seeded, false).expect("valid run fixture");

        let dir = tempfile::tempdir().expect("valid run fixture");
        let body = json!({
            "op": "continue",
            "source": source.clone(),
            "runtime": "rebuild",
            "provider": "codex",
            "cwd": dir.path().display().to_string(),
            "command": ["sivtr-nonexistent-acp-fixture"],
            "prompt": "go",
            "apply": true,
            "consent": true,
        });
        let error = run_execute(&conn, body.clone()).expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("already has a running attempt"));
        assert!(format!("{error:#}").contains("device-b"));

        let mut multi = body;
        multi
            .as_object_mut()
            .expect("valid run fixture")
            .insert("concurrency".to_string(), json!("multi-run"));
        let error = run_execute(&conn, multi).expect_err("invalid run request must fail");
        assert!(!format!("{error:#}").contains("already has a running attempt"));
    }

    #[test]
    fn retry_creates_an_independent_planned_attempt() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "retry", &["one", "two"], true);
        let revision = store::capture(&conn, &source).expect("valid run fixture");
        let seeded = running_attempt(&conn, &source, &revision, "device-a");
        let run_id = seeded.run_id.clone();
        records::insert_run(&conn, &seeded, false).expect("valid run fixture");
        records::mark_completed(&conn, &run_id, &now_iso(), &source, Some(revision.as_str()))
            .expect("valid run fixture");

        let planned = run_execute(
            &conn,
            json!({ "op": "retry", "run": run_id.clone(), "apply": false }),
        )
        .expect("valid run fixture");
        assert_eq!(planned["apply"].as_bool(), Some(false));
        assert_eq!(planned["run"]["status"], "planned");
        assert_eq!(planned["run"]["retry_of"], run_id);
        assert_ne!(planned["run"]["run_id"], run_id);
        assert_eq!(planned["run"]["source_revision"], revision);
        assert_eq!(planned["run"]["runtime"], "rebuild");
        assert_eq!(planned["runtime"]["mode"], "rebuild");
    }

    #[test]
    fn retry_rejects_a_running_attempt() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "retry-running", &["one"], true);
        let revision = store::capture(&conn, &source).expect("valid run fixture");
        let seeded = running_attempt(&conn, &source, &revision, "device-a");
        let run_id = seeded.run_id.clone();
        records::insert_run(&conn, &seeded, false).expect("valid run fixture");

        let error = run_execute(&conn, json!({ "op": "retry", "run": run_id }))
            .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("still running"));
    }

    #[test]
    fn archived_updates_are_searchable_and_linked_by_lineage() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "archive-updates", &["parent turn"], true);
        let dir = tempfile::tempdir().expect("valid run fixture");
        let updates = vec![json!({
            "params": { "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "fresh answer about wombats" }
            }}
        })];
        let child = archive_updates(&conn, &source, "question", &updates, dir.path())
            .expect("valid run fixture");

        let loaded = crate::archive::session_log::load(&conn, &child)
            .expect("valid run fixture")
            .expect("child session");
        assert!(
            crate::studio::run::render_session_text(&loaded).contains("fresh answer about wombats")
        );
        let postings: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM postings p
                 JOIN records r ON r.id = p.record_id
                 JOIN sessions s ON s.id = r.session_row
                 WHERE s.global_id = ?1",
                [child.as_str()],
                |row| row.get(0),
            )
            .expect("valid run fixture");
        assert!(postings > 0, "archived updates must be indexed");
        let (parent, relation): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT parent_global_id, relation FROM sessions WHERE global_id = ?1",
                [child.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("valid run fixture");
        assert_eq!(parent.as_deref(), Some(source.as_str()));
        assert_eq!(relation.as_deref(), Some("resume"));
    }

    #[test]
    fn native_run_does_not_invent_a_link() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "native-no-link", &["one"], false);
        let dir = tempfile::tempdir().expect("valid run fixture");
        let error = run_execute(
            &conn,
            json!({
                "op": "continue",
                "source": source,
                "runtime": "native",
                "cwd": dir.path().display().to_string(),
                "command": ["sivtr-nonexistent-acp-fixture"],
                "prompt": "go",
                "apply": true,
                "consent": true,
            }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("no native link"));
    }
}
