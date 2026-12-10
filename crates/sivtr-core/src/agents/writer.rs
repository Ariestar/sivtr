//! Native session writers and their capability matrix.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::{claude, AgentProvider};
use crate::record::MessageRole;
use crate::session::{Session, SessionEvent};

/// Writes one provider-neutral session into a provider's native store.
pub trait AgentWriter {
    fn write(&self, session: &Session, root: &Path) -> Result<PathBuf>;
}

pub struct ClaudeWriter;
pub struct CodexWriter;
pub struct PiWriter;

impl AgentWriter for ClaudeWriter {
    fn write(&self, session: &Session, root: &Path) -> Result<PathBuf> {
        claude::write_transcript(session, root)
    }
}

impl AgentWriter for CodexWriter {
    fn write(&self, session: &Session, root: &Path) -> Result<PathBuf> {
        let mut lines = Vec::new();
        lines.push(json!({
            "timestamp": chrono::Utc::now().to_rfc3339(),
            "type": "session_meta",
            "payload": { "id": session.id.as_str(), "cwd": session.cwd },
        }));
        for event in &session.events {
            lines.push(match event {
                SessionEvent::Message { role, text, at } => json!({
                    "timestamp": at,
                    "type": "response_item",
                    "payload": {
                        "type": "message",
                        "role": match role {
                            MessageRole::User => "user",
                            MessageRole::Reasoning => "assistant",
                            _ => "assistant",
                        },
                        "content": [{ "type": "text", "text": text }],
                    },
                }),
                SessionEvent::ToolCall {
                    call_id,
                    name,
                    input,
                    ..
                } => json!({
                    "type": "response_item",
                    "payload": {
                        "type": "function_call",
                        "call_id": call_id,
                        "name": name,
                        "arguments": input.to_string(),
                    },
                }),
                SessionEvent::ToolUpdate {
                    call_id, output, ..
                } => json!({
                    "type": "response_item",
                    "payload": {
                        "type": "function_call_output",
                        "call_id": call_id,
                        "output": output.clone().unwrap_or_default(),
                    },
                }),
                _ => bail!("Codex writer cannot represent this event without losing data"),
            });
        }
        let day = chrono::Utc::now().format("%Y/%m/%d").to_string();
        let directory = root.join(day);
        let filename = format!("rollout-{}.jsonl", session.id);
        write_atomic(&directory, &filename, &lines)
    }
}

impl AgentWriter for PiWriter {
    fn write(&self, session: &Session, root: &Path) -> Result<PathBuf> {
        let mut lines = vec![json!({
            "type": "session",
            "id": session.id.as_str(),
            "cwd": session.cwd,
            "timestamp": chrono::Utc::now().to_rfc3339(),
        })];
        for event in &session.events {
            lines.push(match event {
                SessionEvent::Message { role, text, at } => json!({
                    "type": "message",
                    "timestamp": at,
                    "message": {
                        "role": match role {
                            MessageRole::User => "user",
                            MessageRole::Assistant => "assistant",
                            _ => "assistant",
                        },
                        "content": [{ "type": "text", "text": text }],
                    },
                }),
                SessionEvent::ToolCall {
                    call_id,
                    name,
                    input,
                    ..
                } => json!({
                    "type": "message",
                    "message": {
                        "role": "assistant",
                        "content": [{
                            "type": "toolCall",
                            "id": call_id,
                            "name": name,
                            "arguments": input,
                        }],
                    },
                }),
                SessionEvent::ToolUpdate {
                    call_id, output, ..
                } => json!({
                    "type": "message",
                    "message": {
                        "role": "toolResult",
                        "toolCallId": call_id,
                        "content": [{ "type": "text", "text": output.clone().unwrap_or_default() }],
                    },
                }),
                _ => bail!("Pi writer cannot represent this event without losing data"),
            });
        }
        write_atomic(root, &format!("{}.jsonl", session.id), &lines)
    }
}

/// Resolve a native writer. `None` means the provider is read-only.
pub fn writer_for(provider: AgentProvider) -> Option<Box<dyn AgentWriter>> {
    if provider == AgentProvider::Claude {
        Some(Box::new(ClaudeWriter))
    } else if provider == AgentProvider::Codex {
        Some(Box::new(CodexWriter))
    } else if provider == AgentProvider::Pi {
        Some(Box::new(PiWriter))
    } else {
        None
    }
}

fn write_atomic(directory: &Path, filename: &str, lines: &[Value]) -> Result<PathBuf> {
    fs::create_dir_all(directory)
        .with_context(|| format!("failed to create {}", directory.display()))?;
    let target = directory.join(filename);
    if target.exists() {
        bail!("refusing to overwrite {}", target.display());
    }
    let temporary = target.with_extension("jsonl.tmp");
    let mut file = fs::File::create(&temporary)?;
    for line in lines {
        writeln!(file, "{}", serde_json::to_string(line)?)?;
    }
    file.sync_all()?;
    fs::rename(&temporary, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionId;

    fn sample() -> Session {
        let mut session = Session::new(
            SessionId::new("writer-sample").unwrap(),
            "codex",
            vec![
                SessionEvent::Message {
                    role: MessageRole::User,
                    text: "fix it".into(),
                    at: None,
                },
                SessionEvent::Message {
                    role: MessageRole::Assistant,
                    text: "done".into(),
                    at: None,
                },
            ],
        );
        session.cwd = Some("/repo".into());
        session
    }

    #[test]
    fn codex_and_pi_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = CodexWriter.write(&sample(), dir.path()).unwrap();
        let read =
            crate::agents::session_reader::read_session(AgentProvider::Codex, &path).unwrap();
        assert!(read.events.iter().any(|event| matches!(
            event,
            SessionEvent::Message { text, .. } if text.contains("fix it")
        )));

        let pi = tempfile::tempdir().unwrap();
        let path = PiWriter.write(&sample(), pi.path()).unwrap();
        let read = crate::agents::session_reader::read_session(AgentProvider::Pi, &path).unwrap();
        assert!(read.events.iter().any(|event| matches!(
            event,
            SessionEvent::Message { text, .. } if text.contains("done")
        )));
    }

    #[test]
    fn capability_matrix() {
        assert!(writer_for(AgentProvider::Claude).is_some());
        assert!(writer_for(AgentProvider::Codex).is_some());
        assert!(writer_for(AgentProvider::Pi).is_some());
        assert!(writer_for(AgentProvider::Cursor).is_none());
    }
}
