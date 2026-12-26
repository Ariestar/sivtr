//! Canonical Thread / Version / Turn / Space / Run model.

use anyhow::Error;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Schema version embedded in Turn and Version manifests.
pub const THREAD_SCHEMA_VERSION: u32 = 1;
/// Stable id of the default personal Space.
pub const DEFAULT_SPACE_ID: &str = "personal";

/// Machine-readable Thread error codes. Every failure raised by this module
/// can be downcast to [`ThreadError`] and inspected via [`code_of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadErrorCode {
    InvalidRequest,
    InvalidThread,
    InvalidVersion,
    InvalidTurn,
    InvalidRef,
    NotFound,
    HeadConflict,
    RunConflict,
    LeaseConflict,
    CorruptContent,
    ForbiddenScope,
    ExecutionRejected,
    RunMissing,
    ExternalAppendDiverged,
    SyncConflict,
    ReadOnly,
}

impl ThreadErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidThread => "invalid_thread",
            Self::InvalidVersion => "invalid_version",
            Self::InvalidTurn => "invalid_turn",
            Self::InvalidRef => "invalid_ref",
            Self::NotFound => "not_found",
            Self::HeadConflict => "head_conflict",
            Self::RunConflict => "run_conflict",
            Self::LeaseConflict => "lease_conflict",
            Self::CorruptContent => "corrupt_content",
            Self::ForbiddenScope => "forbidden_scope",
            Self::ExecutionRejected => "execution_rejected",
            Self::RunMissing => "run_missing",
            Self::ExternalAppendDiverged => "external_append_diverged",
            Self::SyncConflict => "sync_conflict",
            Self::ReadOnly => "read_only",
        }
    }
}

impl fmt::Display for ThreadErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Structured Thread error carrying a stable code and optional conflicting head.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadError {
    pub code: ThreadErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_head: Option<String>,
}

impl fmt::Display for ThreadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(head) = &self.current_head {
            write!(f, " (current head: {head})")?;
        }
        Ok(())
    }
}

impl std::error::Error for ThreadError {}

pub fn error(code: ThreadErrorCode, message: impl Into<String>) -> Error {
    Error::new(ThreadError {
        code,
        message: message.into(),
        current_head: None,
    })
}

pub fn error_with_head(
    code: ThreadErrorCode,
    message: impl Into<String>,
    current_head: Option<String>,
) -> Error {
    Error::new(ThreadError {
        code,
        message: message.into(),
        current_head,
    })
}

/// Extract the structured code from an error chain, when present.
pub fn code_of(error: &Error) -> Option<ThreadErrorCode> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<ThreadError>().map(|err| err.code))
}

/// Thread headers carry one of these codes in `code` on JSON errors.
pub fn thread_error_of(error: &Error) -> Option<&ThreadError> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<ThreadError>())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceKind {
    Personal,
    Team,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpacePolicy {
    /// Cloud-backed by default; explicit local-only is the privacy exception.
    CloudBacked,
    LocalOnly,
}

impl SpacePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CloudBacked => "cloud-backed",
            Self::LocalOnly => "local-only",
        }
    }

    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "cloud-backed" | "cloud_backed" | "cloud" | "shared" => Ok(Self::CloudBacked),
            "local-only" | "local_only" | "local" | "offline" => Ok(Self::LocalOnly),
            other => {
                anyhow::bail!("unknown space policy `{other}`; expected cloud-backed or local-only")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    pub id: String,
    pub name: String,
    pub kind: SpaceKind,
    pub policy: SpacePolicy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team_group: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReplicationPolicy {
    Inherit,
    CloudBacked,
    LocalOnly,
}

impl ReplicationPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inherit => "inherit",
            Self::CloudBacked => "cloud-backed",
            Self::LocalOnly => "local-only",
        }
    }

    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "inherit" | "default" => Ok(Self::Inherit),
            "cloud-backed" | "cloud_backed" | "cloud" => Ok(Self::CloudBacked),
            "local-only" | "local_only" | "local" => Ok(Self::LocalOnly),
            other => anyhow::bail!(
                "unknown replication policy `{other}`; expected inherit, cloud-backed, or local-only"
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    Synced,
    Pending,
    LocalOnly,
    Diverged,
}

impl SyncState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Synced => "synced",
            Self::Pending => "pending",
            Self::LocalOnly => "local-only",
            Self::Diverged => "diverged",
        }
    }

    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "synced" => Ok(Self::Synced),
            "pending" => Ok(Self::Pending),
            "local-only" => Ok(Self::LocalOnly),
            "diverged" => Ok(Self::Diverged),
            other => anyhow::bail!("unknown sync state `{other}`"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkOrigin {
    pub thread_id: String,
    pub version_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Idle,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Idle => "idle",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "running" => Ok(Self::Running),
            "idle" => Ok(Self::Idle),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            other => anyhow::bail!(
                "unknown run status `{other}`; expected running, idle, failed, or cancelled"
            ),
        }
    }
}

/// Node-local agent session lifecycle attached to a Thread Version.
///
/// A Run is never synchronized and never owns Thread content. It records the
/// native session, agent profile fingerprint and the Versions it produced so
/// continuations can reuse a cache-compatible prefix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub thread_id: String,
    /// Version the native session was created from.
    pub base_version: String,
    /// Latest Version produced by this Run (starts at `base_version`).
    pub last_version: String,
    pub provider: String,
    pub profile_fingerprint: String,
    /// ACP argv used for this session. Hidden from serialized responses.
    #[serde(skip_serializing, default)]
    pub command: Vec<String>,
    pub node_id: String,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub status: RunStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VersionRelation {
    #[default]
    Initial,
    Import,
    Append,
    Merge,
    Compose,
    Edit,
    Exclude,
    Reorder,
    Restore,
    Split,
    Fork,
}

impl VersionRelation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Import => "import",
            Self::Append => "append",
            Self::Merge => "merge",
            Self::Compose => "compose",
            Self::Edit => "edit",
            Self::Exclude => "exclude",
            Self::Reorder => "reorder",
            Self::Restore => "restore",
            Self::Split => "split",
            Self::Fork => "fork",
        }
    }

    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "initial" => Ok(Self::Initial),
            "import" => Ok(Self::Import),
            "append" => Ok(Self::Append),
            "merge" | "cherry_pick" | "cherry-pick" => Ok(Self::Merge),
            "compose" => Ok(Self::Compose),
            "edit" | "mask" | "replace" => Ok(Self::Edit),
            "exclude" => Ok(Self::Exclude),
            "reorder" => Ok(Self::Reorder),
            "restore" | "undo" => Ok(Self::Restore),
            "split" => Ok(Self::Split),
            "fork" => Ok(Self::Fork),
            other => anyhow::bail!("unknown version relation `{other}`"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionAnnotation {
    pub position: u64,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub id: String,
    pub parents: Vec<String>,
    pub turns: Vec<String>,
    pub created_by: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
    pub relation: VersionRelation,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<VersionAnnotation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

/// Immutable manifest of one Version snapshot. Its canonical JSON bytes hash to
/// the Version id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionManifest {
    pub schema_version: u32,
    pub parents: Vec<String>,
    pub turns: Vec<String>,
    pub created_by: String,
    pub created_at: String,
    #[serde(default)]
    pub message: String,
    pub relation: VersionRelation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: String,
    pub space_id: String,
    pub head_version: String,
    pub title: String,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub project: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub workspace_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<ForkOrigin>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub deleted: bool,
    pub policy: ReplicationPolicy,
    pub sync_state: SyncState,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TurnProvenance {
    /// `agent`, `terminal`, `import`, `derived`, ...
    pub source_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Original capture source id (provider-native session id when captured).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// Legacy canonical session id the Turn was captured from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_start: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_end: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<Value>,
    /// Legacy capture ref that produced this Turn, retained as provenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_ref: Option<String>,
}

/// Reference to one immutable body item stored in the Studio cell store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnItemRef {
    pub cell: String,
    /// `record` or `event`.
    pub kind: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub source_revision: String,
    #[serde(default)]
    pub index: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_ref: Option<String>,
}

/// Immutable manifest of one Turn. Its canonical JSON bytes hash to
/// `content_hash`; `turn_id` is the stable logical identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnManifest {
    pub schema_version: u32,
    pub provenance: TurnProvenance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<String>,
    pub body: Vec<TurnItemRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub turn_id: String,
    pub content_hash: String,
    pub provenance: TurnProvenance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<String>,
    pub body: Vec<TurnItemRef>,
    pub created_at: String,
}

/// One body item with its decoded value, used by show/search/disclosure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnItem {
    #[serde(flatten)]
    pub reference: TurnItemRef,
    pub value: Value,
}

impl Turn {
    pub fn has_body_kind(&self, kind: &str) -> bool {
        self.body.iter().any(|item| item.kind == kind)
    }
}

/// Effective replication decision for one Thread in one Space.
pub fn thread_sync_allowed(thread: &Thread, space: &Space) -> bool {
    match thread.policy {
        ReplicationPolicy::LocalOnly => false,
        ReplicationPolicy::CloudBacked => true,
        ReplicationPolicy::Inherit => space.policy == SpacePolicy::CloudBacked,
    }
}
