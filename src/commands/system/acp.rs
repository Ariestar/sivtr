//! `sivtr acp proxy`: sit between an ACP client and agent, forwarding JSON-RPC
//! and recording every `session/update` into the generic ACP store.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::cli::{AcpAction, AcpCommand};

#[derive(Default)]
struct ProxyState {
    cwd: Option<String>,
    titles: HashMap<String, String>,
    pending_cwd: HashMap<String, String>,
}

pub fn execute(command: AcpCommand) -> Result<()> {
    match command.action {
        AcpAction::Proxy { command } => proxy(&command),
    }
}

fn proxy(argv: &[String]) -> Result<()> {
    let Some(program) = argv.first() else {
        bail!("acp proxy requires an agent command");
    };
    let mut child = Command::new(program)
        .args(&argv[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| format!("failed to start ACP agent `{program}`"))?;
    let mut child_stdin = child.stdin.take().context("agent stdin is unavailable")?;
    let child_stdout = child.stdout.take().context("agent stdout is unavailable")?;
    let state = Arc::new(Mutex::new(ProxyState::default()));

    let input_state = state.clone();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else {
                break;
            };
            if let Ok(value) = serde_json::from_str::<Value>(&line) {
                observe_client_message(&input_state, &value);
            }
            if child_stdin.write_all(line.as_bytes()).is_err() {
                break;
            }
            if child_stdin.write_all(b"\n").is_err() || child_stdin.flush().is_err() {
                break;
            }
        }
    });

    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in BufReader::new(child_stdout).lines() {
        let line = match line {
            Ok(line) => line,
            Err(error) => {
                crate::output::warning(format!("acp proxy read failed: {error}"));
                break;
            }
        };
        if writeln!(out, "{line}").is_err() || out.flush().is_err() {
            break;
        }
        if let Ok(value) = serde_json::from_str::<Value>(&line) {
            observe_agent_message(&state, &line, &value);
        }
    }

    let status = child.wait().context("failed to wait for the ACP agent")?;
    std::process::exit(status.code().unwrap_or(0));
}

fn observe_client_message(state: &Arc<Mutex<ProxyState>>, value: &Value) {
    let Some(method) = value.get("method").and_then(Value::as_str) else {
        return;
    };
    let Some(params) = value.get("params") else {
        return;
    };
    let Ok(mut state) = state.lock() else {
        return;
    };
    match method {
        "session/new" => {
            if let Some(cwd) = params.get("cwd").and_then(Value::as_str) {
                state.cwd = Some(cwd.to_string());
                if let Some(id) = value.get("id") {
                    state.pending_cwd.insert(id.to_string(), cwd.to_string());
                }
            }
        }
        "session/load" => {
            if let Some(cwd) = params.get("cwd").and_then(Value::as_str) {
                state.cwd = Some(cwd.to_string());
            }
        }
        "session/prompt" => {
            if let Some(session_id) = params.get("sessionId").and_then(Value::as_str) {
                if let Some(title) = prompt_title(params) {
                    state.titles.insert(session_id.to_string(), title);
                }
            }
        }
        _ => {}
    }
}

fn observe_agent_message(state: &Arc<Mutex<ProxyState>>, line: &str, value: &Value) {
    let session_id = value
        .get("params")
        .and_then(|params| params.get("sessionId"))
        .and_then(Value::as_str);
    if let Some(session_id) = session_id {
        let (cwd, title) = {
            let state = state.lock().ok();
            let cwd = state.as_ref().and_then(|state| state.cwd.clone());
            let title = state
                .as_ref()
                .and_then(|state| state.titles.get(session_id).cloned());
            (cwd, title)
        };
        let title = title.or_else(|| {
            value
                .get("params")
                .and_then(|params| params.get("update"))
                .and_then(update_title)
        });
        if let Some(title) = title.as_deref() {
            let _ = sivtr_core::agents::acp::write_summary(session_id, Some(title), cwd.as_deref());
        }
        if let Err(error) = sivtr_core::agents::acp::record_update(
            session_id,
            line,
            cwd.as_deref(),
            title.as_deref(),
        ) {
            crate::output::warning(format!("acp proxy could not record update: {error:#}"));
        }
        return;
    }

    // A `session/new` response carries the id; pair it with the request cwd.
    let Some(result) = value.get("result") else {
        return;
    };
    let Some(new_session) = result.get("sessionId").and_then(Value::as_str) else {
        return;
    };
    let Ok(mut state) = state.lock() else {
        return;
    };
    let cwd = value
        .get("id")
        .and_then(|id| state.pending_cwd.remove(&id.to_string()))
        .or_else(|| state.cwd.clone());
    if cwd.is_some() {
        let _ = sivtr_core::agents::acp::write_summary(new_session, None, cwd.as_deref());
    }
}

fn prompt_title(params: &Value) -> Option<String> {
    let prompt = params.get("prompt")?;
    let text = match prompt {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| {
                item.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("content").and_then(Value::as_str))
            })
            .collect::<Vec<_>>()
            .join(" "),
        Value::String(text) => text.clone(),
        _ => return None,
    };
    title_from_text(&text)
}

fn update_title(update: &Value) -> Option<String> {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("user_message_chunk") {
        return None;
    }
    let text = update
        .get("content")
        .map(sivtr_core::agents::extract_content_text)
        .unwrap_or_default();
    title_from_text(&text)
}

fn title_from_text(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut title: String = text.chars().take(80).collect();
    if text.chars().count() > 80 {
        title.push('…');
    }
    Some(title.replace('\n', " "))
}
