//! One block assembler shared by every decoder.

use std::path::PathBuf;

use crate::agents::events::NormalizedEvent;
use crate::agents::{AgentBlock, AgentBlockKind, AgentSession};

#[derive(Debug)]
pub struct AgentAssembler {
    session: AgentSession,
    pending: Vec<(AgentBlockKind, String, Option<String>)>,
}

impl AgentAssembler {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            session: AgentSession {
                path: path.into(),
                id: None,
                cwd: None,
                title: None,
                blocks: Vec::new(),
            },
            pending: Vec::new(),
        }
    }

    pub fn apply(&mut self, event: NormalizedEvent) {
        match event {
            NormalizedEvent::SessionMeta { id, title, cwd } => {
                if id.is_some() {
                    self.session.id = id;
                }
                if title.is_some() {
                    self.session.title = title;
                }
                if cwd.is_some() {
                    self.session.cwd = cwd;
                }
            }
            NormalizedEvent::UserText { text, timestamp } => {
                self.push_text(AgentBlockKind::User, text, timestamp)
            }
            NormalizedEvent::AssistantText { text, timestamp } => {
                self.push_text(AgentBlockKind::Assistant, text, timestamp)
            }
            NormalizedEvent::Thinking { text, timestamp } => {
                self.push_text(AgentBlockKind::Thinking, text, timestamp)
            }
            NormalizedEvent::Skill {
                text,
                label,
                timestamp,
            } => self.push_skill(label, text, timestamp),
            NormalizedEvent::TextBlock {
                kind,
                text,
                label,
                timestamp,
            } => {
                self.flush();
                let text = text.trim();
                if !text.is_empty() {
                    self.session.blocks.push(AgentBlock {
                        kind,
                        timestamp,
                        label,
                        call_id: None,
                        start_line: None,
                        text: text.to_string(),
                    });
                }
            }
            NormalizedEvent::ToolCall {
                id,
                label,
                input,
                timestamp,
            } => self.push_tool(AgentBlockKind::ToolCall, id, label, input, timestamp, None),
            NormalizedEvent::ToolResult {
                id,
                label,
                output,
                timestamp,
                start_line,
            } => self.push_tool(
                AgentBlockKind::ToolOutput,
                id,
                label,
                output,
                timestamp,
                start_line,
            ),
            NormalizedEvent::TurnEnd { .. } => self.flush(),
        }
    }

    fn push_skill(&mut self, label: Option<String>, text: String, timestamp: Option<String>) {
        self.flush();
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.session.blocks.push(AgentBlock {
            kind: AgentBlockKind::Skill,
            timestamp,
            label,
            call_id: None,
            start_line: None,
            text: text.to_string(),
        });
    }

    pub fn finish(mut self) -> AgentSession {
        self.flush();
        self.session
    }

    fn push_text(&mut self, kind: AgentBlockKind, text: String, timestamp: Option<String>) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        match self.pending.last_mut() {
            Some((last_kind, last_text, _)) if *last_kind == kind => {
                last_text.push('\n');
                last_text.push_str(text);
            }
            _ => {
                self.flush();
                self.pending.push((kind, text.to_string(), timestamp));
            }
        }
    }

    fn push_tool(
        &mut self,
        kind: AgentBlockKind,
        id: Option<String>,
        label: Option<String>,
        text: String,
        timestamp: Option<String>,
        start_line: Option<u64>,
    ) {
        self.flush();
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.session.blocks.push(AgentBlock {
            kind,
            timestamp,
            label,
            call_id: id,
            start_line,
            text: text.to_string(),
        });
    }

    fn flush(&mut self) {
        for (kind, text, timestamp) in self.pending.drain(..) {
            self.session.blocks.push(AgentBlock {
                kind,
                timestamp,
                label: None,
                call_id: None,
                start_line: None,
                text,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AgentAssembler;
    use crate::agents::events::NormalizedEvent;
    use crate::agents::AgentBlockKind;

    #[test]
    fn merges_consecutive_text_and_flushes_on_kind_change() {
        let mut assembler = AgentAssembler::new("session");
        assembler.apply(NormalizedEvent::UserText {
            text: "one".into(),
            timestamp: Some("1".into()),
        });
        assembler.apply(NormalizedEvent::UserText {
            text: "two".into(),
            timestamp: Some("2".into()),
        });
        assembler.apply(NormalizedEvent::AssistantText {
            text: "answer".into(),
            timestamp: Some("3".into()),
        });
        let session = assembler.finish();
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 2);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::User
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "one\ntwo"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0]
                .timestamp
                .as_deref(),
            Some("1")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].kind,
            AgentBlockKind::Assistant
        );
    }

    #[test]
    fn tool_events_flush_and_keep_order() {
        let mut assembler = AgentAssembler::new("session");
        assembler.apply(NormalizedEvent::AssistantText {
            text: "thinking out loud".into(),
            timestamp: None,
        });
        assembler.apply(NormalizedEvent::ToolCall {
            id: Some("t1".into()),
            label: Some("bash".into()),
            input: "{}".into(),
            timestamp: None,
        });
        assembler.apply(NormalizedEvent::ToolResult {
            id: Some("t1".into()),
            label: Some("bash".into()),
            output: "ok".into(),
            timestamp: None,
            start_line: None,
        });
        assembler.apply(NormalizedEvent::AssistantText {
            text: "done".into(),
            timestamp: None,
        });
        let session = assembler.finish();
        let kinds: Vec<_> = crate::agents::test_session(session.clone())
            .blocks
            .iter()
            .map(|block| block.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                AgentBlockKind::Assistant,
                AgentBlockKind::ToolCall,
                AgentBlockKind::ToolOutput,
                AgentBlockKind::Assistant,
            ]
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1]
                .call_id
                .as_deref(),
            Some("t1")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].text,
            "ok"
        );
    }

    #[test]
    fn metadata_is_applied_once_and_empty_text_is_dropped() {
        let mut assembler = AgentAssembler::new("session");
        assembler.apply(NormalizedEvent::SessionMeta {
            id: Some("id-1".into()),
            title: Some("Title".into()),
            cwd: Some("D:/repo".into()),
        });
        assembler.apply(NormalizedEvent::UserText {
            text: "   ".into(),
            timestamp: None,
        });
        let session = assembler.finish();
        assert_eq!(session.id.as_deref(), Some("id-1"));
        assert_eq!(session.title.as_deref(), Some("Title"));
        assert_eq!(session.cwd.as_deref(), Some("D:/repo"));
        assert!(crate::agents::test_session(session.clone())
            .blocks
            .is_empty());
    }
}
