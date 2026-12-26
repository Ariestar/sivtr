//! Replay a stored session into a fresh ACP agent session.

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::Value;
use std::path::Path;

use super::session_store::ingest;
use crate::session::{Session, SessionBody, SessionEvent, SessionId};

/// Replay `source` as context for a new agent session.
///
/// The source session is never modified. The target gets its own event log;
/// this returns the canonical archive id, while the id the agent issued is
/// kept as the target's native link (resume with the canonical id works).
///
/// # Errors
///
/// Returns an error when the agent cannot start or the target event log cannot
/// be persisted.
pub fn replay_into_agent(
    conn: &Connection,
    source: &Session,
    argv: &[String],
    cwd: &Path,
) -> Result<SessionId> {
    let prompt = format!(
        "Continue the work from this prior session. Do not repeat it; use it as context.\n\n{}",
        render_context(source)
    );
    let turn = crate::acp::run(argv, cwd, &prompt)?;
    let target_id = SessionId::new(turn.session_id.clone())
        .context("ACP target returned an invalid session id")?;
    let mut target = Session::from_events(
        target_id.clone(),
        "acp",
        turn.updates.iter().map(event_from_update).collect(),
    );
    target.cwd = Some(cwd.display().to_string());
    let child = ingest(conn, &target, None, crate::archive::SessionOrigin::Import)?;
    super::session_crud::set_lineage(conn, &child, &source.id, "resume")?;
    Ok(child)
}

/// Flatten a session into a compact context block.
pub(crate) fn render_context(session: &Session) -> String {
    let mut lines = Vec::new();
    if let Some(title) = &session.title {
        lines.push(format!("# {title}"));
    }
    match &session.body {
        SessionBody::Events { events } => {
            for event in events {
                match event {
                    SessionEvent::Message { role, text, .. } => {
                        lines.push(format!("{role:?}: {text}"));
                    }
                    SessionEvent::ToolCall { name, input, .. } => {
                        lines.push(format!("tool {name}: {input}"));
                    }
                    SessionEvent::ToolUpdate { output, .. } => {
                        if let Some(output) = output {
                            lines.push(format!("tool output: {output}"));
                        }
                    }
                    SessionEvent::Plan { items } => {
                        lines.push(format!("plan: {}", items.join("; ")));
                    }
                    SessionEvent::Permission { request, decision } => {
                        lines.push(format!("permission {request}: {decision:?}"));
                    }
                    SessionEvent::Usage { .. } => {}
                    SessionEvent::Attachment {
                        media_type, bytes, ..
                    } => {
                        lines.push(format!("[image {media_type}, {bytes} bytes]"));
                    }
                    SessionEvent::Unknown { payload, .. } => {
                        lines.push(format!("event: {payload}"));
                    }
                }
            }
        }
        SessionBody::Captured { records } => {
            for record in records {
                lines.push(format!("record: {}", record.title));
            }
        }
    }
    lines.join("\n")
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
                role: crate::record::MessageRole::Assistant,
                text: text.to_string(),
                at: None,
            };
        }
    }
    SessionEvent::Unknown {
        event_kind: "acp_update".into(),
        payload: update.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;

    #[test]
    fn context_keeps_messages_and_tools() {
        let session = Session::from_events(
            SessionId::new("s1").unwrap(),
            "claude",
            vec![
                SessionEvent::Message {
                    role: MessageRole::User,
                    text: "fix it".into(),
                    at: None,
                },
                SessionEvent::ToolCall {
                    call_id: "c1".into(),
                    name: "bash".into(),
                    input: serde_json::json!({ "cmd": "ls" }),
                    status: crate::session::ToolStatus::Pending,
                },
            ],
        );
        let context = render_context(&session);
        assert!(context.contains("fix it"));
        assert!(context.contains("tool bash"));
    }

    #[test]
    fn agent_chunks_become_assistant_messages() {
        let update = serde_json::json!({
            "params": { "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "done" }
            }}
        });
        assert_eq!(
            event_from_update(&update),
            SessionEvent::Message {
                role: MessageRole::Assistant,
                text: "done".into(),
                at: None,
            }
        );
    }
}
