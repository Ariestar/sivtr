//! Provider-neutral conversation events.
//!
//! An event is the smallest immutable fact a session records. `Session` is a
//! replay of events; the retrieval index is a later projection of that replay.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

use crate::record::MessageRole;

/// Stable identity of one conversation timeline.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(String);

impl SessionId {
    /// Build an id from a provider or archive value.
    ///
    /// # Errors
    ///
    /// Returns an error when the value is empty after trimming.
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        if value.trim().is_empty() {
            bail!("session id must not be empty");
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Monotonic position of an event inside one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EventSeq(u64);

impl EventSeq {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for EventSeq {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Lifecycle of a tool call as reported by an agent runtime.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

/// A permission decision attached to a tool or command request.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    Allowed,
    Denied { reason: Option<String> },
}

/// One immutable conversation fact.
///
/// `Unknown` preserves events this build does not model yet, so import and
/// export can round-trip a provider transcript without losing data.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionEvent {
    Message {
        role: MessageRole,
        text: String,
        at: Option<String>,
    },
    ToolCall {
        call_id: String,
        name: String,
        input: Value,
        status: ToolStatus,
    },
    ToolUpdate {
        call_id: String,
        status: ToolStatus,
        output: Option<String>,
    },
    Plan {
        items: Vec<String>,
    },
    Permission {
        request: String,
        decision: PermissionDecision,
    },
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        model: Option<String>,
    },
    Unknown {
        event_kind: String,
        payload: Value,
    },
}

/// Where a session forked from its parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkPoint {
    pub parent: SessionId,
    pub fork_seq: EventSeq,
}

/// Replay result for one timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub provider: String,
    pub source_path: Option<String>,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub events: Vec<SessionEvent>,
    pub parent: Option<ForkPoint>,
    pub merge_parents: Vec<SessionId>,
}

impl Session {
    pub fn new(id: SessionId, provider: impl Into<String>, events: Vec<SessionEvent>) -> Self {
        Self {
            id,
            provider: provider.into(),
            source_path: None,
            cwd: None,
            title: None,
            events,
            parent: None,
            merge_parents: Vec::new(),
        }
    }
}

/// Replay a branch: the parent prefix up to `fork_seq`, then the child events.
///
/// # Errors
///
/// Returns an error when `fork_seq` is past the end of the parent events.
pub fn replay_fork(
    parent_events: &[SessionEvent],
    fork_seq: EventSeq,
    child_events: &[SessionEvent],
) -> Result<Vec<SessionEvent>> {
    let cut = usize::try_from(fork_seq.get()).unwrap_or(usize::MAX);
    if cut > parent_events.len() {
        bail!(
            "fork seq {} is past the parent's {} events",
            fork_seq.get(),
            parent_events.len()
        );
    }
    let mut replayed = Vec::with_capacity(cut + child_events.len());
    replayed.extend_from_slice(&parent_events[..cut]);
    replayed.extend_from_slice(child_events);
    Ok(replayed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_events_round_trip() {
        let event = SessionEvent::Unknown {
            event_kind: "future_event".into(),
            payload: serde_json::json!({ "value": 42 }),
        };
        let encoded = serde_json::to_string(&event).unwrap();
        assert_eq!(
            serde_json::from_str::<SessionEvent>(&encoded).unwrap(),
            event
        );
    }

    #[test]
    fn fork_replay_keeps_prefix_and_child_events() {
        let parent = vec![
            SessionEvent::Message {
                role: MessageRole::User,
                text: "a".into(),
                at: None,
            },
            SessionEvent::Message {
                role: MessageRole::Assistant,
                text: "b".into(),
                at: None,
            },
        ];
        let child = vec![SessionEvent::Message {
            role: MessageRole::User,
            text: "c".into(),
            at: None,
        }];
        let replayed = replay_fork(&parent, EventSeq::new(1), &child).unwrap();
        assert_eq!(replayed, vec![parent[0].clone(), child[0].clone()]);
    }

    #[test]
    fn fork_seq_past_parent_is_rejected() {
        let error = replay_fork(&[], EventSeq::new(1), &[]).unwrap_err();
        assert!(error.to_string().contains("past the parent"));
    }
}
