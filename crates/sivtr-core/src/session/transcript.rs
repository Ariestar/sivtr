//! Provider-neutral conversation events.
//!
//! An event is the smallest immutable fact a session records. `Session` is a
//! replay of events; the retrieval index is a later projection of that replay.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

use crate::record::{MessageRole, WorkRecord};

/// Content hash of one attachment payload.
pub fn attachment_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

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
    /// An image or other binary attachment. The bytes live in
    /// `attachment_blobs`, keyed by content hash; the event only carries the
    /// reference, so record pages and search never see the payload.
    Attachment {
        media_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        hash: String,
        bytes: u64,
    },
    Unknown {
        event_kind: String,
        payload: Value,
    },
}

/// What a session is made of.
///
/// Capture paths have no native transcript to re-parse, so they keep their
/// materialized records instead of re-deriving turn boundaries. A session is
/// exactly one kind: the body cannot mix events and records, and the archive
/// stores each kind in its own table.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "body", rename_all = "snake_case")]
pub enum SessionBody {
    Events { events: Vec<SessionEvent> },
    Captured { records: Vec<WorkRecord> },
}

impl SessionBody {
    pub fn events(events: Vec<SessionEvent>) -> Self {
        Self::Events { events }
    }

    pub fn captured(records: Vec<WorkRecord>) -> Self {
        Self::Captured { records }
    }

    pub fn as_events(&self) -> Option<&[SessionEvent]> {
        match self {
            Self::Events { events } => Some(events),
            Self::Captured { .. } => None,
        }
    }

    pub fn as_records(&self) -> Option<&[WorkRecord]> {
        match self {
            Self::Events { .. } => None,
            Self::Captured { records } => Some(records),
        }
    }

    pub fn is_captured(&self) -> bool {
        matches!(self, Self::Captured { .. })
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Events { events } => events.len(),
            Self::Captured { records } => records.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Replay result for one timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub provider: String,
    pub source_path: Option<String>,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub body: SessionBody,
    /// Attachment bytes by content hash. Filled while parsing and only
    /// hydrated for native export; search and record loads leave it empty.
    #[serde(skip)]
    pub attachments: std::collections::BTreeMap<String, Vec<u8>>,
}

impl Session {
    pub fn new(id: SessionId, provider: &str, body: SessionBody) -> Self {
        Self {
            id,
            provider: provider.to_string(),
            source_path: None,
            cwd: None,
            title: None,
            body,
            attachments: std::collections::BTreeMap::new(),
        }
    }

    /// Build a session made of provider events.
    pub fn from_events(id: SessionId, provider: &str, events: Vec<SessionEvent>) -> Self {
        Self::new(id, provider, SessionBody::events(events))
    }

    /// Build a session made of captured records.
    pub fn from_records(id: SessionId, provider: &str, records: Vec<WorkRecord>) -> Self {
        Self::new(id, provider, SessionBody::captured(records))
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
