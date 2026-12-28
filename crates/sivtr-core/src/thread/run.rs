//! Node-local agent Runs, continuation planning and ACP execution.
//!
//! A Run owns one native agent session and references the Thread Versions it
//! produced. Continuations reuse a cache-compatible Run/session when the target
//! Version only extends the Run's prefix, send only the delta, and otherwise
//! start a new native session without overwriting an advanced head.

use std::io::{BufRead, Write};
use std::path::Path;

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde_json::{json, Map, Value};

use crate::acp::mcp::{fingerprint_material, parse_mcp_servers};
use crate::acp::runtime::AcpClient;
use crate::acp::{AcpProcess, McpServerStdio};
use crate::record::MessageRole;
use crate::session::SessionEvent;

use super::model::*;
use super::ops::{self, optional_bool, optional_str, required_str};
use super::store;

/// Minimal ACP driver so real child processes and synthetic in-memory fixtures
/// exercise the same continuation code.
pub trait AcpDriver {
    fn initialize(&mut self) -> Result<()>;
    fn new_session(&mut self, cwd: &str) -> Result<String>;
    fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()>;
    /// Create a session carrying validated local stdio MCP servers.
    fn new_session_with_mcp(
        &mut self,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<String> {
        ensure!(
            mcp_servers.is_empty(),
            "this ACP driver cannot attach MCP servers"
        );
        self.new_session(cwd)
    }
    /// Load a session carrying validated local stdio MCP servers.
    fn load_session_with_mcp(
        &mut self,
        session_id: &str,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<()> {
        ensure!(
            mcp_servers.is_empty(),
            "this ACP driver cannot attach MCP servers"
        );
        self.load_session(session_id, cwd)
    }
    fn prompt(&mut self, session_id: &str, text: &str) -> Result<Vec<Value>>;
    /// Stream each notification to `on_update` as it arrives, then return all
    /// updates. Drivers without native streaming may fall back to `prompt`.
    fn prompt_streaming(
        &mut self,
        session_id: &str,
        text: &str,
        on_update: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<Vec<Value>> {
        let updates = self.prompt(session_id, text)?;
        for update in &updates {
            on_update(update)?;
        }
        Ok(updates)
    }
}

impl AcpDriver for AcpProcess {
    fn initialize(&mut self) -> Result<()> {
        AcpProcess::initialize(self).map(|_| ())
    }

    fn new_session(&mut self, cwd: &str) -> Result<String> {
        AcpProcess::new_session(self, cwd)
    }

    fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()> {
        AcpProcess::load_session(self, session_id, cwd)
    }

    fn new_session_with_mcp(
        &mut self,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<String> {
        AcpProcess::new_session_with_mcp(self, cwd, mcp_servers)
    }

    fn load_session_with_mcp(
        &mut self,
        session_id: &str,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<()> {
        AcpProcess::load_session_with_mcp(self, session_id, cwd, mcp_servers)
    }

    fn prompt(&mut self, session_id: &str, text: &str) -> Result<Vec<Value>> {
        AcpProcess::prompt(self, session_id, text)
    }

    fn prompt_streaming(
        &mut self,
        session_id: &str,
        text: &str,
        on_update: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<Vec<Value>> {
        AcpProcess::prompt_streaming(self, session_id, text, on_update)
    }
}

/// Adapter implementing [`AcpDriver`] over the in-memory test-friendly client.
pub struct AcpClientDriver<'a, R: BufRead, W: Write> {
    client: &'a mut AcpClient<R, W>,
}

impl<'a, R: BufRead, W: Write> AcpClientDriver<'a, R, W> {
    pub fn new(client: &'a mut AcpClient<R, W>) -> Self {
        Self { client }
    }
}

impl<R: BufRead, W: Write> AcpDriver for AcpClientDriver<'_, R, W> {
    fn initialize(&mut self) -> Result<()> {
        self.client.initialize().map(|_| ())
    }

    fn new_session(&mut self, cwd: &str) -> Result<String> {
        self.client.new_session(cwd)
    }

    fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()> {
        self.client.load_session(session_id, cwd)
    }

    fn new_session_with_mcp(
        &mut self,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<String> {
        self.client.new_session_with_mcp(cwd, mcp_servers)
    }

    fn load_session_with_mcp(
        &mut self,
        session_id: &str,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<()> {
        self.client
            .load_session_with_mcp(session_id, cwd, mcp_servers)
    }

    fn prompt(&mut self, session_id: &str, text: &str) -> Result<Vec<Value>> {
        self.client.prompt(session_id, text)
    }

    fn prompt_streaming(
        &mut self,
        session_id: &str,
        text: &str,
        on_update: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<Vec<Value>> {
        self.client.prompt_streaming(session_id, text, on_update)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinueMode {
    /// Same native session, unchanged prefix.
    Resume,
    /// Same native session, append-only delta turns injected before the prompt.
    ResumeWithDelta,
    /// New native session seeded from a Version projection.
    Replay,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ContinuePlan {
    #[serde(skip)]
    local_only_handoff: bool,
    pub thread_id: String,
    pub participant: String,
    pub target_version: String,
    pub mode: ContinueMode,
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    pub profile_fingerprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub cwd: String,
    pub seed_turn_ids: Vec<String>,
    pub seed_text: String,
    pub delta_turn_ids: Vec<String>,
    pub delta_text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

/// Enforce the execution target contract: explicit local node, absolute cwd
/// and explicit consent. Cloud/storage replicas never spawn agents.
pub fn validate_execution_target(fields: &Map<String, Value>) -> Result<(String, String)> {
    let node = required_str(fields, "node")?;
    let node_trimmed = node.trim();
    if node_trimmed.is_empty() {
        return Err(error(
            ThreadErrorCode::ExecutionRejected,
            "execution requires an explicit `node` target",
        ));
    }
    let lower = node_trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "cloud" | "storage" | "s3" | "remote" | "database" | "archive"
    ) {
        return Err(error(
            ThreadErrorCode::ExecutionRejected,
            format!("node target `{node_trimmed}` is storage/cloud-only and cannot execute agents"),
        ));
    }
    let local_node = std::env::var("SIVTR_NODE_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| crate::cloud::device_id().ok());
    let is_local = lower == "local"
        || local_node
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(node_trimmed));
    if !is_local {
        return Err(error(
            ThreadErrorCode::ExecutionRejected,
            format!(
                "node target `{node_trimmed}` is not this node; execution must target the local node explicitly"
            ),
        ));
    }
    let cwd = required_str(fields, "cwd")?;
    let path = Path::new(&cwd);
    if !path.is_absolute() {
        return Err(error(
            ThreadErrorCode::ExecutionRejected,
            format!("execution requires an absolute `cwd`, got `{cwd}`"),
        ));
    }
    let consent = optional_bool(fields, "consent", false)?;
    if !consent {
        return Err(error(
            ThreadErrorCode::ExecutionRejected,
            "execution requires explicit `consent: true` for this node target",
        ));
    }
    Ok((node_trimmed.to_string(), cwd))
}

pub(crate) fn parse_command_argv(value: &Value) -> Result<Vec<String>> {
    let argv = match value {
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str().map(str::to_string).ok_or_else(|| {
                    error(
                        ThreadErrorCode::ExecutionRejected,
                        "`command` entries must be strings",
                    )
                })
            })
            .collect::<Result<Vec<_>>>()?,
        Value::String(text) => text.split_whitespace().map(str::to_string).collect(),
        _ => {
            return Err(error(
                ThreadErrorCode::ExecutionRejected,
                "`command` must be an argv array or command string",
            ))
        }
    };
    if argv.is_empty() {
        return Err(error(
            ThreadErrorCode::ExecutionRejected,
            "`command` must not be empty",
        ));
    }
    Ok(argv)
}

fn command_argv(fields: &Map<String, Value>) -> Result<Vec<String>> {
    let value = fields.get("command").ok_or_else(|| {
        error(
            ThreadErrorCode::ExecutionRejected,
            "execution requires an explicit `command` argv array",
        )
    })?;
    parse_command_argv(value)
}

fn mcp_servers_from_fields(fields: &Map<String, Value>) -> Result<Vec<McpServerStdio>> {
    parse_mcp_servers(fields).map_err(|failure| {
        error(
            ThreadErrorCode::ExecutionRejected,
            format!("invalid `mcp_servers`: {failure:#}"),
        )
    })
}

fn profile_fingerprint(
    provider: &str,
    cwd: &str,
    argv: &[String],
    mcp_servers: &[McpServerStdio],
) -> String {
    let mut canonical = format!("{provider}\0{cwd}\0{}", argv.join("\0"));
    let mcp_material = fingerprint_material(mcp_servers);
    if !mcp_material.is_empty() {
        canonical.push_str("\0mcp");
        canonical.push_str(&mcp_material);
    }
    store::hash_bytes(canonical.as_bytes())
}

fn lease_until_from_fields(fields: &Map<String, Value>) -> Result<Option<String>> {
    let until = optional_str(fields, "until")?.or(optional_str(fields, "lease_until")?);
    if let Some(until) = &until {
        let parsed = chrono::DateTime::parse_from_rfc3339(until)
            .with_context(|| format!("invalid lease expiry `{until}`"))?;
        ensure!(
            parsed > chrono::Utc::now(),
            "lease expiry must be in the future"
        );
    }
    Ok(until)
}

fn participant_from_fields(fields: &Map<String, Value>) -> Result<String> {
    let raw = match fields.get("participant") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.as_str()),
        Some(_) => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "`participant` must be a string",
            ))
        }
    };
    let participant = match raw {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Err(error(
                    ThreadErrorCode::InvalidRequest,
                    "`participant` must not be empty",
                ));
            }
            trimmed.to_string()
        }
        None => DEFAULT_PARTICIPANT.to_string(),
    };
    if participant.chars().any(char::is_control) {
        return Err(error(
            ThreadErrorCode::InvalidRequest,
            "`participant` must not contain control characters",
        ));
    }
    if participant.chars().count() > 128 {
        return Err(error(
            ThreadErrorCode::InvalidRequest,
            "`participant` must be at most 128 characters",
        ));
    }
    Ok(participant)
}

fn seed_turns_from_request(
    _conn: &Connection,
    version: &Version,
    fields: &Map<String, Value>,
) -> Result<Vec<String>> {
    let raw = fields
        .get("turns")
        .or_else(|| fields.get("seed_turns"))
        .or_else(|| fields.get("indices"));
    let Some(raw) = raw else {
        // A new session never inherits unrequested history; callers opt in by
        // passing explicit seed turns.
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let turns = raw.as_array().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            "seed `turns` must be an array of turn ids or 1-based positions",
        )
    })?;
    let mut selected = Vec::new();
    for item in turns {
        if let Some(turn_id) = item.as_str() {
            ensure!(
                version.turns.iter().any(|candidate| candidate == turn_id),
                "seed turn `{turn_id}` is not in version `{}`",
                version.id
            );
            selected.push(turn_id.to_string());
        } else if let Some(position) = item.as_u64() {
            let position = usize::try_from(position).context("seed turn position")?;
            ensure!(
                (1..=version.turns.len()).contains(&position),
                "seed turn position {position} is outside version `{}`",
                version.id
            );
            selected.push(version.turns[position - 1].clone());
        } else {
            anyhow::bail!("seed turns must be turn ids or 1-based positions");
        }
    }
    Ok(selected)
}

fn render_turn_text(conn: &Connection, turn_id: &str) -> Result<String> {
    let items = store::read_turn_items(conn, turn_id)?;
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        match item.reference.kind.as_str() {
            "record" => {
                let record: crate::record::WorkRecord =
                    serde_json::from_value(item.value).context("decode record for replay seed")?;
                parts.push(record.combined_text());
            }
            "event" => {
                let event: SessionEvent =
                    serde_json::from_value(item.value).context("decode event for replay seed")?;
                parts.push(render_event(&event));
            }
            _ => parts.push(item.value.to_string()),
        }
    }
    Ok(parts
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

fn render_event(event: &SessionEvent) -> String {
    match event {
        SessionEvent::Message { role, text, .. } => {
            let label = match role {
                MessageRole::User => "user",
                MessageRole::Assistant => "assistant",
                MessageRole::System => "system",
                MessageRole::Reasoning => "reasoning",
            };
            format!("{label}: {text}")
        }
        SessionEvent::ToolCall { name, input, .. } => format!("tool {name}: {input}"),
        SessionEvent::ToolUpdate { output, .. } => output.clone().unwrap_or_default(),
        SessionEvent::Usage { .. } => String::new(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn render_turns_text(conn: &Connection, turn_ids: &[String]) -> Result<String> {
    let mut texts = Vec::new();
    for turn_id in turn_ids {
        let text = render_turn_text(conn, turn_id)?;
        if !text.is_empty() {
            texts.push(text);
        }
    }
    Ok(texts.join("\n\n"))
}

/// Validate a pinned local reference against the exact Thread, including branch history.
pub fn version_belongs_to_thread(
    conn: &Connection,
    thread: &Thread,
    version_id: &str,
) -> Result<bool> {
    if version_id == thread.head_version {
        return Ok(true);
    }
    if store::version_history(conn, &thread.id)?
        .iter()
        .any(|version| version.id == version_id)
    {
        return Ok(true);
    }
    store::is_ancestor(conn, version_id, &thread.head_version)
}

fn prefix_delta(conn: &Connection, run: &Run, target: &Version) -> Result<Option<Vec<String>>> {
    let last = store::read_version(conn, &run.last_version)?;
    if target.turns.len() < last.turns.len() || target.turns[..last.turns.len()] != last.turns[..] {
        return Ok(None);
    }
    Ok(Some(target.turns[last.turns.len()..].to_vec()))
}

/// Whether every Turn added after a Run's `last_version` was authored by the
/// same participant. Unattributed appends belong to the default `main`
/// participant, preserving `main`'s own append continuation. Foreign Turns
/// must never be injected implicitly into another participant's native
/// session; callers can still select them explicitly through replay seeds.
fn delta_belongs_to_participant(
    conn: &Connection,
    participant: &str,
    target: &Version,
    delta: &[String],
) -> Result<bool> {
    if delta.is_empty() {
        return Ok(true);
    }
    let versions = store::reachable_versions(conn, &target.id)?;
    for turn_id in delta {
        let mut introduced = false;
        for version in &versions {
            if !version.turns.iter().any(|turn| turn == turn_id) {
                continue;
            }
            let mut adds_turn = true;
            for parent_id in &version.parents {
                let parent_has_turn = store::read_version_optional(conn, parent_id)?
                    .is_some_and(|parent| parent.turns.iter().any(|turn| turn == turn_id));
                if parent_has_turn {
                    adds_turn = false;
                    break;
                }
            }
            if !adds_turn {
                continue;
            }
            introduced = true;
            let owner = match &version.run_id {
                Some(run_id) => store::get_run(conn, run_id)?.participant,
                None => DEFAULT_PARTICIPANT.to_string(),
            };
            if owner != participant {
                return Ok(false);
            }
        }
        if !introduced {
            return Ok(false);
        }
    }
    Ok(true)
}

fn profile_matches(run: &Run, provider: &str, fingerprint: &str, node: &str, cwd: &str) -> bool {
    run.provider == provider
        && run.profile_fingerprint == fingerprint
        && run.node_id == node
        && run.cwd == cwd
        && run.session_id.is_some()
        && matches!(run.status, RunStatus::Running | RunStatus::Idle)
}

/// Compute resume/resume-with-delta/replay semantics without launching anything.
pub fn plan_continue(conn: &Connection, fields: &Map<String, Value>) -> Result<ContinuePlan> {
    let (node, cwd) = validate_execution_target(fields)?;
    let argv = command_argv(fields)?;
    let mcp_servers = mcp_servers_from_fields(fields)?;
    let participant = participant_from_fields(fields)?;
    let fresh = match fields.get("fresh") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "`fresh` must be a boolean",
            ))
        }
    };
    let (thread_id, _, _) = ops::resolve_thread_selector_public(fields)?;
    let thread = store::get_thread(conn, &thread_id)?;
    ensure!(!thread.deleted, "thread `{thread_id}` is deleted");
    let local_only_handoff = optional_bool(fields, "local_only_handoff", false)?;
    ensure!(
        !local_only_handoff || (fresh && thread.policy == ReplicationPolicy::LocalOnly),
        "forbidden_scope: a local-only handoff requires a fresh session in a local-only Thread"
    );
    let target_version_id = match optional_str(fields, "version")? {
        Some(selector) => ops::resolve_version_selector(conn, &selector)?,
        None => thread.head_version.clone(),
    };
    let target = store::read_version(conn, &target_version_id)?;
    ensure!(
        version_belongs_to_thread(conn, &thread, &target_version_id)?,
        "version `{target_version_id}` does not belong to thread `{thread_id}`"
    );
    let requested_provider = optional_str(fields, "provider")?;
    let provider = match requested_provider {
        Some(provider) => provider,
        None => version_provider(conn, &target)?.ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "continuing requires an explicit `provider`",
            )
        })?,
    };
    let fingerprint = profile_fingerprint(&provider, &cwd, &argv, &mcp_servers);
    let participant_runs = store::list_runs_for_thread_participant(conn, &thread_id, &participant)?;

    if let Some(running) = participant_runs
        .iter()
        .find(|run| run.status == RunStatus::Running)
    {
        return Err(error(
            ThreadErrorCode::RunConflict,
            format!(
                "thread `{thread_id}` participant `{participant}` has a running run `{}`; stop it before starting another",
                running.id
            ),
        ));
    }

    if !fresh {
        for run in &participant_runs {
            if !profile_matches(run, &provider, &fingerprint, &node, &cwd) {
                continue;
            }
            let Some(delta) = prefix_delta(conn, run, &target)? else {
                continue;
            };
            if !delta_belongs_to_participant(conn, &participant, &target, &delta)? {
                continue;
            }
            store::ensure_cwd_available(conn, &cwd, None)?;
            return resume_plan_with_delta(
                conn,
                run,
                &target,
                delta,
                &provider,
                &fingerprint,
                &cwd,
            );
        }
    }

    store::ensure_cwd_available(conn, &cwd, None)?;
    let seed_turn_ids = seed_turns_from_request(conn, &target, fields)?;
    let seed_text = render_turns_text(conn, &seed_turn_ids)?;
    Ok(ContinuePlan {
        local_only_handoff,
        thread_id: thread.id.clone(),
        participant,
        target_version: target.id.clone(),
        mode: ContinueMode::Replay,
        provider,
        run_id: None,
        profile_fingerprint: fingerprint,
        session_id: None,
        cwd,
        seed_turn_ids,
        seed_text,
        delta_turn_ids: Vec::new(),
        delta_text: String::new(),
        reason: if fresh {
            "fresh".to_string()
        } else {
            "no_compatible_run".to_string()
        },
    })
}

fn resume_plan_with_delta(
    conn: &Connection,
    run: &Run,
    target: &Version,
    delta: Vec<String>,
    provider: &str,
    fingerprint: &str,
    cwd: &str,
) -> Result<ContinuePlan> {
    let delta_text = render_turns_text(conn, &delta)?;
    let mode = if delta.is_empty() {
        ContinueMode::Resume
    } else {
        ContinueMode::ResumeWithDelta
    };
    Ok(ContinuePlan {
        local_only_handoff: false,
        thread_id: run.thread_id.clone(),
        participant: run.participant.clone(),
        target_version: target.id.clone(),
        mode,
        provider: provider.to_string(),
        run_id: Some(run.id.clone()),
        profile_fingerprint: fingerprint.to_string(),
        session_id: run.session_id.clone(),
        cwd: cwd.to_string(),
        seed_turn_ids: Vec::new(),
        seed_text: String::new(),
        delta_turn_ids: delta,
        delta_text,
        reason: String::new(),
    })
}

fn version_provider(conn: &Connection, version: &Version) -> Result<Option<String>> {
    for turn_id in version.turns.iter().rev() {
        let turn = store::read_turn(conn, turn_id)?;
        if let Some(provider) = turn.provenance.provider {
            if !provider.trim().is_empty() {
                return Ok(Some(provider));
            }
        }
    }
    Ok(None)
}

fn extract_update_text(update: &Value) -> Option<String> {
    let candidate = update
        .get("params")
        .and_then(|params| params.get("update"))
        .or_else(|| update.get("update"))
        .unwrap_or(update);
    let kind = candidate
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !kind.is_empty()
        && !kind.contains("chunk")
        && !kind.contains("message")
        && !kind.contains("thought")
    {
        return None;
    }
    let content = candidate.get("content").unwrap_or(candidate);
    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return Some(text.to_string());
    }
    if let Some(text) = content.get("content").and_then(Value::as_str) {
        return Some(text.to_string());
    }
    None
}

pub fn events_from_acp(prompt: &str, updates: &[Value]) -> Vec<SessionEvent> {
    let mut events = Vec::new();
    if !prompt.trim().is_empty() {
        events.push(SessionEvent::Message {
            role: MessageRole::User,
            text: prompt.to_string(),
            at: None,
        });
    }
    let mut text = String::new();
    for update in updates {
        if let Some(chunk) = extract_update_text(update) {
            text.push_str(&chunk);
        }
    }
    if !text.is_empty() {
        events.push(SessionEvent::Message {
            role: MessageRole::Assistant,
            text,
            at: None,
        });
    } else if !updates.is_empty() {
        events.push(SessionEvent::Unknown {
            event_kind: "acp_update".to_string(),
            payload: json!({"updates": updates}),
        });
    }
    events
}

fn turns_from_events_for_run(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    events: Vec<SessionEvent>,
) -> Result<Vec<Turn>> {
    let mut fields = Map::new();
    fields.insert("events".to_string(), serde_json::to_value(&events)?);
    fields.insert("provider".to_string(), json!(provider));
    fields.insert("session_id".to_string(), json!(session_id));
    fields.insert("source_kind".to_string(), json!("agent"));
    ops::turns_from_fields(conn, &fields)
}

fn mark_run_failed(conn: &Connection, run: &Run, message: String) {
    let mut failed = run.clone();
    failed.status = if crate::acp::interaction_cancelled() {
        RunStatus::Cancelled
    } else {
        RunStatus::Failed
    };
    failed.error = Some(message);
    failed.lease_until = None;
    failed.updated_at = store::now();
    if let Err(error) = store::update_run(conn, &failed) {
        eprintln!("sivtr: failed to persist Run status: {error:#}");
    }
}

/// Releases a durable cwd reservation when a live create unwinds without
/// committing, including early returns, driver failures and panics. The lease
/// keeps the ownership lock until the release attempt finishes; if deletion
/// fails, dropping the lease frees the lock so the leftover row is reclaimed as
/// abandoned by the next reconciliation instead of blocking the cwd forever.
struct CwdReservationGuard<'a> {
    conn: &'a Connection,
    lease: Option<store::CwdReservationLease>,
}

impl Drop for CwdReservationGuard<'_> {
    fn drop(&mut self) {
        let Some(lease) = self.lease.take() else {
            return;
        };
        if let Err(error) = store::release_cwd_reservation(self.conn, lease.id()) {
            crate::diagnostics::warn(format!(
                "failed to release cwd reservation `{}`: {error:#}; it will be reclaimed once the lock is released",
                lease.id()
            ));
        }
    }
}

/// Create a live Thread: `session/new` through an ACP driver, optional initial
/// prompt/update Turn, initial Version and an idle Run attached to the session.
pub fn create_live_with_driver(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
) -> Result<Value> {
    create_live_with_driver_streaming(conn, fields, driver, &mut |_| Ok(()))
}

/// Like [`create_live_with_driver`], forwarding each ACP notification to
/// `on_update` while the prompt is still running.
pub fn create_live_with_driver_streaming(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    store::init(conn)?;
    let (node, cwd) = validate_execution_target(fields)?;
    let argv = command_argv(fields)?;
    let mcp_servers = mcp_servers_from_fields(fields)?;
    let participant = participant_from_fields(fields)?;
    let provider = required_str(fields, "provider")?;
    let fingerprint = profile_fingerprint(&provider, &cwd, &argv, &mcp_servers);
    let prompt = optional_str(fields, "prompt")?
        .or(optional_str(fields, "text")?)
        .unwrap_or_default();
    let lease_until = lease_until_from_fields(fields)?;
    let title = optional_str(fields, "title")?
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| {
            if prompt.trim().is_empty() {
                format!("{provider} thread")
            } else {
                prompt.trim().chars().take(80).collect()
            }
        });
    let lease = store::reserve_cwd(conn, &node, &cwd)?;
    let committed_reservation = lease.id().to_string();
    let mut reservation = CwdReservationGuard {
        conn,
        lease: Some(lease),
    };
    let result = (|| -> Result<Value> {
        driver.initialize().context("ACP initialize failed")?;
        let session_id = driver
            .new_session_with_mcp(&cwd, &mcp_servers)
            .context("ACP session/new failed")?;
        let updates = if prompt.trim().is_empty() {
            Vec::new()
        } else {
            driver
                .prompt_streaming(&session_id, &prompt, on_update)
                .context("ACP session/prompt failed")?
        };
        let events = events_from_acp(&prompt, &updates);
        let turns = if events.is_empty() {
            Vec::new()
        } else {
            turns_from_events_for_run(conn, &provider, &session_id, events)?
        };
        let run_id = store::new_id();
        let (thread, version, run) = store::with_immediate_tx(conn, move |tx| {
            let (thread, version) = ops::create_thread_with_turns_in_tx(
                tx,
                fields,
                title,
                &turns,
                Some(cwd.as_str()),
                "live thread",
                Some(run_id.as_str()),
            )?;
            let now = store::now();
            let run = Run {
                id: run_id,
                thread_id: thread.id.clone(),
                participant,
                base_version: version.id.clone(),
                last_version: version.id.clone(),
                provider,
                profile_fingerprint: fingerprint,
                command: argv,
                node_id: node,
                cwd,
                session_id: Some(session_id),
                status: RunStatus::Idle,
                lease_until,
                error: None,
                created_at: now.clone(),
                updated_at: now,
            };
            store::insert_run(tx, &run)?;
            store::release_cwd_reservation(tx, &committed_reservation)?;
            Ok((thread, version, run))
        })?;
        let thread = store::get_thread(conn, &thread.id)?;
        let participant = run.participant.clone();
        Ok(json!({
            "thread": thread,
            "version": version,
            "run": run,
            "participant": participant,
            "session_id": run.session_id,
            "mode": "created",
            "updates": updates.len(),
        }))
    })();
    let value = result?;
    reservation.lease = None;
    Ok(value)
}

/// Execute continue/resume/replay through an ACP driver and commit the
/// resulting Turn through the same immutable Version path as every other append.
pub fn continue_with_driver(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
) -> Result<Value> {
    continue_with_driver_streaming(conn, fields, driver, &mut |_| Ok(()))
}

/// Like [`continue_with_driver`], forwarding each ACP notification to
/// `on_update` while the resumed or replayed prompt is still running.
pub fn continue_with_driver_streaming(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    store::init(conn)?;
    let plan = plan_continue(conn, fields)?;
    let argv = command_argv(fields)?;
    let mcp_servers = mcp_servers_from_fields(fields)?;
    let prompt = optional_str(fields, "prompt")?.unwrap_or_default();
    ensure!(
        !prompt.trim().is_empty() || plan.mode == ContinueMode::Replay,
        "continue requires a non-empty `prompt`"
    );
    let now = store::now();
    let (node, _) = validate_execution_target(fields)?;
    let lease_until = lease_until_from_fields(fields)?;
    let mut run = match (&plan.mode, &plan.run_id) {
        (ContinueMode::Replay, _) => {
            let candidate = Run {
                id: store::new_id(),
                thread_id: plan.thread_id.clone(),
                participant: plan.participant.clone(),
                base_version: plan.target_version.clone(),
                last_version: plan.target_version.clone(),
                provider: plan.provider.clone(),
                profile_fingerprint: plan.profile_fingerprint.clone(),
                command: argv,
                node_id: node,
                cwd: plan.cwd.clone(),
                session_id: None,
                status: RunStatus::Running,
                lease_until: lease_until.clone(),
                error: None,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            store::with_immediate_tx(conn, |tx| {
                store::ensure_cwd_available(tx, &candidate.cwd, None)?;
                store::insert_run(tx, &candidate)?;
                Ok(candidate.clone())
            })?
        }
        (_, Some(run_id)) => {
            let participant = plan.participant.clone();
            let cwd = plan.cwd.clone();
            store::with_immediate_tx(conn, |tx| {
                let mut run = store::get_run(tx, run_id)?;
                if run.participant != participant {
                    return Err(error(
                        ThreadErrorCode::RunConflict,
                        format!(
                            "run `{}` belongs to participant `{}`, not `{participant}`",
                            run.id, run.participant
                        ),
                    ));
                }
                if run.status == RunStatus::Running {
                    return Err(error(
                        ThreadErrorCode::RunConflict,
                        format!("run `{}` is already running", run.id),
                    ));
                }
                if matches!(run.status, RunStatus::Failed | RunStatus::Cancelled) {
                    return Err(error(
                        ThreadErrorCode::RunConflict,
                        format!("run `{}` is not resumable", run.id),
                    ));
                }
                store::ensure_cwd_available(tx, &cwd, Some(&run.id))?;
                run.status = RunStatus::Running;
                run.error = None;
                run.lease_until = lease_until.clone();
                run.updated_at = now.clone();
                store::update_run(tx, &run)?;
                Ok(run)
            })?
        }
        _ => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "resume plan is missing run id",
            ))
        }
    };

    let execution: Result<(String, String, Vec<Value>)> = (|| {
        driver.initialize().context("ACP initialize failed")?;
        match plan.mode {
            ContinueMode::Resume => {
                let session_id = plan
                    .session_id
                    .clone()
                    .context("resume plan is missing session id")?;
                driver
                    .load_session_with_mcp(&session_id, &plan.cwd, &mcp_servers)
                    .context("ACP session/load failed")?;
                let updates = driver
                    .prompt_streaming(&session_id, &prompt, on_update)
                    .context("ACP session/prompt failed")?;
                Ok((session_id, prompt.clone(), updates))
            }
            ContinueMode::ResumeWithDelta => {
                let session_id = plan
                    .session_id
                    .clone()
                    .context("delta resume plan is missing session id")?;
                driver
                    .load_session_with_mcp(&session_id, &plan.cwd, &mcp_servers)
                    .context("ACP session/load failed")?;
                let effective_prompt = if plan.delta_text.trim().is_empty() {
                    prompt.clone()
                } else if prompt.trim().is_empty() {
                    format!(
                        "Additional Thread Turns since your last turn:\n{}\n\nContinue from here.",
                        plan.delta_text
                    )
                } else {
                    format!(
                        "Additional Thread Turns since your last turn:\n{}\n\nUser request:\n{prompt}",
                        plan.delta_text
                    )
                };
                let updates = driver
                    .prompt_streaming(&session_id, &effective_prompt, on_update)
                    .context("ACP session/prompt failed")?;
                Ok((session_id, prompt.clone(), updates))
            }
            ContinueMode::Replay => {
                let new_session = driver
                    .new_session_with_mcp(&plan.cwd, &mcp_servers)
                    .context("ACP session/new failed")?;
                let effective_prompt = if plan.seed_text.trim().is_empty() {
                    prompt.clone()
                } else if prompt.trim().is_empty() {
                    format!(
                        "Replay context from selected turns:\n{}\n\nContinue from here.",
                        plan.seed_text
                    )
                } else {
                    format!(
                        "Replay context from selected turns:\n{}\n\nUser request:\n{prompt}",
                        plan.seed_text
                    )
                };
                let updates = driver
                    .prompt_streaming(&new_session, &effective_prompt, on_update)
                    .context("ACP session/prompt failed")?;
                Ok((new_session, prompt.clone(), updates))
            }
        }
    })();
    let (session_id, recorded_prompt, updates) = match execution {
        Ok(value) => value,
        Err(error) => {
            mark_run_failed(conn, &run, format!("{error:#}"));
            return Err(error);
        }
    };
    let events = events_from_acp(&recorded_prompt, &updates);
    let message = match plan.mode {
        ContinueMode::Resume => "acp resume append",
        ContinueMode::ResumeWithDelta => "acp delta append",
        ContinueMode::Replay => "acp replay append",
    };
    let commit_result = store::with_immediate_tx(conn, |tx| {
        let thread = store::get_thread(tx, &plan.thread_id)?;
        ensure!(!thread.deleted, "thread `{}` is deleted", plan.thread_id);
        // Policy is mutable while the agent runs. Check before materializing any
        // content, under the same writer lock as the head and branch commits.
        ensure!(
            !plan.local_only_handoff || thread.policy == ReplicationPolicy::LocalOnly,
            "forbidden_scope: destination is no longer local-only"
        );
        let turns = turns_from_events_for_run(tx, &plan.provider, &session_id, events)?;
        let (updated, version, branch) = ops::commit_run_output_in_tx(
            tx,
            &thread.id,
            &plan.target_version,
            &turns,
            message,
            &run.id,
        )?;
        let mut committed_run = run.clone();
        committed_run.last_version = version.id.clone();
        committed_run.session_id = Some(session_id.clone());
        committed_run.status = RunStatus::Idle;
        committed_run.error = None;
        committed_run.lease_until = None;
        committed_run.updated_at = store::now();
        store::update_run(tx, &committed_run)?;
        Ok((updated, version, branch, committed_run))
    });
    let (updated, version, branch) = match commit_result {
        Ok((updated, version, branch, committed_run)) => {
            run = committed_run;
            (updated, version, branch)
        }
        Err(error) => {
            mark_run_failed(conn, &run, format!("{error:#}"));
            return Err(error);
        }
    };
    let thread = store::get_thread(conn, &updated.id)?;
    let participant = plan.participant.clone();
    Ok(json!({
        "mode": plan.mode,
        "reason": plan.reason,
        "participant": participant,
        "thread": thread,
        "version": version,
        "branch": branch,
        "run": run,
        "session_id": session_id,
        "previous_session_id": plan.session_id,
        "turn_ids": version.turns,
        "updates": updates.len(),
        "seed_turn_ids": plan.seed_turn_ids,
        "delta_turn_ids": plan.delta_turn_ids,
    }))
}

pub fn continue_plan_json(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let plan = plan_continue(conn, fields)?;
    let participant = plan.participant.clone();
    Ok(json!({
        "plan": plan,
        "mode": plan.mode,
        "reason": plan.reason,
        "participant": participant,
    }))
}
