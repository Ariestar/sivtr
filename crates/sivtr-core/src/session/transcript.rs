//! Provider-neutral conversation events.
//!
//! An event is the smallest immutable fact a session records. `Session` is a
//! replay of events; the retrieval index is a later projection of that replay.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

use crate::record::{MessageRole, WorkRecord};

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

    /// Generate a canonical, time-sortable session id.
    pub fn now_v7() -> Self {
        Self(uuid::Uuid::now_v7().to_string())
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
    /// A fully materialized record captured before the event log existed.
    ///
    /// Capture paths have no native transcript to re-parse; this variant keeps
    /// their retrieval projection exact instead of re-deriving turn boundaries.
    Record(Box<WorkRecord>),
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
        }
    }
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
}
