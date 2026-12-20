//! Runtime bindings, leases, continuation/resume/replay planning and synthetic
//! ACP execution.

use std::io::{BufRead, Write};
use std::path::Path;

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde_json::{json, Map, Value};

use crate::acp::runtime::AcpClient;
use crate::acp::AcpProcess;
use crate::record::MessageRole;
use crate::session::SessionEvent;

use super::model::*;
use super::ops::{self, optional_bool, optional_str, optional_str_vec, required_str};
use super::store;

/// Minimal ACP driver so real child processes and synthetic in-memory fixtures
/// exercise the same continuation code.
pub trait AcpDriver {
    fn initialize(&mut self) -> Result<()>;
    fn new_session(&mut self, cwd: &str) -> Result<String>;
    fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()>;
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
    Resume,
    Replay,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ContinuePlan {
    pub thread_id: String,
    pub head_version: String,
    pub mode: ContinueMode,
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub cwd: String,
    pub transport: BindingTransport,
    pub capabilities: Vec<String>,
    pub seed_turn_ids: Vec<String>,
    pub seed_text: String,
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

fn lease_active(binding: &Binding) -> bool {
    let Some(until) = &binding.until else {
        return true;
    };
    chrono::DateTime::parse_from_rfc3339(until)
        .map(|until| until > chrono::Utc::now())
        .unwrap_or(false)
}

fn seed_turns_from_request(
    _conn: &Connection,
    version: &Version,
    fields: &Map<String, Value>,
) -> Result<Vec<String>> {
    let turns = fields
        .get("turns")
        .or_else(|| fields.get("seed_turns"))
        .or_else(|| fields.get("indices"))
        .and_then(Value::as_array);
    let Some(turns) = turns else {
        return Ok(version.turns.clone());
    };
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

/// Compute resume/replay continuation semantics without launching anything.
pub fn plan_continue(conn: &Connection, fields: &Map<String, Value>) -> Result<ContinuePlan> {
    let (_, cwd) = validate_execution_target(fields)?;
    let (thread_id, _, _) = ops::resolve_thread_selector_public(fields)?;
    let thread = store::get_thread(conn, &thread_id)?;
    ensure!(!thread.deleted, "thread `{thread_id}` is deleted");
    let version = store::read_version(conn, &thread.head_version)?;
    let requested_provider = optional_str(fields, "provider")?;
    let requested_transport = optional_str(fields, "transport")?
        .map(|value| BindingTransport::parse(&value))
        .transpose()?;
    let requested_capabilities = optional_str_vec(fields, "capabilities")?;

    if let Some(binding) = &thread.binding {
        if let Some(provider) = &requested_provider {
            if provider != &binding.provider {
                return replay_plan(
                    conn,
                    &thread,
                    &version,
                    fields,
                    provider.clone(),
                    requested_transport.unwrap_or(binding.transport),
                    requested_capabilities.unwrap_or_else(|| binding.capabilities.clone()),
                    "provider_changed",
                );
            }
        }
        let lease_ok = lease_active(binding);
        let resume_capable = binding.capabilities.is_empty()
            || binding
                .capabilities
                .iter()
                .any(|capability| capability == "resume");
        if lease_ok && binding.bound_version == thread.head_version && resume_capable {
            return Ok(ContinuePlan {
                thread_id: thread.id.clone(),
                head_version: thread.head_version.clone(),
                mode: ContinueMode::Resume,
                provider: binding.provider.clone(),
                session_id: Some(binding.session_id.clone()),
                cwd,
                transport: binding.transport,
                capabilities: requested_capabilities
                    .unwrap_or_else(|| binding.capabilities.clone()),
                seed_turn_ids: Vec::new(),
                seed_text: String::new(),
                reason: String::new(),
            });
        }
        let reason = if !lease_ok {
            "lease_expired"
        } else if binding.bound_version != thread.head_version {
            "head_diverged"
        } else {
            "resume_unsupported"
        };
        return replay_plan(
            conn,
            &thread,
            &version,
            fields,
            requested_provider.unwrap_or_else(|| binding.provider.clone()),
            requested_transport.unwrap_or(binding.transport),
            requested_capabilities.unwrap_or_else(|| vec!["replay".to_string()]),
            reason,
        );
    }
    let provider = match requested_provider {
        Some(provider) => Some(provider),
        None => version_provider(conn, &version)?,
    };
    let provider = provider.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            "continuing an unbound thread requires an explicit `provider`",
        )
    })?;
    replay_plan(
        conn,
        &thread,
        &version,
        fields,
        provider,
        requested_transport.unwrap_or(BindingTransport::Acp),
        requested_capabilities.unwrap_or_else(|| vec!["replay".to_string()]),
        if thread.binding.is_some() {
            "head_diverged"
        } else {
            "unbound"
        },
    )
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

#[allow(clippy::too_many_arguments)]
fn replay_plan(
    conn: &Connection,
    thread: &Thread,
    version: &Version,
    fields: &Map<String, Value>,
    provider: String,
    transport: BindingTransport,
    capabilities: Vec<String>,
    reason: &str,
) -> Result<ContinuePlan> {
    let seed_turn_ids = seed_turns_from_request(conn, version, fields)?;
    let mut texts = Vec::new();
    for turn_id in &seed_turn_ids {
        let text = render_turn_text(conn, turn_id)?;
        if !text.is_empty() {
            texts.push(text);
        }
    }
    let (_, cwd) = validate_execution_target(fields)?;
    Ok(ContinuePlan {
        thread_id: thread.id.clone(),
        head_version: thread.head_version.clone(),
        mode: ContinueMode::Replay,
        provider,
        session_id: None,
        cwd,
        transport,
        capabilities,
        seed_turn_ids,
        seed_text: texts.join("\n\n"),
        reason: reason.to_string(),
    })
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

fn turns_from_events_for_binding(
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

fn binding_from_fields(
    fields: &Map<String, Value>,
    provider: String,
    session_id: String,
    cwd: String,
    bound_version: String,
) -> Result<Binding> {
    let transport = match optional_str(fields, "transport")? {
        Some(value) => BindingTransport::parse(&value)?,
        None => BindingTransport::Acp,
    };
    let capabilities = optional_str_vec(fields, "capabilities")?.unwrap_or_default();
    let lease_holder = optional_str(fields, "lease_holder")?;
    let until = optional_str(fields, "until")?.or(optional_str(fields, "lease_until")?);
    if let Some(until) = &until {
        let parsed = chrono::DateTime::parse_from_rfc3339(until)
            .with_context(|| format!("invalid lease expiry `{until}`"))?;
        ensure!(
            parsed > chrono::Utc::now(),
            "lease expiry must be in the future"
        );
    }
    Ok(Binding {
        provider,
        session_id,
        cwd,
        transport,
        capabilities,
        lease_holder,
        until,
        bound_version,
    })
}

/// Bind a Thread to a live ACP/native session, enforcing lease exclusivity.
pub fn bind(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    store::init(conn)?;
    let (thread_id, _, _) = ops::resolve_thread_selector_public(fields)?;
    let provider = required_str(fields, "provider")?;
    let session_id = required_str(fields, "session_id")?;
    let cwd = required_str(fields, "cwd")?;
    ensure!(
        Path::new(&cwd).is_absolute(),
        "binding `cwd` must be an absolute path"
    );
    let expected = optional_str(fields, "expected")?;
    let replace = optional_bool(fields, "replace", false)?;
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!(
                    "thread `{thread_id}` expected head `{expected}` but current head is `{}`",
                    thread.head_version
                ),
                Some(thread.head_version.clone()),
            ));
        }
    }
    let requested_holder = optional_str(fields, "lease_holder")?;
    if let Some(existing) = store::get_binding(&tx, &thread_id)? {
        let same_session = existing.provider == provider && existing.session_id == session_id;
        if !same_session && !replace {
            return Err(error(
                ThreadErrorCode::BindingConflict,
                format!(
                    "thread `{thread_id}` is already bound to {}/{}; fork or replace the binding explicitly",
                    existing.provider, existing.session_id
                ),
            ));
        }
        if lease_active(&existing) {
            if let Some(existing_holder) = &existing.lease_holder {
                if requested_holder.as_deref() != Some(existing_holder.as_str()) {
                    return Err(error(
                        ThreadErrorCode::LeaseConflict,
                        format!(
                            "thread `{thread_id}` binding lease is held by `{existing_holder}`"
                        ),
                    ));
                }
            }
        }
    }
    let binding = binding_from_fields(
        fields,
        provider,
        session_id,
        cwd,
        thread.head_version.clone(),
    )?;
    store::put_binding(&tx, &thread_id, &binding)?;
    tx.commit().context("commit bind")?;
    Ok(json!({"thread": store::get_thread(conn, &thread_id)?, "binding": binding}))
}

pub fn unbind(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, _, _) = ops::resolve_thread_selector_public(fields)?;
    let thread = store::get_thread(conn, &thread_id)?;
    if let Some(expected) = optional_str(fields, "expected")? {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!(
                    "thread `{thread_id}` expected head `{expected}` but current head is `{}`",
                    thread.head_version
                ),
                Some(thread.head_version.clone()),
            ));
        }
    }
    if let Some(binding) = store::get_binding(conn, &thread_id)? {
        if lease_active(&binding) {
            if let Some(holder) = &binding.lease_holder {
                let requested = optional_str(fields, "lease_holder")?;
                let force = optional_bool(fields, "force", false)?;
                if !force && requested.as_deref() != Some(holder.as_str()) {
                    return Err(error(
                        ThreadErrorCode::LeaseConflict,
                        format!("thread `{thread_id}` binding lease is held by `{holder}`"),
                    ));
                }
            }
        }
    }
    store::clear_binding(conn, &thread_id)?;
    Ok(json!({"thread": store::get_thread(conn, &thread_id)?, "binding": null}))
}

/// Create a live Thread: `session/new` through an ACP driver, optional initial
/// prompt/update Turn, initial Version and a bound live session.
pub fn create_live_with_driver(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
) -> Result<Value> {
    create_live_with_driver_and_updates(conn, fields, driver, &mut |_| Ok(()))
}

/// Like [`create_live_with_driver`], forwarding each ACP notification to
/// `on_update` while the prompt is still running.
pub fn create_live_with_driver_streaming(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    create_live_with_driver_and_updates(conn, fields, driver, on_update)
}

fn create_live_with_driver_and_updates(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    store::init(conn)?;
    let (_, cwd) = validate_execution_target(fields)?;
    let provider = required_str(fields, "provider")?;
    let prompt = optional_str(fields, "prompt")?
        .or(optional_str(fields, "text")?)
        .unwrap_or_default();
    let transport = match optional_str(fields, "transport")? {
        Some(value) => BindingTransport::parse(&value)?,
        None => BindingTransport::Acp,
    };
    ensure!(
        transport == BindingTransport::Acp,
        "live create through this runtime requires the acp transport"
    );
    driver.initialize().context("ACP initialize failed")?;
    let session_id = driver.new_session(&cwd).context("ACP session/new failed")?;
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
        turns_from_events_for_binding(conn, &provider, &session_id, events)?
    };
    let title = optional_str(fields, "title")?
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| {
            if prompt.trim().is_empty() {
                format!("{provider} thread")
            } else {
                prompt.trim().chars().take(80).collect()
            }
        });
    let tx = conn.unchecked_transaction()?;
    let (thread, version) = ops::create_thread_with_turns_in_tx(
        &tx,
        fields,
        title,
        &turns,
        Some(cwd.as_str()),
        "live thread",
    )?;
    let binding = binding_from_fields(fields, provider, session_id, cwd, version.id.clone())?;
    store::put_binding(&tx, &thread.id, &binding)?;
    tx.commit().context("commit live thread")?;
    let thread = store::get_thread(conn, &thread.id)?;
    Ok(json!({
        "thread": thread,
        "version": version,
        "binding": binding,
        "session_id": binding.session_id,
        "mode": "created",
        "updates": updates.len(),
    }))
}

/// Execute continue/resume/replay through an ACP driver and append the
/// resulting Turn through the same CAS/Version path as every other append.
pub fn continue_with_driver(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
) -> Result<Value> {
    continue_with_driver_and_updates(conn, fields, driver, &mut |_| Ok(()))
}

/// Like [`continue_with_driver`], forwarding each ACP notification to
/// `on_update` while the resumed or replayed prompt is still running.
pub fn continue_with_driver_streaming(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    continue_with_driver_and_updates(conn, fields, driver, on_update)
}

fn continue_with_driver_and_updates(
    conn: &Connection,
    fields: &Map<String, Value>,
    driver: &mut dyn AcpDriver,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    store::init(conn)?;
    let plan = plan_continue(conn, fields)?;
    let prompt = optional_str(fields, "prompt")?.unwrap_or_default();
    ensure!(
        !prompt.trim().is_empty() || plan.mode == ContinueMode::Replay,
        "continue requires a non-empty `prompt`"
    );
    driver.initialize().context("ACP initialize failed")?;
    let (session_id, recorded_prompt, updates) = match plan.mode {
        ContinueMode::Resume => {
            let session_id = plan
                .session_id
                .clone()
                .context("resume plan is missing bound session id")?;
            driver
                .load_session(&session_id, &plan.cwd)
                .context("ACP session/load failed")?;
            let updates = driver
                .prompt_streaming(&session_id, &prompt, on_update)
                .context("ACP session/prompt failed")?;
            (session_id, prompt.clone(), updates)
        }
        ContinueMode::Replay => {
            let new_session = driver
                .new_session(&plan.cwd)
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
            (new_session, prompt.clone(), updates)
        }
    };
    let events = events_from_acp(&recorded_prompt, &updates);
    let turns = turns_from_events_for_binding(conn, &plan.provider, &session_id, events)?;
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &plan.thread_id)?;
    if thread.head_version != plan.head_version {
        return Err(error_with_head(
            ThreadErrorCode::HeadConflict,
            format!(
                "thread `{}` head changed during continuation; expected `{}` but current head is `{}`",
                plan.thread_id, plan.head_version, thread.head_version
            ),
            Some(thread.head_version.clone()),
        ));
    }
    let keep_binding = plan.mode == ContinueMode::Resume;
    let (updated, version) = ops::append_turns_in_tx(
        &tx,
        &thread,
        Some(&plan.head_version),
        &turns,
        VersionRelation::Append,
        if keep_binding {
            "acp resume append"
        } else {
            "acp replay append"
        },
        keep_binding,
    )?;
    let mut binding = binding_from_fields(
        fields,
        plan.provider.clone(),
        session_id.clone(),
        plan.cwd.clone(),
        version.id.clone(),
    )?;
    binding.transport = plan.transport;
    if binding.capabilities.is_empty() {
        binding.capabilities = plan.capabilities.clone();
    }
    store::put_binding(&tx, &updated.id, &binding)?;
    tx.commit().context("commit continuation")?;
    let thread = store::get_thread(conn, &updated.id)?;
    Ok(json!({
        "mode": plan.mode,
        "reason": plan.reason,
        "thread": thread,
        "version": version,
        "session_id": session_id,
        "previous_session_id": plan.session_id,
        "binding": binding,
        "turn_ids": version.turns,
        "updates": updates.len(),
        "seed_turn_ids": plan.seed_turn_ids,
    }))
}

pub fn continue_plan_json(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let plan = plan_continue(conn, fields)?;
    Ok(json!({
        "plan": plan,
        "mode": plan.mode,
        "reason": plan.reason,
    }))
}
