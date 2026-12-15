//! Per-session drive policy, canonical-id resolution, and CAS storage.
//!
//! One [`EffectivePolicy`] governs upload, automatic sync, local placement,
//! retention, versioning, and attachments for a canonical session id. Every
//! drive operation (push, pull, status, retention, offload) reads decisions
//! from this module so the same rules cannot drift between surfaces.
//!
//! Effective policy is the stored per-session override layered over account
//! defaults. The attachment setting is a privacy floor: an account-level
//! `strip` cannot be loosened by a lower-priority `include`, and a
//! `local-only` session never uploads regardless of any other setting.

use std::fmt;
use std::str::FromStr;

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::archive::store;
use crate::record::global_session_id_for;

/// Upload scope for one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncMode {
    /// Never uploads; the cloud keeps no copy created by this device.
    LocalOnly,
    /// Encrypted library catalog copy.
    EncryptedCloud,
    /// Encrypted copy shared through a team capability (`team:<id>`).
    Team(String),
}

impl fmt::Display for SyncMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalOnly => formatter.write_str("local-only"),
            Self::EncryptedCloud => formatter.write_str("encrypted-cloud"),
            Self::Team(id) => write!(formatter, "team:{id}"),
        }
    }
}

impl SyncMode {
    fn validated_team_id(id: &str) -> Result<String> {
        let id = id.trim();
        ensure!(
            !id.is_empty() && !id.chars().any(char::is_control),
            "team sync mode requires a non-empty team id"
        );
        Ok(id.to_string())
    }

    fn validated(self) -> Result<Self> {
        match self {
            Self::Team(id) => Ok(Self::Team(Self::validated_team_id(&id)?)),
            other => Ok(other),
        }
    }
}

impl FromStr for SyncMode {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "local-only" => Ok(Self::LocalOnly),
            "encrypted-cloud" => Ok(Self::EncryptedCloud),
            value if value.starts_with("team:") => {
                let id = value.strip_prefix("team:").unwrap_or_default();
                Ok(Self::Team(Self::validated_team_id(id)?))
            }
            other => bail!(
                "unknown sync mode `{other}`; expected local-only, encrypted-cloud, or team:<id>"
            ),
        }
    }
}

impl Serialize for SyncMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for SyncMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

/// Whether the local archive copy may be reclaimed after a verified upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Keep the local row; explicit offload is refused.
    Keep,
    /// Local row may be offloaded by retention or an explicit offload.
    Evictable,
    /// Offline pin: keep local and never offload.
    Pinned,
}

impl fmt::Display for Placement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Keep => "keep",
            Self::Evictable => "evictable",
            Self::Pinned => "pinned",
        })
    }
}

impl FromStr for Placement {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "keep" => Ok(Self::Keep),
            "evictable" => Ok(Self::Evictable),
            "pinned" => Ok(Self::Pinned),
            other => bail!("unknown placement `{other}`; expected keep, evictable, or pinned"),
        }
    }
}

impl Serialize for Placement {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Placement {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

/// Local retention intent for one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    /// Keep the local row; retention never offloads automatically.
    Keep,
    /// Offload the local row once it is older than this many days and the
    /// remote copy verifies.
    Days(u32),
    /// Keep locally and treat the remote copy as permanent.
    Forever,
}

impl fmt::Display for Retention {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep => formatter.write_str("keep"),
            Self::Forever => formatter.write_str("forever"),
            Self::Days(days) => write!(formatter, "days:{days}"),
        }
    }
}

impl Retention {
    fn validated(self) -> Result<Self> {
        match self {
            Self::Days(0) => bail!("retention days must be positive"),
            other => Ok(other),
        }
    }
}

impl FromStr for Retention {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "keep" => Ok(Self::Keep),
            "forever" => Ok(Self::Forever),
            value if value.starts_with("days:") => {
                let days = value
                    .strip_prefix("days:")
                    .unwrap_or_default()
                    .parse::<u32>()
                    .context("retention days must be a positive integer")?;
                Ok(Self::Days(days).validated()?)
            }
            other => bail!("unknown retention `{other}`; expected keep, days:<n>, or forever"),
        }
    }
}

impl Serialize for Retention {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Retention {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

/// Whether attachment payloads travel with the encrypted copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attachments {
    Include,
    Strip,
}

impl Attachments {
    pub fn from_include(include_attachments: bool) -> Self {
        if include_attachments {
            Self::Include
        } else {
            Self::Strip
        }
    }
}

impl fmt::Display for Attachments {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Include => "include",
            Self::Strip => "strip",
        })
    }
}

impl FromStr for Attachments {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "include" => Ok(Self::Include),
            "strip" => Ok(Self::Strip),
            other => bail!("unknown attachment policy `{other}`; expected include or strip"),
        }
    }
}

impl Serialize for Attachments {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Attachments {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

/// Partial policy override. Missing fields inherit the next layer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Placement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sync: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention: Option<Retention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versioning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Attachments>,
}

impl PolicyFields {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    fn validated(mut self) -> Result<Self> {
        self.sync = self.sync.map(SyncMode::validated).transpose()?;
        self.retention = self.retention.map(Retention::validated).transpose()?;
        Ok(self)
    }
}

/// Account-level defaults that apply when a session has no override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountPolicy {
    pub attachments: Attachments,
}

impl AccountPolicy {
    pub fn from_include_attachments(include_attachments: bool) -> Self {
        Self {
            attachments: Attachments::from_include(include_attachments),
        }
    }
}

impl Default for AccountPolicy {
    fn default() -> Self {
        Self {
            attachments: Attachments::Include,
        }
    }
}

/// Stored override row, including the canonical-id to native id mapping that
/// survives an offload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredPolicy {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub fields: PolicyFields,
    pub revision: u64,
    pub updated_at: String,
}

/// The complete decision for one canonical session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EffectivePolicy {
    pub sync: SyncMode,
    pub placement: Placement,
    pub auto_sync: bool,
    pub retention: Retention,
    pub versioning: bool,
    pub attachments: Attachments,
    /// Human-readable restrictions applied by a higher-priority layer.
    pub reasons: Vec<String>,
}

impl EffectivePolicy {
    /// Whether this session may ever be uploaded.
    pub fn may_upload(&self) -> bool {
        !matches!(self.sync, SyncMode::LocalOnly)
    }

    /// Whether an automatic push or pull includes this session.
    pub fn auto_upload(&self) -> bool {
        self.may_upload() && self.auto_sync
    }

    /// Human-readable reason this session cannot be offloaded right now.
    ///
    /// One decision governs retention, explicit offload, reclaim, and prune.
    /// `retention: forever` blocks every local removal path. Attachment
    /// stripping keeps payloads local, so only attachment-free text sessions
    /// may be offloaded under a strip policy; any local attachment reference
    /// (including a zero-byte blob or a dangling reference) blocks removal.
    pub fn offload_block(&self, has_local_attachments: bool) -> Option<&'static str> {
        if !self.may_upload() {
            return Some("is local-only and has no cloud copy to restore from");
        }
        if self.placement == Placement::Pinned {
            return Some("is offline-pinned and cannot be offloaded");
        }
        if self.placement != Placement::Evictable {
            return Some("keeps its local copy; set placement=evictable before offloading");
        }
        if self.retention == Retention::Forever {
            return Some("retention is forever and cannot be offloaded");
        }
        if self.attachments == Attachments::Strip && has_local_attachments {
            return Some("strips attachments from its cloud copy; offload would lose them");
        }
        None
    }

    /// Whether the local row may be reclaimed by retention, explicit offload,
    /// reclaim, or prune.
    pub fn may_offload(&self, has_local_attachments: bool) -> bool {
        self.offload_block(has_local_attachments).is_none()
    }

    /// Whether the remote copy includes attachment payloads.
    pub fn include_attachments(&self) -> bool {
        self.attachments == Attachments::Include
    }

    /// Automatic offload age when retention requests one. An explicit override
    /// applies to `keep` and `days:<n>` policies, never to `retention: forever`.
    pub fn retention_days(&self, override_days: Option<u32>) -> Option<u32> {
        match self.retention {
            Retention::Forever => None,
            Retention::Days(days) => Some(override_days.unwrap_or(days)),
            Retention::Keep => override_days,
        }
    }
}

/// A resolved session reference: canonical id plus the native mapping when
/// one is available locally, in a policy row, or in an offload tombstone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub local: bool,
    pub offloaded: bool,
}

/// Create the drive-owned tables when missing. The shared archive schema is
/// never altered.
pub fn ensure_schema(conn: &Connection) -> Result<()> {
    crate::studio::store::init(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS studio.studio_drive_policies (
            canonical_id TEXT PRIMARY KEY,
            provider     TEXT NOT NULL DEFAULT '',
            session_id   TEXT NOT NULL DEFAULT '',
            sync_mode    TEXT,
            placement    TEXT,
            auto_sync    INTEGER,
            retention    TEXT,
            versioning   INTEGER,
            attachments  TEXT,
            revision     INTEGER NOT NULL,
            updated_at   TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS studio.studio_drive_heads (
            canonical_id TEXT PRIMARY KEY,
            head_hash    TEXT NOT NULL,
            revision     INTEGER NOT NULL,
            updated_at   TEXT NOT NULL
        );",
    )
    .context("failed to create the studio drive tables")
}

fn is_canonical_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|parsed| parsed.to_string() == value)
}

fn local_by_provider(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<(String, String, String)>> {
    Ok(store::session_row_by_key(conn, provider, session_id)?
        .map(|row| (row.provider, row.session_id, row.global_id)))
}

fn local_by_canonical(conn: &Connection, canonical_id: &str) -> Result<Option<(String, String)>> {
    let found = conn
        .query_row(
            "SELECT provider, session_id FROM sessions_native WHERE global_id = ?1 LIMIT 1",
            [canonical_id],
            |row| Ok((row.get(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()
        .context("failed to resolve a session by canonical id")?;
    Ok(
        found
            .and_then(|(provider, session_id)| session_id.map(|session_id| (provider, session_id))),
    )
}

fn offloaded_by_canonical(
    conn: &Connection,
    canonical_id: &str,
) -> Result<Option<(String, String)>> {
    for item in store::list_offloaded(conn)? {
        if global_session_id_for(&item.provider, &item.session_id) == canonical_id {
            return Ok(Some((item.provider, item.session_id)));
        }
    }
    Ok(None)
}

/// Resolve `canonical-id` or `provider/native-id` to one canonical session.
pub fn resolve(conn: &Connection, reference: &str) -> Result<Target> {
    ensure_schema(conn)?;
    let reference = reference.trim();
    ensure!(!reference.is_empty(), "session reference is empty");
    if let Some((provider, session_id)) = reference.split_once('/') {
        ensure!(
            !provider.is_empty() && !session_id.is_empty() && !session_id.contains('/'),
            "session reference `{reference}` must be provider/native-id"
        );
        if let Some((provider, session_id, canonical_id)) =
            local_by_provider(conn, provider, session_id)?
        {
            return Ok(Target {
                local: true,
                offloaded: false,
                canonical_id,
                provider,
                session_id,
            });
        }
        let canonical_id = global_session_id_for(provider, session_id);
        return Ok(Target {
            local: false,
            offloaded: store::is_offloaded(conn, provider, session_id)?,
            canonical_id,
            provider: provider.to_string(),
            session_id: session_id.to_string(),
        });
    }
    ensure!(
        is_canonical_id(reference),
        "session reference `{reference}` is neither a canonical id nor provider/native-id"
    );
    if let Some((provider, session_id)) = local_by_canonical(conn, reference)? {
        return Ok(Target {
            canonical_id: reference.to_string(),
            provider,
            session_id,
            local: true,
            offloaded: false,
        });
    }
    if let Some(stored) = load_stored(conn, reference)? {
        if !stored.provider.is_empty() && !stored.session_id.is_empty() {
            return Ok(Target {
                canonical_id: reference.to_string(),
                local: false,
                offloaded: store::is_offloaded(conn, &stored.provider, &stored.session_id)?,
                provider: stored.provider,
                session_id: stored.session_id,
            });
        }
    }
    if let Some((provider, session_id)) = offloaded_by_canonical(conn, reference)? {
        return Ok(Target {
            canonical_id: reference.to_string(),
            provider,
            session_id,
            local: false,
            offloaded: true,
        });
    }
    bail!("session `{reference}` is not archived; pull it or pass the provider/native id first")
}

struct RawStored {
    provider: String,
    session_id: String,
    sync: Option<String>,
    placement: Option<String>,
    auto_sync: Option<i64>,
    retention: Option<String>,
    versioning: Option<i64>,
    attachments: Option<String>,
    revision: i64,
    updated_at: String,
}

fn raw_stored(conn: &Connection, canonical_id: &str) -> Result<Option<RawStored>> {
    conn.query_row(
        "SELECT provider, session_id, sync_mode, placement, auto_sync, retention,
                versioning, attachments, revision, updated_at
         FROM studio.studio_drive_policies WHERE canonical_id = ?1",
        [canonical_id],
        |row| {
            Ok(RawStored {
                provider: row.get(0)?,
                session_id: row.get(1)?,
                sync: row.get(2)?,
                placement: row.get(3)?,
                auto_sync: row.get(4)?,
                retention: row.get(5)?,
                versioning: row.get(6)?,
                attachments: row.get(7)?,
                revision: row.get(8)?,
                updated_at: row.get(9)?,
            })
        },
    )
    .optional()
    .context("failed to read the session drive policy")
}

fn stored_from_raw(canonical_id: &str, raw: RawStored) -> Result<StoredPolicy> {
    let fields = PolicyFields {
        sync: raw.sync.as_deref().map(SyncMode::from_str).transpose()?,
        placement: raw
            .placement
            .as_deref()
            .map(Placement::from_str)
            .transpose()?,
        auto_sync: raw.auto_sync.map(|value| value != 0),
        retention: raw
            .retention
            .as_deref()
            .map(Retention::from_str)
            .transpose()?,
        versioning: raw.versioning.map(|value| value != 0),
        attachments: raw
            .attachments
            .as_deref()
            .map(Attachments::from_str)
            .transpose()?,
    };
    Ok(StoredPolicy {
        canonical_id: canonical_id.to_string(),
        provider: raw.provider,
        session_id: raw.session_id,
        fields,
        revision: u64::try_from(raw.revision)
            .context("stored drive policy revision is negative")?,
        updated_at: raw.updated_at,
    })
}

/// Load the stored override row for one canonical session.
pub fn load_stored(conn: &Connection, canonical_id: &str) -> Result<Option<StoredPolicy>> {
    ensure_schema(conn)?;
    match raw_stored(conn, canonical_id)? {
        Some(raw) => Ok(Some(stored_from_raw(canonical_id, raw)?)),
        None => Ok(None),
    }
}

fn query_stored(conn: &Connection, limit: i64) -> Result<Vec<StoredPolicy>> {
    let mut statement = conn
        .prepare(
            "SELECT canonical_id, provider, session_id, sync_mode, placement,
                    auto_sync, retention, versioning, attachments, revision, updated_at
             FROM studio.studio_drive_policies
             ORDER BY updated_at DESC, canonical_id
             LIMIT ?1",
        )
        .context("failed to prepare the session drive policy listing")?;
    let rows = statement
        .query_map([limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                RawStored {
                    provider: row.get(1)?,
                    session_id: row.get(2)?,
                    sync: row.get(3)?,
                    placement: row.get(4)?,
                    auto_sync: row.get(5)?,
                    retention: row.get(6)?,
                    versioning: row.get(7)?,
                    attachments: row.get(8)?,
                    revision: row.get(9)?,
                    updated_at: row.get(10)?,
                },
            ))
        })
        .context("failed to query session drive policies")?
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("failed to read a session drive policy row")?;
    rows.into_iter()
        .map(|(canonical_id, raw)| stored_from_raw(&canonical_id, raw))
        .collect()
}

/// Every stored override, newest first.
pub fn list_stored(conn: &Connection, limit: usize) -> Result<Vec<StoredPolicy>> {
    ensure_schema(conn)?;
    let limit = i64::try_from(limit).context("policy limit is too large")?;
    query_stored(conn, limit)
}

/// Every stored override, without a display limit. Automatic sync resolves
/// policies through this once instead of issuing one lookup per session.
pub fn load_all_stored(conn: &Connection) -> Result<Vec<StoredPolicy>> {
    ensure_schema(conn)?;
    // SQLite treats a negative LIMIT as "no limit".
    query_stored(conn, -1)
}

fn merge(base: &PolicyFields, update: &PolicyFields) -> PolicyFields {
    PolicyFields {
        sync: update.sync.clone().or_else(|| base.sync.clone()),
        placement: update.placement.or(base.placement),
        auto_sync: update.auto_sync.or(base.auto_sync),
        retention: update.retention.or(base.retention),
        versioning: update.versioning.or(base.versioning),
        attachments: update.attachments.or(base.attachments),
    }
}

type PolicyColumns = (
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<i64>,
    Option<String>,
);

fn columns(fields: &PolicyFields) -> PolicyColumns {
    (
        fields.sync.as_ref().map(ToString::to_string),
        fields.placement.map(|placement| placement.to_string()),
        fields.auto_sync.map(i64::from),
        fields.retention.map(|retention| retention.to_string()),
        fields.versioning.map(i64::from),
        fields
            .attachments
            .map(|attachments| attachments.to_string()),
    )
}

/// Store an override with compare-and-swap on `expected` (0 creates).
pub fn save(
    conn: &Connection,
    target: &Target,
    update: PolicyFields,
    expected: u64,
) -> Result<StoredPolicy> {
    ensure_schema(conn)?;
    ensure!(
        !update.is_empty(),
        "a policy update must set at least one field"
    );
    let update = update.validated()?;
    let transaction = conn
        .unchecked_transaction()
        .context("failed to begin the drive policy transaction")?;
    let current = match raw_stored(&transaction, &target.canonical_id)? {
        Some(raw) => Some(stored_from_raw(&target.canonical_id, raw)?),
        None => None,
    };
    let current_revision = current.as_ref().map(|stored| stored.revision).unwrap_or(0);
    ensure!(
        current_revision == expected,
        "policy revision conflict for `{}`: expected {expected}, current {current_revision}",
        target.canonical_id
    );
    let base = current
        .as_ref()
        .map(|stored| stored.fields.clone())
        .unwrap_or_default();
    let merged = merge(&base, &update).validated()?;
    let next_revision = current_revision
        .checked_add(1)
        .context("drive policy revision overflow")?;
    let revision = i64::try_from(next_revision).context("drive policy revision is too large")?;
    let updated_at = crate::cloud::now_rfc3339();
    let expected_column = i64::try_from(expected).context("policy revision is too large")?;
    let (sync, placement, auto_sync, retention, versioning, attachments) = columns(&merged);
    let changed = transaction
        .execute(
            "INSERT INTO studio.studio_drive_policies
             (canonical_id, provider, session_id, sync_mode, placement, auto_sync,
              retention, versioning, attachments, revision, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(canonical_id) DO UPDATE SET
                 provider = excluded.provider,
                 session_id = excluded.session_id,
                 sync_mode = excluded.sync_mode,
                 placement = excluded.placement,
                 auto_sync = excluded.auto_sync,
                 retention = excluded.retention,
                 versioning = excluded.versioning,
                 attachments = excluded.attachments,
                 revision = excluded.revision,
                 updated_at = excluded.updated_at
             WHERE revision = ?12",
            params![
                target.canonical_id,
                target.provider,
                target.session_id,
                sync,
                placement,
                auto_sync,
                retention,
                versioning,
                attachments,
                revision,
                updated_at,
                expected_column,
            ],
        )
        .context("failed to persist the session drive policy")?;
    ensure!(
        changed == 1,
        "policy revision conflict for `{}`: expected {expected}, another writer moved it",
        target.canonical_id
    );
    transaction
        .commit()
        .context("failed to commit the session drive policy")?;
    Ok(StoredPolicy {
        canonical_id: target.canonical_id.clone(),
        provider: target.provider.clone(),
        session_id: target.session_id.clone(),
        fields: merged,
        revision: next_revision,
        updated_at,
    })
}

/// Remove the local-only reservation for a branch that never became visible.
pub(crate) fn release_reserved(conn: &Connection, target: &Target) -> Result<()> {
    ensure_schema(conn)?;
    conn.execute(
        "DELETE FROM studio.studio_drive_policies
         WHERE canonical_id = ?1 AND revision = 1 AND sync_mode = 'local-only'",
        [&target.canonical_id],
    )
    .context("failed to release the branch policy reservation")?;
    Ok(())
}

/// Reserve a local-only policy for a newly created branch before its session
/// row becomes visible to automatic sync. New branches never inherit the
/// parent's upload or attachment policy; attachments stay local by default.
pub fn reserve_local(conn: &Connection, target: &Target) -> Result<()> {
    save(
        conn,
        target,
        PolicyFields {
            sync: Some(SyncMode::LocalOnly),
            ..Default::default()
        },
        0,
    )?;
    Ok(())
}

/// Resolve one effective policy from an optional stored override layered over
/// the account defaults. Callers holding a batch of stored rows use this
/// directly so the same merge and privacy floor apply everywhere.
pub fn resolve_stored(stored: Option<&StoredPolicy>, account: AccountPolicy) -> EffectivePolicy {
    let fields = stored
        .map(|stored| stored.fields.clone())
        .unwrap_or_default();
    let mut reasons = Vec::new();
    let attachments = match (fields.attachments, account.attachments) {
        (Some(Attachments::Strip), _) => Attachments::Strip,
        (Some(Attachments::Include), Attachments::Strip) => {
            reasons.push(
                "account attachment policy strips attachments; a session override cannot loosen it"
                    .to_string(),
            );
            Attachments::Strip
        }
        (None, Attachments::Strip) => {
            reasons.push("account attachment policy strips attachments".to_string());
            Attachments::Strip
        }
        (None, Attachments::Include) | (Some(Attachments::Include), Attachments::Include) => {
            Attachments::Include
        }
    };
    EffectivePolicy {
        sync: fields.sync.unwrap_or(SyncMode::EncryptedCloud),
        placement: fields.placement.unwrap_or(Placement::Evictable),
        auto_sync: fields.auto_sync.unwrap_or(true),
        retention: fields.retention.unwrap_or(Retention::Keep),
        // Old versions cannot yet be rekeyed. Do not implicitly lock a library to its key.
        versioning: fields.versioning.unwrap_or(false),
        attachments,
        reasons,
    }
}

/// Resolve the effective policy for a canonical session.
pub fn effective(
    conn: &Connection,
    canonical_id: &str,
    account: AccountPolicy,
) -> Result<(Option<StoredPolicy>, EffectivePolicy)> {
    let stored = load_stored(conn, canonical_id)?;
    let effective = resolve_stored(stored.as_ref(), account);
    Ok((stored, effective))
}

/// Read the recorded head content hash for a canonical session.
pub fn head(conn: &Connection, canonical_id: &str) -> Result<Option<(String, u64)>> {
    ensure_schema(conn)?;
    conn.query_row(
        "SELECT head_hash, revision FROM studio.studio_drive_heads WHERE canonical_id = ?1",
        [canonical_id],
        |row| {
            let revision: i64 = row.get(1)?;
            Ok((row.get::<_, String>(0)?, revision))
        },
    )
    .optional()
    .context("failed to read the session drive head")?
    .map(|(hash, revision)| {
        Ok((
            hash,
            u64::try_from(revision).context("drive head revision is negative")?,
        ))
    })
    .transpose()
}

/// Move the recorded head after a push, pull, or branch restore.
///
/// The revision is allocated from the row inside one UPSERT so concurrent
/// distinct changes cannot both claim the same next revision. Re-submitting
/// the current hash returns the stored revision without incrementing it.
pub fn set_head(conn: &Connection, canonical_id: &str, content_hash: &str) -> Result<u64> {
    ensure_schema(conn)?;
    let revision: i64 = conn
        .query_row(
            "INSERT INTO studio.studio_drive_heads (canonical_id, head_hash, revision, updated_at)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(canonical_id) DO UPDATE SET
                 head_hash = CASE
                     WHEN head_hash = excluded.head_hash THEN head_hash
                     ELSE excluded.head_hash END,
                 revision = CASE
                     WHEN head_hash = excluded.head_hash THEN revision
                     ELSE revision + 1 END,
                 updated_at = CASE
                     WHEN head_hash = excluded.head_hash THEN updated_at
                     ELSE excluded.updated_at END
             RETURNING revision",
            params![canonical_id, content_hash, crate::cloud::now_rfc3339()],
            |row| row.get(0),
        )
        .context("failed to record the session drive head")?;
    u64::try_from(revision).context("drive head revision is negative")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::schema::init_schema;

    #[test]
    fn policy_round_trips_and_cas_rejects_stale_revision() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        ensure_schema(&conn).expect("drive schema");
        let target = Target {
            canonical_id: global_session_id_for("terminal", "policy-one"),
            provider: "terminal".to_string(),
            session_id: "policy-one".to_string(),
            local: true,
            offloaded: false,
        };
        let update = PolicyFields {
            sync: Some(SyncMode::LocalOnly),
            placement: Some(Placement::Pinned),
            ..PolicyFields::default()
        };
        let stored = save(&conn, &target, update, 0).expect("create policy");
        assert_eq!(stored.revision, 1);
        assert_eq!(stored.fields.sync, Some(SyncMode::LocalOnly));

        let stale = save(
            &conn,
            &target,
            PolicyFields {
                auto_sync: Some(false),
                ..PolicyFields::default()
            },
            0,
        )
        .expect_err("stale revision must fail");
        assert!(format!("{stale:#}").contains("expected 0, current 1"));

        let updated = save(
            &conn,
            &target,
            PolicyFields {
                auto_sync: Some(false),
                ..PolicyFields::default()
            },
            1,
        )
        .expect("update policy");
        assert_eq!(updated.revision, 2);
        assert_eq!(updated.fields.sync, Some(SyncMode::LocalOnly));
        assert_eq!(updated.fields.auto_sync, Some(false));
    }

    #[test]
    fn account_strip_cannot_be_loosened_by_a_session_include() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        ensure_schema(&conn).expect("drive schema");
        let canonical = global_session_id_for("terminal", "private");
        let target = Target {
            canonical_id: canonical.clone(),
            provider: "terminal".to_string(),
            session_id: "private".to_string(),
            local: true,
            offloaded: false,
        };
        save(
            &conn,
            &target,
            PolicyFields {
                attachments: Some(Attachments::Include),
                ..PolicyFields::default()
            },
            0,
        )
        .expect("store include");
        let (_, effective) = effective(
            &conn,
            &canonical,
            AccountPolicy {
                attachments: Attachments::Strip,
            },
        )
        .expect("effective policy");
        assert_eq!(effective.attachments, Attachments::Strip);
        assert!(!effective.reasons.is_empty());
    }

    #[test]
    fn retention_forever_and_attachment_stripping_have_single_offload_decision() {
        let stored = StoredPolicy {
            canonical_id: "session".to_string(),
            provider: "terminal".to_string(),
            session_id: "session".to_string(),
            fields: PolicyFields {
                placement: Some(Placement::Evictable),
                retention: Some(Retention::Forever),
                ..PolicyFields::default()
            },
            revision: 1,
            updated_at: String::new(),
        };
        let forever = resolve_stored(Some(&stored), AccountPolicy::default());
        assert!(!forever.may_offload(false));
        assert!(forever
            .offload_block(true)
            .is_some_and(|reason| reason.contains("forever")));
        assert_eq!(forever.retention_days(None), None);
        assert_eq!(forever.retention_days(Some(1)), None);

        let held = StoredPolicy {
            fields: PolicyFields {
                placement: Some(Placement::Evictable),
                retention: Some(Retention::Keep),
                ..PolicyFields::default()
            },
            ..stored.clone()
        };
        let keep = resolve_stored(Some(&held), AccountPolicy::default());
        assert!(keep.may_offload(false));
        assert_eq!(keep.retention_days(Some(7)), Some(7));

        let stripped = StoredPolicy {
            fields: PolicyFields {
                placement: Some(Placement::Evictable),
                attachments: Some(Attachments::Strip),
                ..PolicyFields::default()
            },
            ..stored
        };
        let strip = resolve_stored(Some(&stripped), AccountPolicy::default());
        assert!(
            strip.may_offload(false),
            "text-only session may be offloaded"
        );
        assert!(!strip.may_offload(true), "local attachments stay local");
        assert!(strip
            .offload_block(true)
            .is_some_and(|reason| reason.contains("attachments")));
    }

    #[test]
    fn policy_fields_reject_unknown_fields() {
        let error = serde_json::from_value::<PolicyFields>(serde_json::json!({
            "sync": "local-only",
            "unknown": true
        }))
        .expect_err("unknown field must fail");
        assert!(error.to_string().contains("unknown field"));
    }

    fn test_target(canonical_id: &str, session_id: &str) -> Target {
        Target {
            canonical_id: canonical_id.to_string(),
            provider: "terminal".to_string(),
            session_id: session_id.to_string(),
            local: true,
            offloaded: false,
        }
    }

    #[test]
    fn save_validates_and_normalizes_policy_values() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        ensure_schema(&conn).expect("drive schema");
        let target = test_target(&global_session_id_for("terminal", "validated"), "validated");

        for update in [
            PolicyFields {
                retention: Some(Retention::Days(0)),
                ..PolicyFields::default()
            },
            PolicyFields {
                sync: Some(SyncMode::Team(String::new())),
                ..PolicyFields::default()
            },
            PolicyFields {
                sync: Some(SyncMode::Team("bad\nid".into())),
                ..PolicyFields::default()
            },
        ] {
            save(&conn, &target, update, 0).expect_err("invalid policy must not be written");
            assert!(
                load_stored(&conn, &target.canonical_id)
                    .expect("load policy")
                    .is_none(),
                "failed save must leave the original revision untouched"
            );
        }

        let saved = save(
            &conn,
            &target,
            PolicyFields {
                sync: Some(SyncMode::Team("  research  ".into())),
                retention: Some(Retention::Days(7)),
                ..PolicyFields::default()
            },
            0,
        )
        .expect("padded team id normalizes");
        assert_eq!(saved.fields.sync, Some(SyncMode::Team("research".into())));
        let loaded = load_stored(&conn, &target.canonical_id)
            .expect("load")
            .expect("stored");
        assert_eq!(loaded.fields, saved.fields);
        assert_eq!(loaded.revision, 1);

        let retried = save(
            &conn,
            &target,
            PolicyFields {
                auto_sync: Some(false),
                ..PolicyFields::default()
            },
            1,
        )
        .expect("valid retry uses the original revision");
        assert_eq!(retried.revision, 2);
    }

    #[test]
    fn resolve_uses_the_archived_canonical_id_after_a_native_rename() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        ensure_schema(&conn).expect("drive schema");
        let message = || crate::session::SessionEvent::Message {
            role: crate::record::MessageRole::User,
            text: "hello".into(),
            at: None,
        };
        let mut first = crate::session::Session::from_events(
            crate::session::SessionId::new("session_1").expect("id"),
            "claude",
            vec![message()],
        );
        first.source_path = Some("renamed.jsonl".into());
        let canonical = crate::archive::session_store::ingest(
            &conn,
            &first,
            None,
            crate::archive::SessionOrigin::Native,
        )
        .expect("seed session");
        let mut renamed = crate::session::Session::from_events(
            crate::session::SessionId::new("renamed").expect("id"),
            "claude",
            vec![message()],
        );
        renamed.source_path = first.source_path.clone();
        let adopted = crate::archive::session_store::ingest(
            &conn,
            &renamed,
            None,
            crate::archive::SessionOrigin::Native,
        )
        .expect("rename adopts canonical id");
        assert_eq!(adopted.as_str(), canonical.as_str());

        let resolved = resolve(&conn, "claude/renamed").expect("resolve renamed native id");
        assert_eq!(resolved.session_id, "renamed");
        assert_eq!(resolved.canonical_id, canonical.as_str());
        assert_eq!(
            resolve(&conn, canonical.as_str())
                .expect("resolve canonical")
                .canonical_id,
            canonical.as_str()
        );
        save(
            &conn,
            &resolved,
            PolicyFields {
                sync: Some(SyncMode::LocalOnly),
                ..PolicyFields::default()
            },
            0,
        )
        .expect("save via native reference");
        assert!(load_stored(&conn, canonical.as_str())
            .expect("load by canonical")
            .is_some());
    }

    #[test]
    fn set_head_is_atomic_and_idempotent_for_the_same_hash() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        init_schema(&conn).expect("archive schema");
        ensure_schema(&conn).expect("drive schema");
        assert_eq!(set_head(&conn, "canonical", "hash-a").expect("create"), 1);
        assert_eq!(
            set_head(&conn, "canonical", "hash-a").expect("same hash"),
            1
        );
        assert_eq!(set_head(&conn, "canonical", "hash-b").expect("move"), 2);
        assert_eq!(
            head(&conn, "canonical").expect("head"),
            Some(("hash-b".into(), 2))
        );
        assert_eq!(set_head(&conn, "canonical", "hash-c").expect("move"), 3);
    }
}
