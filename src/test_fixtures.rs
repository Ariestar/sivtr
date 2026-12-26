//! Shared in-memory record fixtures for tests that build WorkRecords.
//! `pub` so sibling module trees (commands, tui) can reach it in tests.

use std::sync::{Mutex, MutexGuard};

use sivtr_core::record::{
    MessageRole, WorkActionStatus, WorkActor, WorkContent, WorkContentBlock, WorkPart,
    WorkPartBody, WorkRecord, WorkRef, WorkSessionRef, WorkTarget, WorkTime, RECORD_SCHEMA_VERSION,
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Restore environment variables when the test ends, including on panic.
pub struct EnvGuard {
    previous: Vec<(&'static str, Option<std::ffi::OsString>)>,
    _lock: MutexGuard<'static, ()>,
}

impl EnvGuard {
    pub fn capture(keys: &[&'static str]) -> Self {
        let lock = ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self {
            previous: keys
                .iter()
                .map(|&key| (key, std::env::var_os(key)))
                .collect(),
            _lock: lock,
        }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, previous) in &self.previous {
            match previous {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

/// A message part of the given role — the shape every record test speaks in.
pub fn message_part(seq: usize, role: MessageRole, content: &str) -> WorkPart {
    WorkPart {
        seq,
        occurred_at: None,
        body: WorkPartBody::Message {
            role,
            label: None,
            content: WorkContent::Text {
                content: content.to_string(),
                ansi: None,
            },
        },
    }
}

/// An agent shell action: command input, optional output text.
pub fn shell_action_part(seq: usize, command: &str, output: Option<&str>) -> WorkPart {
    WorkPart {
        seq,
        occurred_at: None,
        body: WorkPartBody::Action {
            id: format!("shell-{seq}"),
            actor: WorkActor::Agent,
            target: WorkTarget::Shell,
            title: None,
            input: Some(WorkContent::Text {
                content: command.to_string(),
                ansi: None,
            }),
            output: output
                .map(|text| {
                    vec![WorkContentBlock {
                        content: WorkContent::Text {
                            content: text.to_string(),
                            ansi: None,
                        },
                        start_line: None,
                    }]
                })
                .unwrap_or_default(),
            status: WorkActionStatus::Completed,
            exit_code: None,
        },
    }
}

/// One agent tool action carrying input and result — the shape the core
/// reducer builds once a call's result event arrives.
pub fn tool_action_part(
    seq: usize,
    id: &str,
    tool: Option<&str>,
    input: Option<serde_json::Value>,
    output: Option<serde_json::Value>,
) -> WorkPart {
    let has_output = output.is_some();
    WorkPart {
        seq,
        occurred_at: None,
        body: WorkPartBody::Action {
            id: id.to_string(),
            actor: WorkActor::Agent,
            target: WorkTarget::Tool {
                name: tool.map(str::to_string),
            },
            title: None,
            input: input.map(WorkContent::Json),
            output: output
                .map(|value| {
                    vec![WorkContentBlock {
                        content: WorkContent::Json(value),
                        start_line: None,
                    }]
                })
                .unwrap_or_default(),
            status: if has_output {
                WorkActionStatus::Completed
            } else {
                WorkActionStatus::InProgress
            },
            exit_code: None,
        },
    }
}

/// A chat-turn record whose parts the caller builds.
pub fn chat_record(index: usize, parts: Vec<WorkPart>) -> WorkRecord {
    WorkRecord {
        schema_version: RECORD_SCHEMA_VERSION,
        work_ref: WorkRef::agent(sivtr_core::agents::AgentProvider::Codex, "test", index),
        session: WorkSessionRef {
            canonical_id: None,
            path: None,
            provider: None,
        },
        cwd: None,
        time: WorkTime::default(),
        status: None,
        title: "title".to_string(),
        parts,
    }
}
