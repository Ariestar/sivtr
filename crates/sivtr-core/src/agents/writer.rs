//! Native session writers and their capability matrix.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::{claude, AgentProvider};
use crate::record::MessageRole;
use crate::session::{Session, SessionEvent};

/// Replacement policy for a native file write.
#[derive(Debug, Clone, Copy)]
pub enum ExportMode<'a> {
    /// The target must not exist.
    Create,
    /// Only the previously linked file may be replaced.
    Replace { allowed: Option<&'a Path> },
}

/// Writes one provider-neutral session into a provider's native store.
pub trait AgentWriter {
    fn write(&self, session: &Session, root: &Path, mode: ExportMode<'_>) -> Result<PathBuf>;
}

pub struct ClaudeWriter;
pub struct CodexWriter;
pub struct PiWriter;

impl AgentWriter for ClaudeWriter {
    fn write(&self, session: &Session, root: &Path, mode: ExportMode<'_>) -> Result<PathBuf> {
        claude::write_transcript(session, root, mode)
    }
}

impl AgentWriter for CodexWriter {
    fn write(&self, session: &Session, root: &Path, mode: ExportMode<'_>) -> Result<PathBuf> {
        let native_id: uuid::Uuid = session
            .id
            .as_str()
            .parse()
            .context("Codex writer needs a UUID session id")?;
        if native_id.get_version_num() != 7 {
            bail!("Codex writer needs a UUIDv7 session id");
        }
        let mut lines = Vec::new();
        let now = chrono::Utc::now();
        let timestamp = now.to_rfc3339();
        let turn_id = uuid::Uuid::new_v4().to_string();
        let cwd = session.cwd.clone().unwrap_or_default();
        lines.push(json!({
            "timestamp": timestamp,
            "ordinal": 0,
            "type": "session_meta",
            "payload": {
                "account_scoped": true,
                "session_id": session.id.as_str(),
                "id": session.id.as_str(),
                "timestamp": timestamp,
                "cwd": cwd,
                "runtime_workspace_roots": [cwd],
                "originator": "sivtr",
                "cli_version": "0.0.0",
                "source": "cli",
                "thread_source": "user",
                "model_provider": "openai",
                "base_instructions": { "text": "" },
                "history_mode": "legacy",
                "context_window": 200000,
            },
        }));
        lines.push(json!({
            "timestamp": timestamp,
            "ordinal": 1,
            "type": "event_msg",
            "payload": {
                "type": "thread_settings_applied",
                "thread_id": session.id.as_str(),
                "thread_settings": {
                    "model": "gpt-5",
                    "model_provider_id": "openai",
                    "approval_policy": { "granular": {} },
                    "approvals_reviewer": "user",
                    "permission_profile": { "type": "disabled" },
                    "cwd": cwd,
                    "runtime_workspace_roots": [cwd],
                    "reasoning_summary": "auto",
                    "collaboration_mode": { "mode": "default", "settings": { "model": "gpt-5" } },
                },
            },
        }));
        lines.push(json!({
            "timestamp": timestamp,
            "ordinal": 2,
            "type": "event_msg",
            "payload": {
                "type": "task_started",
                "turn_attribution": {
                    "turn_id": turn_id,
                    "turn_trigger": null,
                    "parent_turn_id": null,
                    "initiating_agent_path": null,
                    "root_turn_id": turn_id,
                },
                "turn_id": turn_id,
                "root_turn_id": turn_id,
                "started_at": now.timestamp(),
                "model_context_window": 200000,
                "collaboration_mode_kind": "default",
            },
        }));
        lines.push(json!({
            "timestamp": timestamp,
            "ordinal": 3,
            "type": "turn_context",
            "payload": {
                "turn_id": turn_id,
                "root_turn_id": turn_id,
                "disabled_plugin_ids": [],
                "cwd": cwd,
                "approval_policy": { "granular": {} },
                "approvals_reviewer": "user",
                "permission_profile": { "type": "disabled" },
                "model": "gpt-5",
                "multi_agent_version": "v2",
                "realtime_active": false,
                "summary": "none",
                "sandbox_policy": { "type": "danger-full-access" },
            },
        }));
        for (ordinal, event) in session.events.iter().enumerate() {
            let ordinal = ordinal + 4;
            lines.push(match event {
                SessionEvent::Message { role, text, at } => json!({
                    "timestamp": at,
                    "ordinal": ordinal,
                    "type": "response_item",
                    "payload": {
                        "type": "message",
                        "id": format!("msg-{ordinal}"),
                        "role": match role {
                            MessageRole::User => "user",
                            _ => "assistant",
                        },
                        "content": [{
                            "type": if *role == MessageRole::User { "input_text" } else { "output_text" },
                            "text": text,
                        }],
                    },
                }),
                SessionEvent::ToolCall {
                    call_id,
                    name,
                    input,
                    ..
                } => json!({
                    "ordinal": ordinal,
                    "type": "response_item",
                    "payload": {
                        "type": "function_call",
                        "id": format!("call-{ordinal}"),
                        "call_id": call_id,
                        "name": name,
                        "arguments": input.to_string(),
                    },
                }),
                SessionEvent::ToolUpdate {
                    call_id, output, ..
                } => json!({
                    "ordinal": ordinal,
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
        let last_agent_message = session
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                SessionEvent::Message {
                    role: MessageRole::Assistant,
                    text,
                    ..
                } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        lines.push(json!({
            "timestamp": timestamp,
            "ordinal": session.events.len() + 4,
            "type": "event_msg",
            "payload": {
                "type": "task_complete",
                "root_turn_id": turn_id,
                "turn_id": turn_id,
                "last_agent_message": last_agent_message,
                "started_at": now.timestamp(),
                "completed_at": now.timestamp(),
                "duration_ms": 0,
            },
        }));
        let day = chrono::Utc::now().format("%Y/%m/%d").to_string();
        let directory = root.join(day);
        let filename = format!(
            "rollout-{}-{}.jsonl",
            chrono::Utc::now().format("%Y-%m-%dT%H-%M-%S"),
            session.id
        );
        write_atomic(&directory, &filename, &lines, mode)
    }
}

impl AgentWriter for PiWriter {
    fn write(&self, session: &Session, root: &Path, mode: ExportMode<'_>) -> Result<PathBuf> {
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
        write_atomic(root, &format!("{}.jsonl", session.id), &lines, mode)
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

fn write_atomic(
    directory: &Path,
    filename: &str,
    lines: &[Value],
    mode: ExportMode<'_>,
) -> Result<PathBuf> {
    let encoded = lines
        .iter()
        .map(serde_json::to_string)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    write_text_atomic(directory, filename, &encoded, mode)
}

pub(crate) fn write_text_atomic(
    directory: &Path,
    filename: &str,
    lines: &[String],
    mode: ExportMode<'_>,
) -> Result<PathBuf> {
    fs::create_dir_all(directory)
        .with_context(|| format!("failed to create {}", directory.display()))?;
    let target = directory.join(filename);
    let allowed = match mode {
        ExportMode::Create => false,
        ExportMode::Replace { allowed } => allowed == Some(target.as_path()),
    };
    if target.exists() && !allowed {
        bail!("refusing to overwrite {}", target.display());
    }
    let temporary = target.with_extension(format!("jsonl.tmp-{}", uuid::Uuid::new_v4()));
    {
        let mut file = fs::File::create(&temporary)?;
        for line in lines {
            writeln!(file, "{line}")?;
        }
        file.sync_all()?;
    }
    replace_file(&temporary, &target)?;
    Ok(target)
}

#[cfg(not(windows))]
fn replace_file(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).with_context(|| format!("failed to replace {}", to.display()))?;
    Ok(())
}

#[cfg(windows)]
fn replace_file(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use winapi::um::winbase::MoveFileExW;
    use winapi::um::winbase::MOVEFILE_REPLACE_EXISTING;

    let target = to.to_path_buf();
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: both paths are NUL-terminated UTF-16 buffers that outlive the call.
    let result = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_REPLACE_EXISTING) };
    if result == 0 {
        bail!("failed to replace {}", target.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionId;

    fn sample() -> Session {
        let mut session = Session::new(
            SessionId::new("01a256af-d5c0-7262-a5b5-65b2313e77aa").unwrap(),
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
        let path = CodexWriter
            .write(&sample(), dir.path(), ExportMode::Create)
            .unwrap();
        let read =
            crate::agents::session_reader::read_session(AgentProvider::Codex, &path).unwrap();
        assert!(read.events.iter().any(|event| matches!(
            event,
            SessionEvent::Message { text, .. } if text.contains("fix it")
        )));

        let pi = tempfile::tempdir().unwrap();
        let path = PiWriter
            .write(&sample(), pi.path(), ExportMode::Create)
            .unwrap();
        let read = crate::agents::session_reader::read_session(AgentProvider::Pi, &path).unwrap();
        assert!(read.events.iter().any(|event| matches!(
            event,
            SessionEvent::Message { text, .. } if text.contains("done")
        )));
    }

    #[test]
    fn replacement_only_touches_the_linked_target() {
        let dir = tempfile::tempdir().unwrap();
        let session = sample();
        let target = dir.path().join(format!("{}.jsonl", session.id));
        std::fs::write(&target, "unrelated").unwrap();
        assert!(PiWriter
            .write(&session, dir.path(), ExportMode::Replace { allowed: None })
            .is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "unrelated");
        assert!(PiWriter
            .write(&session, dir.path(), ExportMode::Create)
            .is_err());
        PiWriter
            .write(
                &session,
                dir.path(),
                ExportMode::Replace {
                    allowed: Some(&target),
                },
            )
            .unwrap();
        assert_ne!(std::fs::read_to_string(&target).unwrap(), "unrelated");
    }

    #[test]
    fn capability_matrix() {
        assert!(writer_for(AgentProvider::Claude).is_some());
        assert!(writer_for(AgentProvider::Pi).is_some());
        assert!(writer_for(AgentProvider::Codex).is_some());
        assert!(writer_for(AgentProvider::Cursor).is_none());
    }
}
