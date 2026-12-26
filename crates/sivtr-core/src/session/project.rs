//! Project a session body into the retrieval record model.

use anyhow::Result;

use crate::agents::{AgentBlock, AgentBlockKind, AgentProvider, AgentSession};
use crate::record::WorkRecord;

use super::{Session, SessionBody, SessionEvent};

/// Build retrieval records from one session's body.
///
/// A captured body projects to its stored records unchanged; a native body's
/// events are lossy by design: events without a provider block (plan, unknown)
/// are folded into assistant text so their content stays searchable without
/// inventing new record kinds. `Usage` folds to empty text: tokens are not
/// searched.
pub fn project(session: &Session) -> Result<Vec<WorkRecord>> {
    match &session.body {
        SessionBody::Captured { records } => Ok(records.clone()),
        SessionBody::Events { events } => {
            if events.is_empty() && session.provider == "terminal" {
                return Ok(Vec::new());
            }
            let provider = AgentProvider::parse(&session.provider).ok_or_else(|| {
                anyhow::anyhow!("unknown session provider `{}`", session.provider)
            })?;
            let native = AgentSession {
                path: session
                    .source_path
                    .as_deref()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_default(),
                id: Some(session.id.as_str().to_string()),
                cwd: session.cwd.clone(),
                title: session.title.clone(),
                blocks: events.iter().filter_map(block_from_event).collect(),
            };
            Ok(WorkRecord::chat_turns(provider, &native))
        }
    }
}

pub(crate) fn block_from_event(event: &SessionEvent) -> Option<AgentBlock> {
    let block = match event {
        SessionEvent::Message { role, text, at } => AgentBlock {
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
        SessionEvent::ToolCall {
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
        SessionEvent::ToolUpdate {
            call_id, output, ..
        } => AgentBlock {
            kind: AgentBlockKind::ToolOutput,
            timestamp: None,
            label: None,
            call_id: Some(call_id.clone()),
            start_line: None,
            text: output.clone().unwrap_or_default(),
        },
        SessionEvent::Plan { items } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: format!("plan: {}", items.join("\n")),
        },
        SessionEvent::Permission { request, decision } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: format!("permission {request}: {decision:?}"),
        },
        SessionEvent::Attachment {
            media_type, bytes, ..
        } => AgentBlock {
            kind: AgentBlockKind::Image,
            timestamp: None,
            label: Some(media_type.clone()),
            call_id: None,
            start_line: None,
            // The part projection turns this marker into the record text;
            // the payload never reaches the record or the search index.
            text: format!("[image {media_type}, {bytes} bytes]"),
        },
        SessionEvent::Usage { .. } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: String::new(),
        },
        SessionEvent::Unknown { payload, .. } => AgentBlock {
            kind: AgentBlockKind::Assistant,
            timestamp: None,
            label: None,
            call_id: None,
            start_line: None,
            text: payload.to_string(),
        },
    };
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;
    use crate::session::{SessionBody, SessionEvent, SessionId};

    #[test]
    fn messages_become_searchable_records() {
        let session = Session::from_events(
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
    fn attachments_project_to_a_marker_not_the_payload() {
        let session = Session::from_events(
            SessionId::new("image-session").unwrap(),
            "claude",
            vec![SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: None,
                at: None,
                hash: crate::session::attachment_hash(b"hello"),
                bytes: 5,
            }],
        );
        let records = project(&session).unwrap();
        let text = records
            .iter()
            .flat_map(|record| record.parts.iter())
            .map(|part| part.text().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("[image image/png, 5 bytes]"), "{text}");
        assert!(
            !text.contains("hello"),
            "records must not index the payload"
        );
    }

    #[test]
    fn captured_body_projects_its_records_unchanged() {
        let captured = crate::test_fixtures::terminal_record("capture", 1, "captured", "body");
        let session = Session::from_records(
            SessionId::new("s1").unwrap(),
            "terminal",
            vec![captured.clone()],
        );
        assert_eq!(project(&session).unwrap(), vec![captured]);
    }

    #[test]
    fn a_body_is_exactly_one_kind() {
        let captured = SessionBody::captured(vec![crate::test_fixtures::terminal_record(
            "capture", 1, "captured", "body",
        )]);
        assert!(captured.as_events().is_none());
        assert!(captured.as_records().is_some());

        let native = SessionBody::events(vec![SessionEvent::Message {
            role: MessageRole::User,
            text: "native".into(),
            at: None,
        }]);
        assert!(native.as_records().is_none());
        assert!(native.as_events().is_some());
    }
}
