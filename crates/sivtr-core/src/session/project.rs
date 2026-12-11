//! Project conversation events into the retrieval record model.

use anyhow::{bail, Result};

use crate::agents::{AgentBlock, AgentBlockKind, AgentProvider, AgentSession};
use crate::record::WorkRecord;

use super::{Session, SessionEvent};

/// Build events from materialized records, for capture paths that do not have
/// a native transcript.
pub fn events_from_records(records: &[WorkRecord]) -> Vec<SessionEvent> {
    records
        .iter()
        .cloned()
        .map(|record| SessionEvent::Record(Box::new(record)))
        .collect()
}

/// Build retrieval records from one session's event log.
///
/// The projection is lossy by design: events without a provider block (plan,
/// usage, unknown) are folded into assistant text so their content stays
/// searchable without inventing new record kinds.
pub fn project(session: &Session) -> Result<Vec<WorkRecord>> {
    if session.events.is_empty() && session.provider == "terminal" {
        return Ok(Vec::new());
    }
    let captured: Vec<WorkRecord> = session
        .events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::Record(record) => Some((**record).clone()),
            _ => None,
        })
        .collect();
    if !captured.is_empty() {
        if captured.len() != session.events.len() {
            bail!(
                "session `{}` mixes captured records with native events",
                session.id
            );
        }
        return Ok(captured);
    }
    let provider = AgentProvider::parse(&session.provider)
        .ok_or_else(|| anyhow::anyhow!("unknown session provider `{}`", session.provider))?;
    let native = AgentSession {
        path: session
            .source_path
            .as_deref()
            .map(std::path::PathBuf::from)
            .unwrap_or_default(),
        id: Some(session.id.as_str().to_string()),
        cwd: session.cwd.clone(),
        title: session.title.clone(),
        blocks: session.events.iter().filter_map(block_from_event).collect(),
    };
    Ok(WorkRecord::chat_turns(provider, &native))
}

fn block_from_event(event: &super::SessionEvent) -> Option<AgentBlock> {
    let block = match event {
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
        super::SessionEvent::Record(_) => return None,
    };
    Some(block)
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
        let records = project(&session).unwrap();
        assert!(!records.is_empty());
        assert!(records.iter().any(|record| record
            .parts
            .iter()
            .any(|part| part.text().contains("build"))));
    }

    #[test]
    fn mixed_captured_and_native_events_are_rejected() {
        let session = Session::new(
            SessionId::new("s1").unwrap(),
            "claude",
            vec![
                SessionEvent::Record(Box::new(crate::test_fixtures::terminal_record(
                    "capture", 1, "captured", "body",
                ))),
                SessionEvent::Message {
                    role: MessageRole::User,
                    text: "native".into(),
                    at: None,
                },
            ],
        );
        assert!(project(&session).is_err());
    }
}
