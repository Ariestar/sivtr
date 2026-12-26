//! Provider-neutral, read-only session access.
//!
//! This is the read side of the agent boundary: callers ask a provider for a
//! [`Session`] and never branch on native-on-disk formats.

use anyhow::{Context, Result};
use serde_json::json;
use std::path::Path;

use crate::session::{Session, SessionEvent, SessionId, ToolStatus};

use super::{registry, AgentBlock, AgentBlockKind, AgentProvider, AgentSession};

/// Resolve one provider transcript to a [`Session`].
///
/// # Errors
///
/// Returns an error when the provider has no decoder, the file cannot be read,
/// or the transcript has no usable session identity.
pub fn read_session(provider: AgentProvider, path: &Path) -> Result<Session> {
    let native = registry::parse(&provider, path)
        .with_context(|| format!("failed to read {} session", provider.command_name()))?;
    from_agent_session(provider, native)
}

/// Convert an already-parsed provider session without reading the file again.
pub fn session_from_agent(provider: AgentProvider, native: AgentSession) -> Result<Session> {
    from_agent_session(provider, native)
}

fn from_agent_session(provider: AgentProvider, native: AgentSession) -> Result<Session> {
    let id = native
        .id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .or_else(|| {
            native
                .path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .filter(|value| !value.is_empty())
        })
        .with_context(|| format!("{} session has no id", provider.command_name()))?;
    let mut attachments = std::collections::BTreeMap::new();
    let events = native
        .blocks
        .iter()
        .map(|block| event_from_block(block, &mut attachments))
        .collect();
    let mut session = Session::from_events(SessionId::new(id)?, provider.command_name(), events);
    session.attachments = attachments;
    session.cwd = native.cwd;
    session.title = native.title;
    session.source_path = Some(native.path.display().to_string());
    Ok(session)
}

/// Hard limit for one attachment. Larger payloads are skipped with a
/// warning instead of failing or bloating the archive.
const MAX_ATTACHMENT_BYTES: usize = 16 * 1024 * 1024;

/// Decode and size-check one base64 attachment payload.
fn decode_attachment(data: &str, max: usize) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.as_bytes())
        .ok()?;
    (bytes.len() <= max).then_some(bytes)
}

fn event_from_block(
    block: &AgentBlock,
    attachments: &mut std::collections::BTreeMap<String, Vec<u8>>,
) -> SessionEvent {
    match block.kind {
        AgentBlockKind::User => SessionEvent::Message {
            role: crate::record::MessageRole::User,
            text: block.text.clone(),
            at: block.timestamp.clone(),
        },
        AgentBlockKind::Assistant => SessionEvent::Message {
            role: crate::record::MessageRole::Assistant,
            text: block.text.clone(),
            at: block.timestamp.clone(),
        },
        AgentBlockKind::Thinking => SessionEvent::Message {
            role: crate::record::MessageRole::Reasoning,
            text: block.text.clone(),
            at: block.timestamp.clone(),
        },
        AgentBlockKind::ToolCall => SessionEvent::ToolCall {
            call_id: block
                .call_id
                .clone()
                .or_else(|| block.label.clone())
                .unwrap_or_else(|| "tool".to_string()),
            name: block.label.clone().unwrap_or_else(|| "tool".to_string()),
            input: json!({ "text": block.text }),
            status: ToolStatus::Pending,
        },
        AgentBlockKind::ToolOutput => SessionEvent::ToolUpdate {
            call_id: block
                .call_id
                .clone()
                .or_else(|| block.label.clone())
                .unwrap_or_else(|| "tool".to_string()),
            status: ToolStatus::Completed,
            output: Some(block.text.clone()),
        },
        AgentBlockKind::Skill => SessionEvent::Unknown {
            event_kind: "skill".into(),
            payload: json!({ "label": block.label, "text": block.text }),
        },
        AgentBlockKind::Image => {
            let media_type = block
                .label
                .clone()
                .unwrap_or_else(|| "application/octet-stream".to_string());
            match decode_attachment(&block.text, MAX_ATTACHMENT_BYTES) {
                Some(bytes) => {
                    let hash = crate::session::attachment_hash(&bytes);
                    attachments.insert(hash.clone(), bytes.clone());
                    SessionEvent::Attachment {
                        media_type,
                        name: None,
                        at: block.timestamp.clone(),
                        hash,
                        bytes: bytes.len() as u64,
                    }
                }
                None => {
                    crate::diagnostics::warn(format!(
                        "skipped an invalid or oversized image ({media_type})"
                    ));
                    SessionEvent::Unknown {
                        event_kind: "image".into(),
                        payload: json!({ "media_type": media_type, "reason": "invalid or oversized" }),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;
    use std::path::PathBuf;

    #[test]
    fn attachments_over_the_limit_are_rejected() {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(b"hello");
        assert_eq!(
            decode_attachment(&encoded, 5).as_deref(),
            Some(b"hello".as_slice())
        );
        assert!(decode_attachment(&encoded, 4).is_none());
        assert!(decode_attachment("not base64!", 1024).is_none());
    }

    #[test]
    fn blocks_become_provider_neutral_events() {
        let native = AgentSession {
            path: PathBuf::from("/tmp/claude-session.jsonl"),
            id: Some("abc".into()),
            cwd: Some("/repo".into()),
            title: Some("title".into()),
            blocks: vec![
                AgentBlock {
                    kind: AgentBlockKind::User,
                    timestamp: None,
                    label: None,
                    call_id: None,
                    start_line: None,
                    text: "hi".into(),
                },
                AgentBlock {
                    kind: AgentBlockKind::ToolCall,
                    timestamp: None,
                    label: Some("bash".into()),
                    call_id: Some("c1".into()),
                    start_line: None,
                    text: "ls".into(),
                },
            ],
        };
        let session = from_agent_session(AgentProvider::Claude, native).unwrap();
        assert_eq!(session.id.as_str(), "abc");
        assert_eq!(
            session.body.as_events().expect("events")[0],
            SessionEvent::Message {
                role: MessageRole::User,
                text: "hi".into(),
                at: None,
            }
        );
        assert!(matches!(
            session.body.as_events().expect("events")[1],
            SessionEvent::ToolCall { ref call_id, .. } if call_id == "c1"
        ));
    }
}
