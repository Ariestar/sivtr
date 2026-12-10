//! Project conversation events into the retrieval record model.

use crate::agents::{AgentBlock, AgentBlockKind, AgentProvider, AgentSession};
use crate::record::{WorkActionStatus, WorkPartBody, WorkRecord};

use super::{Session, SessionEvent, ToolStatus};

/// Build events from materialized records, for capture paths that do not have
/// a native transcript.
pub fn events_from_records(records: &[WorkRecord]) -> Vec<SessionEvent> {
    let mut events = Vec::new();
    for record in records {
        for part in &record.parts {
            match &part.body {
                WorkPartBody::Message { role, content, .. } => events.push(SessionEvent::Message {
                    role: *role,
                    text: content.text().into_owned(),
                    at: part.occurred_at.clone(),
                }),
                WorkPartBody::Action {
                    target,
                    input,
                    output,
                    status,
                    ..
                } => {
                    let call_id = format!("{}-{}", record.work_ref.index(), part.seq);
                    let name = target.label().unwrap_or("tool").to_string();
                    let input = input
                        .as_ref()
                        .map(|content| match content {
                            crate::record::WorkContent::Text { content, .. } => {
                                serde_json::json!({ "text": content })
                            }
                            crate::record::WorkContent::Json(value) => value.clone(),
                        })
                        .unwrap_or(serde_json::Value::Null);
                    let tool_status = match status {
                        WorkActionStatus::Completed => ToolStatus::Completed,
                        WorkActionStatus::Failed | WorkActionStatus::Cancelled => {
                            ToolStatus::Failed
                        }
                        WorkActionStatus::Pending | WorkActionStatus::InProgress => {
                            ToolStatus::Pending
                        }
                    };
                    events.push(SessionEvent::ToolCall {
                        call_id: call_id.clone(),
                        name,
                        input,
                        status: tool_status,
                    });
                    let text = output
                        .iter()
                        .map(|block| block.content.text())
                        .collect::<Vec<_>>()
                        .join("");
                    if !text.trim().is_empty() {
                        events.push(SessionEvent::ToolUpdate {
                            call_id,
                            status: ToolStatus::Completed,
                            output: Some(text),
                        });
                    }
                }
            }
        }
    }
    events
}

/// Build retrieval records from one session's event log.
///
/// The projection is lossy by design: events without a provider block (plan,
/// usage, unknown) are folded into assistant text so their content stays
/// searchable without inventing new record kinds.
pub fn project(session: &Session) -> Vec<WorkRecord> {
    let provider = AgentProvider::parse(&session.provider).unwrap_or(AgentProvider::Acp);
    let native = AgentSession {
        path: session
            .source_path
            .as_deref()
            .map(std::path::PathBuf::from)
            .unwrap_or_default(),
        id: Some(session.id.as_str().to_string()),
        cwd: session.cwd.clone(),
        title: session.title.clone(),
        blocks: session.events.iter().map(block_from_event).collect(),
    };
    WorkRecord::chat_turns(provider, &native)
}

fn block_from_event(event: &super::SessionEvent) -> AgentBlock {
    match event {
        super::SessionEvent::Message { role, text, at } => AgentBlock {
            kind: match role {
                crate::record::MessageRole::User => AgentBlockKind::User,
                crate::record::MessageRole::Reasoning => AgentBlockKind::Thinking,
                _ => AgentBlockKind::Assistant,
            },
            timestamp: at.clone(),
            label: None,
            call_id: None,
            start_line: None,
            text: text.clone(),
        },
        super::SessionEvent::ToolCall {
            call_id,
            name,
            input,
            ..
        } => AgentBlock {
            kind: AgentBlockKind::ToolCall,
            timestamp: None,
            label: Some(name.clone()),
            call_id: Some(call_id.clone()),
            start_line: None,
            text: input.to_string(),
        },
        super::SessionEvent::ToolUpdate {
            call_id, output, ..
        } => AgentBlock {
            kind: AgentBlockKind::ToolOutput,
            timestamp: None,
            label: None,
            call_id: Some(call_id.clone()),
            start_line: None,
            text: output.clone().unwrap_or_default(),
        },
        super::SessionEvent::Plan { items } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: format!("plan: {}", items.join("\n")),
        },
        super::SessionEvent::Permission { request, decision } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: format!("permission {request}: {decision:?}"),
        },
        super::SessionEvent::Usage { .. } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: String::new(),
        },
        super::SessionEvent::Unknown { payload, .. } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: payload.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;
    use crate::session::{SessionEvent, SessionId};

    #[test]
    fn messages_become_searchable_records() {
        let session = Session::new(
            SessionId::new("s1").unwrap(),
            "claude",
            vec![
                SessionEvent::Message {
                    role: MessageRole::User,
                    text: "fix the build".into(),
                    at: None,
                },
                SessionEvent::Message {
                    role: MessageRole::Assistant,
                    text: "done".into(),
                    at: None,
                },
            ],
        );
        let records = project(&session);
        assert!(!records.is_empty());
        assert!(records.iter().any(|record| record
            .parts
            .iter()
            .any(|part| part.text().contains("build"))));
    }
}
