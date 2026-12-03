use anyhow::{bail, Context, Result};
use base64::Engine;
use iroh::EndpointAddr;
use serde::{Deserialize, Serialize};
use sivtr_core::record::{WorkRecord, WorkRef};

use crate::commands::memory::filter::Filter;

pub use super::state::ShareInfo;
pub use super::state::{
    GrantInfo, GroupInfo, GroupMemberInfo, GroupShareInfo, MountInfo, PeerInfo,
};

pub const REMOTE_ALPN: &[u8] = b"sivtr/memory/1";
pub const MAX_MESSAGE_SIZE: usize = 64 * 1024 * 1024;
/// Wire protocol version. Every request and response travels inside a
/// [`RemoteEnvelope`] carrying this version; a daemon rejects any envelope
/// whose version it does not speak instead of failing on an unknown variant.
pub const PROTOCOL_VERSION: u32 = 5;

pub fn env_fingerprint() -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    for key in [
        "SIVTR_DEVICE_NAME",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "AWS_SESSION_TOKEN",
        "AWS_REGION",
        "SIVTR_S3_REGION",
        "SIVTR_S3_ENDPOINT",
    ] {
        key.hash(&mut hasher);
        std::env::var_os(key).hash(&mut hasher);
    }
    format!("{:x}", hasher.finish())
}

/// Wire envelope for remote requests and responses: the payload plus the
/// protocol version, so a mixed fleet fails loudly and explicitly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteEnvelope<T> {
    pub protocol_version: u32,
    pub kind: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteTicket {
    pub version: u16,
    pub endpoint: EndpointAddr,
    pub share_id: String,
    /// Present for group invites; share invites leave this empty.
    #[serde(default)]
    pub group_id: Option<String>,
    pub invite_id: String,
    pub secret: String,
    pub expires_at: i64,
}

impl InviteTicket {
    pub fn encode(&self) -> Result<String> {
        let bytes = serde_json::to_vec(self).context("Failed to encode invitation")?;
        Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn parse(value: &str) -> Result<Self> {
        let encoded = value.trim();
        if encoded.is_empty() {
            bail!("Expected an invitation key");
        }
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(encoded)
            .context("Invalid invitation key")?;
        let ticket: Self = serde_json::from_slice(&bytes).context("Invalid invitation key")?;
        if ticket.version != 1 {
            bail!("Unsupported invitation version {}", ticket.version);
        }
        Ok(ticket)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RemoteRequest {
    RedeemInvite {
        invite_id: String,
        secret: String,
        peer_name: String,
    },
    /// Joiner → group owner: redeem a multi-use group invite and register the
    /// joiner's contributed workspaces so the owner can grant the joiner access.
    /// The group is not part of the request: the invite row is the authority,
    /// and the owner returns the authoritative id in [`RemoteResponse::GroupJoined`].
    RedeemGroupInvite {
        invite_id: String,
        secret: String,
        peer_name: String,
        shares: Vec<(String, String)>,
        endpoint: EndpointAddr,
    },
    /// Group owner → existing members: a new member joined; grant them access
    /// to your group shares. Members also treat this for their own peer_id as a
    /// revocation signal (kicked). Carries the full post-join roster snapshot:
    /// a newer broadcast supersedes an older one wholesale, so a member who
    /// joined between two broadcasts is never dropped by an epoch guard.
    GroupMemberAdded {
        group_id: String,
        members: Vec<MemberInfo>,
        /// Owner's roster version after this join.
        roster_epoch: i64,
    },
    GroupMemberRemoved {
        group_id: String,
        peer_id: String,
        peer_name: String,
        /// Owner's roster version after this removal.
        roster_epoch: i64,
    },
    /// An existing member added another contributed workspace.
    GroupShareAdded {
        group_id: String,
        peer_id: String,
        peer_name: String,
        share_id: String,
        share_name: String,
    },
    /// An existing member withdrew one contributed workspace.
    GroupShareRemoved {
        group_id: String,
        peer_id: String,
        share_id: String,
    },
    /// Member → group owner: announce leaving so the roster drops the member.
    GroupLeave {
        group_id: String,
    },
    /// Member → group owner: pull the authoritative roster for reconciliation.
    /// `shares` is the sender's current contribution list, which the owner
    /// treats as authoritative for that member when repairing its roster.
    GroupSync {
        group_id: String,
        shares: Vec<(String, String)>,
    },
    /// Run the same local query the peer would run: load `source` then apply `filter`.
    Query {
        share_id: String,
        /// Local-shaped body only (`agent`, `terminal`, `codex/…`), never `remote:path`.
        source: String,
        filter: Filter,
    },
    Probe {
        share_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RemoteResponse {
    Redeemed {
        server_name: String,
        share_id: String,
        share_name: String,
    },
    GroupJoined {
        /// Authoritative group id, read from the invite row by the owner.
        group_id: String,
        group_name: String,
        members: Vec<MemberInfo>,
        /// Owner's roster version after this join.
        roster_epoch: i64,
    },
    GroupSynced {
        group_name: String,
        member: bool,
        members: Vec<MemberInfo>,
        roster_epoch: i64,
    },
    GroupAck,
    Query(QueryResponse),
    Probe {
        server_name: String,
        share_name: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberInfo {
    pub peer_id: String,
    pub peer_name: String,
    /// Every contributed workspace as `(share_id, share_name)`.
    pub shares: Vec<(String, String)>,
    pub role: String,
    pub endpoint: EndpointAddr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResponse {
    pub records: Vec<WorkRecord>,
    pub anchors: Vec<WorkRef>,
}

/// Prefix every ref in `response` with `scope` so results from different
/// sources stay apart and round-trip through show/zoom/nav. Shared by the
/// mount query path (alias scope) and group fan-out (member/share scope).
pub fn qualify_query_scope(scope: &str, response: &mut QueryResponse) {
    let scope = scope.to_ascii_lowercase();
    for record in &mut response.records {
        record.work_ref = record.work_ref.with_named_scope(scope.clone());
    }
    for anchor in &mut response.anchors {
        *anchor = anchor.with_named_scope(scope.clone());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupQueryResponse {
    pub query: QueryResponse,
    /// Peer names that did not answer within the fan-out budget.
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub node_id: String,
    pub endpoint: EndpointAddr,
    pub started_at: String,
    #[serde(default)]
    pub protocol_version: u32,
    #[serde(default = "default_transport")]
    pub transport: String,
    #[serde(default)]
    pub socket: Option<String>,
    #[serde(default)]
    pub env_fingerprint: String,
}

fn default_transport() -> String {
    "tcp".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub node_id: String,
    pub device_name: String,
    pub endpoint: EndpointAddr,
    pub started_at: String,
    pub shares: usize,
    pub peers: usize,
    /// The protocol this daemon speaks; clients restart a mismatched daemon
    /// instead of sending requests it cannot deserialize.
    pub protocol_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalEnvelope {
    pub token: String,
    /// Same [`PROTOCOL_VERSION`] as the remote wire; old clients (version 1)
    /// are rejected loudly instead of failing on an unknown request variant.
    #[serde(default)]
    pub protocol_version: u32,
    pub request: LocalRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSessionRow {
    pub provider: String,
    pub session_id: String,
    pub source_path: String,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub record_count: i64,
    pub project: Option<String>,
    pub starred: bool,
    pub size: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub models: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebStatBucket {
    pub key: String,
    pub sessions: i64,
    pub records: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub requests: i64,
    pub cost_microdollars: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebLibraryStats {
    pub active_days: i64,
    pub sessions: i64,
    pub records: i64,
    pub workspaces: i64,
    pub secret_findings: i64,
    pub starred_sessions: i64,
    pub total_duration_ms: f64,
    pub providers: Vec<WebStatBucket>,
    pub projects: Vec<WebStatBucket>,
    pub usage: WebUsage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebRecordBlob {
    pub idx: i64,
    #[serde(rename = "blob")]
    pub blob_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSessionRecords {
    pub total: u64,
    pub records: Vec<WebRecordBlob>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LocalRequest {
    Status,
    Shutdown,
    WebStats,
    WebSessions,
    WebSessionRecords {
        provider: String,
        session_id: String,
        offset: u32,
        limit: u32,
    },
    WebConfigRead,
    WebConfigWrite {
        text: String,
    },
    WebConfigCreate {
        text: String,
    },
    WebSystem,
    WebStorage,
    WebStorageAction {
        action: String,
        dry_run: bool,
        include_bm25: bool,
        apply: bool,
    },
    WebCloudStatus {
        remote: Option<String>,
        key_file: Option<String>,
    },
    WebCloudSync {
        remote: Option<String>,
        key_file: Option<String>,
        prune: bool,
    },
    WebCloudGc {
        remote: Option<String>,
        key_file: Option<String>,
        grace_hours: u64,
        dry_run: bool,
    },
    WebSyncInit {
        remote: String,
        key_file: Option<String>,
        credential_profile: Option<String>,
        s3_region: Option<String>,
        s3_endpoint: Option<String>,
    },
    WebShareRegister {
        remote: Option<String>,
        device: String,
        key_file: Option<String>,
    },
    WebShareAttach {
        remote: Option<String>,
        capability_id: String,
        key_file: Option<String>,
    },
    WebSessionStar {
        provider: String,
        session_id: String,
        starred: bool,
    },
    WebSessionList {
        starred: bool,
    },
    WebSessionOffload {
        provider: String,
        session_id: String,
    },
    WebSessionRestore {
        provider: String,
        session_id: String,
    },
    WebQualitySecrets,
    WebExportSessions {
        provider: Option<String>,
        session_id: Option<String>,
        starred: bool,
    },
    WebImportSessions {
        provider: String,
        path: String,
    },
    WebCredentialsStatus {
        profile: String,
    },
    WebCredentialsSet {
        profile: String,
        access_key_id: String,
        secret_access_key: String,
        session_token: Option<String>,
    },
    WebCredentialsDelete {
        profile: String,
    },
    WebCapabilities,
    WebCapabilityCreate {
        scope: String,
        recipient: String,
        id: Option<String>,
        expires_at: Option<String>,
    },
    WebCapabilityRevoke {
        id: String,
        remote: Option<String>,
    },
    WebShareView {
        capability_id: String,
        key_file: Option<String>,
    },
    McpState {
        tool: String,
        params: serde_json::Value,
    },
    ShareAdd {
        workspace_key: String,
        root: String,
        name: String,
        redact: bool,
    },
    ShareList,
    ShareRemove {
        share: String,
    },
    ShareSetEnabled {
        share: String,
        enabled: bool,
    },
    ShareInvite {
        share: String,
        valid_for_seconds: i64,
    },
    ShareGrants {
        share: String,
    },
    ShareRevoke {
        share: String,
        peer: String,
    },
    PeerList,
    PeerForget {
        peer: String,
    },
    RemoteAdd {
        workspace_key: String,
        alias: String,
        invite: String,
    },
    RemoteList {
        workspace_key: String,
    },
    RemoteRemove {
        workspace_key: String,
        alias: String,
    },
    RemoteRename {
        workspace_key: String,
        alias: String,
        new_alias: String,
    },
    RemoteTest {
        workspace_key: String,
        alias: String,
    },
    /// Client → local daemon → peer: full query (source + filter) on a remote share.
    RemoteQuery {
        workspace_key: String,
        alias: String,
        source: String,
        filter: Filter,
    },
    /// Create a group owned by this device, bound to one of our shares.
    GroupCreate {
        name: String,
        share_id: String,
        share_name: String,
    },
    GroupList,
    GroupMembers {
        group: String,
    },
    /// This device's contributed workspaces for a group (for join checkboxes).
    GroupShares {
        group: String,
    },
    GroupInvite {
        group: String,
        valid_for_seconds: i64,
        max_uses: Option<i64>,
    },
    /// Join a group (or adjust contributions): redeem the invite and register
    /// the final contributed-workspace list. The daemon diffs against current
    /// contributions — additions broadcast, withdrawals revoke grants.
    GroupJoin {
        invite: String,
        shares: Vec<(String, String)>,
    },
    GroupLeave {
        group: String,
    },
    /// Owner-only: remove a member (kicks them out of the group).
    GroupRemoveMember {
        group: String,
        peer: String,
    },
    /// Owner-only: rename the group. The name is the ref segment, stored once
    /// in `groups.name`; members mirror it on their next roster sync.
    GroupRename {
        group: String,
        name: String,
    },
    /// Force a roster pull from the group owner.
    GroupSync {
        group: String,
    },
    /// Fan out a query to every group member (or one, when `member` is set;
    /// and one contributed share when `share` is set).
    GroupQuery {
        group: String,
        member: Option<String>,
        share: Option<String>,
        source: String,
        filter: Filter,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LocalResponse {
    Ok,
    Status(DaemonStatus),
    WebStats(WebLibraryStats),
    WebSessions(Vec<WebSessionRow>),
    WebSessionRecords(Option<WebSessionRecords>),
    WebJson(serde_json::Value),
    Share(ShareInfo),
    Shares(Vec<ShareInfo>),
    Invitation {
        share_name: String,
        ticket: String,
        expires_at: i64,
    },
    Grants(Vec<GrantInfo>),
    Grant(GrantInfo),
    Peers(Vec<PeerInfo>),
    Peer(PeerInfo),
    Mount(MountInfo),
    Mounts(Vec<MountInfo>),
    RemoteAdded {
        mount: MountInfo,
    },
    RemoteTested {
        peer_name: String,
        share_name: String,
    },
    Group(GroupInfo),
    Groups(Vec<GroupInfo>),
    Members(Vec<GroupMemberInfo>),
    GroupShares(Vec<GroupShareInfo>),
    GroupJoined {
        group_name: String,
        member_count: usize,
    },
    /// Fan-out results, or `None` when the group is unknown on this device so
    /// the caller can continue its scope cascade.
    GroupQuery(Option<GroupQueryResponse>),
    Query(QueryResponse),
    Error {
        message: String,
    },
}
