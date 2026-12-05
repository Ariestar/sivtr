//! Canonical events emitted by every format decoder.
//!
//! Decoders own wire-format details only. They emit these events and the
//! shared [`crate::agents::assemble::AgentAssembler`] turns them into
//! `AgentSession` blocks, so chunk merging and tool ordering are identical for
//! every provider.

use crate::agents::AgentBlock;

#[derive(Debug, Clone, PartialEq)]
pub enum NormalizedEvent {
    /// Session-level metadata discovered while decoding.
    SessionMeta {
        id: Option<String>,
        title: Option<String>,
        cwd: Option<String>,
    },
    UserText {
        text: String,
        timestamp: Option<String>,
    },
    AssistantText {
        text: String,
        timestamp: Option<String>,
    },
    Thinking {
        text: String,
        timestamp: Option<String>,
    },
    ToolCall {
        id: Option<String>,
        label: Option<String>,
        input: String,
        timestamp: Option<String>,
    },
    ToolResult {
        id: Option<String>,
        label: Option<String>,
        output: String,
        timestamp: Option<String>,
        start_line: Option<u64>,
    },
    TurnEnd {
        timestamp: Option<String>,
    },
    /// Lossless escape hatch for formats whose parser already produced a
    /// richer block than the semantic events above.
    Block(AgentBlock),
}
