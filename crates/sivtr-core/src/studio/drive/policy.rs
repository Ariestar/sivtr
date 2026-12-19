//! Per-session drive policy, workspace/tag inheritance, and CAS storage.
//!
//! One [`EffectivePolicy`] governs upload, automatic sync, local placement,
//! retention, versioning, and attachments for a canonical session id. Every
//! drive operation (push, pull, status, retention, offload, prune, replica
//! upload, organization sync) reads decisions from this module so the same
//! rules cannot drift between surfaces.
//!
//! # Priority and privacy floors
//!
//! Policy layers are resolved per field from highest to lowest priority:
//! `session` (the explicit override stored by `drive_policy_set`, including a
//! branch's local-only reservation), matching `tag` rules (ordered by
//! normalized tag subject), matching `workspace` rules (ordered by normalized
//! workspace subject), `account` (the global attachment policy), and built-in
//! `default` values. When multiple matching layers disagree on a field, the
//! winner and every overridden candidate are reported in the policy
//! explanation.
//!
//! `local-only`, `attachments: strip`, and `retention: forever` are privacy
//! floors: any applicable layer supplying one of those values wins even over a
//! higher-priority layer that tries to loosen it. The account `strip` floor
//! therefore still cannot be loosened by a session override. A rule change is
//! previewed with a state digest and applied only with that digest plus CAS on
//! the rule revision; changing or deleting a rule never uploads anything.
//!
//! Changes:
//! ```text
//! {op:"drive_policy_rules", scope?, subject?, limit?}
//! {op:"drive_policy_rule_set", scope, subject, expected, policy, apply?, preview?}
//! {op:"drive_policy_rule_delete", scope, subject, expected, apply?, preview?}
//! ```
//! The trusted CLI `sivtr studio --file request.json` (or stdin) configures
//! scoped rules. The web cloud bridge deliberately does not allowlist these
//! operations, and a rule's effect is described by `drive_policy` (and every
//! `EffectivePolicy` in status output).

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::archive::store::{self, SessionRow};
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

/// Scope of an inherited cloud policy rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyScope {
    Tag,
    Workspace,
}

impl PolicyScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tag => "tag",
            Self::Workspace => "workspace",
        }
    }
}

impl fmt::Display for PolicyScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for PolicyScope {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "tag" => Ok(Self::Tag),
            "workspace" => Ok(Self::Workspace),
            "session" => bail!(
                "policy scope `session` is an explicit per-session override; use \
                 `drive_policy_set` with a session reference instead"
            ),
            other => bail!("unknown policy scope `{other}`; expected tag or workspace"),
        }
    }
}

/// Normalize a rule subject with the same identity rules the library uses.
pub fn normalize_rule_subject(scope: PolicyScope, subject: &str) -> Result<String> {
    match scope {
        PolicyScope::Tag => crate::archive::ops::normalize_tag(subject),
        PolicyScope::Workspace => {
            let trimmed = subject.trim();
            ensure!(
                !trimmed.is_empty(),
                "workspace rule subject must not be empty"
            );
            ensure!(
                trimmed.chars().count() <= 4096,
                "workspace rule subject is too long (maximum 4096 characters)"
            );
            ensure!(
                !trimmed.chars().any(char::is_control),
                "workspace rule subject must not contain control characters"
            );
            let normalized = normalize_workspace(trimmed);
            ensure!(
                !normalized.is_empty(),
                "workspace rule subject must not be empty after normalization"
            );
            Ok(normalized)
        }
    }
}

fn normalize_workspace(value: &str) -> String {
    value
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn normalize_tag_loose(tag: &str) -> String {
    crate::archive::ops::normalize_tag(tag)
        .unwrap_or_else(|_| tag.trim().trim_start_matches('#').trim().to_lowercase())
}

/// One stored workspace or tag rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScopedRule {
    pub scope: PolicyScope,
    pub subject: String,
    #[serde(rename = "policy")]
    pub fields: PolicyFields,
    pub revision: u64,
    pub updated_at: String,
}

/// All stored workspace and tag rules, indexed by normalized subject.
#[derive(Debug, Clone, Default)]
pub struct ScopedRules {
    tag: BTreeMap<String, ScopedRule>,
    workspace: BTreeMap<String, ScopedRule>,
}

impl ScopedRules {
    fn insert(&mut self, rule: ScopedRule) {
        let subject = rule.subject.clone();
        match rule.scope {
            PolicyScope::Tag => {
                self.tag.insert(subject, rule);
            }
            PolicyScope::Workspace => {
                self.workspace.insert(subject, rule);
            }
        }
    }

    fn remove(&mut self, scope: PolicyScope, subject: &str) -> Option<ScopedRule> {
        match scope {
            PolicyScope::Tag => self.tag.remove(subject),
            PolicyScope::Workspace => self.workspace.remove(subject),
        }
    }

    pub fn get(&self, scope: PolicyScope, subject: &str) -> Option<&ScopedRule> {
        match scope {
            PolicyScope::Tag => self.tag.get(subject),
            PolicyScope::Workspace => self.workspace.get(subject),
        }
    }

    /// Deterministic priority order: tag rules first (by normalized subject),
    /// then workspace rules (by normalized subject).
    pub fn iter(&self) -> impl Iterator<Item = &ScopedRule> {
        self.tag.values().chain(self.workspace.values())
    }

    pub fn len(&self) -> usize {
        self.tag.len() + self.workspace.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tag.is_empty() && self.workspace.is_empty()
    }

    fn matching(&self, facts: &SessionFacts) -> Vec<&ScopedRule> {
        self.iter()
            .filter(|rule| rule.matches(facts))
            .collect::<Vec<_>>()
    }
}

impl ScopedRule {
    fn matches(&self, facts: &SessionFacts) -> bool {
        match self.scope {
            PolicyScope::Tag => facts
                .tags
                .iter()
                .any(|tag| normalize_tag_loose(tag) == self.subject),
            PolicyScope::Workspace => {
                let workspace_key = normalize_workspace(&facts.workspace_key);
                if !workspace_key.is_empty() && workspace_key == self.subject {
                    return true;
                }
                facts.cwd.as_deref().is_some_and(|cwd| {
                    let cwd = normalize_workspace(cwd);
                    !cwd.is_empty() && cwd == self.subject
                })
            }
        }
    }
}

/// Session identity facts used to match workspace and tag rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SessionFacts {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub workspace_key: String,
    pub cwd: Option<String>,
    pub tags: Vec<String>,
}

impl SessionFacts {
    pub fn empty(canonical_id: &str) -> Self {
        Self {
            canonical_id: canonical_id.to_string(),
            ..Self::default()
        }
    }

    pub fn from_row(row: &SessionRow, tags: Vec<String>) -> Self {
        Self {
            canonical_id: row.global_id.clone(),
            provider: row.provider.clone(),
            session_id: row.session_id.clone(),
            workspace_key: row.workspace_key.clone(),
            cwd: row.cwd.clone(),
            tags,
        }
    }
}

/// One layer that matched a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MatchedLayer {
    pub scope: &'static str,
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    pub fields: PolicyFields,
}

/// Which layer supplied one effective field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldDecision {
    pub value: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One candidate value for a conflicting field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PolicyCandidate {
    pub scope: &'static str,
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    pub value: String,
}

/// An explained disagreement between matching policy layers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PolicyConflict {
    pub field: String,
    pub winner: PolicyCandidate,
    pub overridden: Vec<PolicyCandidate>,
    pub resolution: String,
}

/// Full deterministic explanation for one resolved policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PolicyExplanation {
    pub priority: Vec<&'static str>,
    pub matched: Vec<MatchedLayer>,
    pub fields: BTreeMap<String, FieldDecision>,
    pub conflicts: Vec<PolicyConflict>,
}

fn priority_labels() -> Vec<&'static str> {
    vec!["session", "tag", "workspace", "account", "default"]
}

#[derive(Clone)]
struct ResolvedLayer {
    scope: &'static str,
    subject: String,
    revision: Option<u64>,
    fields: PolicyFields,
}

impl ResolvedLayer {
    fn matched(&self) -> MatchedLayer {
        MatchedLayer {
            scope: self.scope,
            subject: self.subject.clone(),
            revision: self.revision,
            fields: self.fields.clone(),
        }
    }
}

#[derive(Clone)]
struct Candidate<T> {
    scope: &'static str,
    subject: String,
    revision: Option<u64>,
    value: T,
}

impl<T: ToString> Candidate<T> {
    fn summary(&self) -> PolicyCandidate {
        PolicyCandidate {
            scope: self.scope,
            subject: self.subject.clone(),
            revision: self.revision,
            value: self.value.to_string(),
        }
    }
}

fn source_label(scope: &str, subject: &str) -> String {
    match scope {
        "session" | "tag" | "workspace" => format!("{scope}:{subject}"),
        other => other.to_string(),
    }
}

fn candidates<T: Clone>(
    layers: &[ResolvedLayer],
    accessor: impl Fn(&PolicyFields) -> Option<T>,
) -> Vec<Candidate<T>> {
    let mut candidates = Vec::new();
    for layer in layers {
        if let Some(value) = accessor(&layer.fields) {
            candidates.push(Candidate {
                scope: layer.scope,
                subject: layer.subject.clone(),
                revision: layer.revision,
                value,
            });
        }
    }
    candidates
}

struct FieldOutcome<T> {
    value: T,
    decision: FieldDecision,
    conflict: Option<PolicyConflict>,
}

fn resolve_field<T>(
    field: &str,
    candidates: Vec<Candidate<T>>,
    default: T,
    is_floor: impl Fn(&T) -> bool,
    floor_resolution: &str,
) -> FieldOutcome<T>
where
    T: Clone + PartialEq + ToString,
{
    if candidates.is_empty() {
        return FieldOutcome {
            value: default.clone(),
            decision: FieldDecision {
                value: default.to_string(),
                source: "default".to_string(),
                note: None,
            },
            conflict: None,
        };
    }
    let floor_index = candidates
        .iter()
        .position(|candidate| is_floor(&candidate.value));
    let winner_index = floor_index.unwrap_or(0);
    let winner = candidates[winner_index].clone();
    let overridden = candidates
        .iter()
        .enumerate()
        .filter(|(index, candidate)| *index != winner_index && candidate.value != winner.value)
        .map(|(_, candidate)| candidate.clone())
        .collect::<Vec<_>>();
    let (note, conflict) = if overridden.is_empty() {
        (None, None)
    } else if floor_index.is_some() {
        let note = floor_resolution.to_string();
        let conflict = PolicyConflict {
            field: field.to_string(),
            winner: winner.summary(),
            overridden: overridden.iter().map(Candidate::summary).collect(),
            resolution: note.clone(),
        };
        (Some(note), Some(conflict))
    } else {
        let note = "highest-priority layer wins (session > tag > workspace > account > default)"
            .to_string();
        let conflict = PolicyConflict {
            field: field.to_string(),
            winner: winner.summary(),
            overridden: overridden.iter().map(Candidate::summary).collect(),
            resolution: note.clone(),
        };
        (Some(note), Some(conflict))
    };
    FieldOutcome {
        value: winner.value.clone(),
        decision: FieldDecision {
            value: winner.value.to_string(),
            source: source_label(winner.scope, &winner.subject),
            note,
        },
        conflict,
    }
}

/// Resolve one effective policy from explicit session override, scoped rules,
/// and account defaults. All layers are matched in memory; callers load rule
/// and tag facts once per operation.
pub fn resolve_layers(
    stored: Option<&StoredPolicy>,
    rules: &ScopedRules,
    facts: &SessionFacts,
    account: AccountPolicy,
) -> EffectivePolicy {
    let mut layers = Vec::new();
    if let Some(stored) = stored {
        let subject = if facts.canonical_id.is_empty() {
            stored.canonical_id.clone()
        } else {
            facts.canonical_id.clone()
        };
        layers.push(ResolvedLayer {
            scope: "session",
            subject,
            revision: Some(stored.revision),
            fields: stored.fields.clone(),
        });
    }
    for rule in rules.matching(facts) {
        layers.push(ResolvedLayer {
            scope: rule.scope.as_str(),
            subject: rule.subject.clone(),
            revision: Some(rule.revision),
            fields: rule.fields.clone(),
        });
    }
    if account.attachments == Attachments::Strip {
        layers.push(ResolvedLayer {
            scope: "account",
            subject: "account".to_string(),
            revision: None,
            fields: PolicyFields {
                attachments: Some(Attachments::Strip),
                ..PolicyFields::default()
            },
        });
    }

    let sync = resolve_field(
        "sync",
        candidates(&layers, |fields| fields.sync.clone()),
        SyncMode::EncryptedCloud,
        |value| matches!(value, SyncMode::LocalOnly),
        "local-only is a privacy floor and cannot be loosened by another policy layer",
    );
    let placement = resolve_field(
        "placement",
        candidates(&layers, |fields| fields.placement),
        Placement::Evictable,
        |_| false,
        "",
    );
    let auto_sync = resolve_field(
        "auto_sync",
        candidates(&layers, |fields| fields.auto_sync),
        true,
        |_| false,
        "",
    );
    let retention = resolve_field(
        "retention",
        candidates(&layers, |fields| fields.retention),
        Retention::Keep,
        |value| *value == Retention::Forever,
        "retention forever is a protection floor and cannot be shortened or disabled",
    );
    let versioning = resolve_field(
        "versioning",
        candidates(&layers, |fields| fields.versioning),
        false,
        |_| false,
        "",
    );
    let attachments = resolve_field(
        "attachments",
        candidates(&layers, |fields| fields.attachments),
        Attachments::Include,
        |value| *value == Attachments::Strip,
        "attachment strip is a privacy floor and cannot be loosened by another policy layer",
    );

    let mut reasons = Vec::new();
    if account.attachments == Attachments::Strip {
        match stored.and_then(|stored| stored.fields.attachments) {
            Some(Attachments::Strip) => {}
            Some(Attachments::Include) => reasons.push(
                "account attachment policy strips attachments; a session override cannot loosen it"
                    .to_string(),
            ),
            None => reasons.push("account attachment policy strips attachments".to_string()),
        }
    }
    let mut fields = BTreeMap::new();
    let mut conflicts = Vec::new();
    macro_rules! finish {
        ($field:expr, $outcome:expr) => {{
            let outcome = $outcome;
            fields.insert($field.to_string(), outcome.decision);
            if let Some(conflict) = outcome.conflict {
                reasons.push(format!(
                    "{}: {} from {} overrides {}",
                    conflict.field,
                    conflict.winner.value,
                    source_label(conflict.winner.scope, &conflict.winner.subject),
                    conflict
                        .overridden
                        .iter()
                        .map(|candidate| format!(
                            "{} ({})",
                            candidate.value,
                            source_label(candidate.scope, &candidate.subject)
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                conflicts.push(conflict);
            }
            outcome.value
        }};
    }
    let sync_value = finish!("sync", sync);
    let placement_value = finish!("placement", placement);
    let auto_sync_value = finish!("auto_sync", auto_sync);
    let retention_value = finish!("retention", retention);
    let versioning_value = finish!("versioning", versioning);
    let attachments_value = finish!("attachments", attachments);
    let matched = layers.iter().map(ResolvedLayer::matched).collect();
    EffectivePolicy {
        sync: sync_value,
        placement: placement_value,
        auto_sync: auto_sync_value,
        retention: retention_value,
        versioning: versioning_value,
        attachments: attachments_value,
        reasons,
        explanation: PolicyExplanation {
            priority: priority_labels(),
            matched,
            fields,
            conflicts,
        },
    }
}

/// A snapshot of all policy layers for one operation. Rules, stored
/// overrides, and session tag/workspace facts are read once so scans never
/// issue one query per session.
#[derive(Debug, Clone)]
pub struct PolicySnapshot {
    account: AccountPolicy,
    stored: BTreeMap<String, StoredPolicy>,
    rules: ScopedRules,
    facts: BTreeMap<String, SessionFacts>,
}

impl PolicySnapshot {
    /// Load every local session's facts plus stored overrides and rules.
    pub fn load(conn: &Connection, account: AccountPolicy) -> Result<Self> {
        ensure_schema(conn)?;
        if !archive_ready(conn)? {
            return Self::load_for_rows(conn, account, &[]);
        }
        let rows = store::list_session_rows(conn, None, None, None)?;
        Self::load_for_rows(conn, account, &rows)
    }

    /// Load stored overrides and rules plus facts for the supplied rows.
    pub fn load_for_rows(
        conn: &Connection,
        account: AccountPolicy,
        rows: &[SessionRow],
    ) -> Result<Self> {
        ensure_schema(conn)?;
        let stored = load_all_stored(conn)?
            .into_iter()
            .map(|stored| (stored.canonical_id.clone(), stored))
            .collect();
        let rules = load_rules(conn)?;
        let facts = facts_for_rows(conn, rows)?;
        Ok(Self {
            account,
            stored,
            rules,
            facts,
        })
    }

    /// Load only one canonical session's override and facts (single-session
    /// reads and offload).
    pub fn load_for_canonical(
        conn: &Connection,
        account: AccountPolicy,
        canonical_id: &str,
    ) -> Result<Self> {
        ensure_schema(conn)?;
        let stored = load_stored(conn, canonical_id)?
            .into_iter()
            .map(|stored| (stored.canonical_id.clone(), stored))
            .collect();
        let rules = load_rules(conn)?;
        let fact = facts_for_canonical(conn, canonical_id)?;
        let mut facts = BTreeMap::new();
        facts.insert(canonical_id.to_string(), fact);
        Ok(Self {
            account,
            stored,
            rules,
            facts,
        })
    }

    pub fn resolve(&self, canonical_id: &str) -> EffectivePolicy {
        match self.facts.get(canonical_id) {
            Some(facts) => resolve_layers(
                self.stored.get(canonical_id),
                &self.rules,
                facts,
                self.account,
            ),
            None => {
                let facts = SessionFacts::empty(canonical_id);
                resolve_layers(
                    self.stored.get(canonical_id),
                    &self.rules,
                    &facts,
                    self.account,
                )
            }
        }
    }

    pub fn resolve_with_rules(&self, rules: &ScopedRules, canonical_id: &str) -> EffectivePolicy {
        match self.facts.get(canonical_id) {
            Some(facts) => {
                resolve_layers(self.stored.get(canonical_id), rules, facts, self.account)
            }
            None => {
                let facts = SessionFacts::empty(canonical_id);
                resolve_layers(self.stored.get(canonical_id), rules, &facts, self.account)
            }
        }
    }

    pub fn stored(&self, canonical_id: &str) -> Option<&StoredPolicy> {
        self.stored.get(canonical_id)
    }

    pub fn facts(&self) -> &BTreeMap<String, SessionFacts> {
        &self.facts
    }

    pub fn rules(&self) -> &ScopedRules {
        &self.rules
    }

    pub fn account(&self) -> AccountPolicy {
        self.account
    }

    /// Every canonical id known through local session rows or stored overrides.
    pub fn canonical_ids(&self) -> impl Iterator<Item = &String> {
        let mut ids = self
            .facts
            .keys()
            .chain(self.stored.keys())
            .collect::<Vec<_>>();
        ids.sort();
        ids.dedup();
        ids.into_iter()
    }

    /// Effective policy for every known canonical id.
    pub fn effective_map(&self) -> BTreeMap<String, EffectivePolicy> {
        self.canonical_ids()
            .map(|canonical_id| (canonical_id.clone(), self.resolve(canonical_id)))
            .collect()
    }
}

/// One stored override row, including the canonical-id to native id mapping that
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
    /// Deterministic source, layer match, and conflict explanation.
    pub explanation: PolicyExplanation,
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
        );
        CREATE TABLE IF NOT EXISTS studio.studio_drive_policy_rules (
            scope       TEXT NOT NULL,
            subject     TEXT NOT NULL,
            sync_mode   TEXT,
            placement   TEXT,
            auto_sync   INTEGER,
            retention   TEXT,
            versioning  INTEGER,
            attachments TEXT,
            revision    INTEGER NOT NULL,
            updated_at  TEXT NOT NULL,
            PRIMARY KEY (scope, subject)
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

fn parse_policy_fields(
    sync: Option<String>,
    placement: Option<String>,
    auto_sync: Option<i64>,
    retention: Option<String>,
    versioning: Option<i64>,
    attachments: Option<String>,
) -> Result<PolicyFields> {
    Ok(PolicyFields {
        sync: sync.as_deref().map(SyncMode::from_str).transpose()?,
        placement: placement.as_deref().map(Placement::from_str).transpose()?,
        auto_sync: auto_sync.map(|value| value != 0),
        retention: retention.as_deref().map(Retention::from_str).transpose()?,
        versioning: versioning.map(|value| value != 0),
        attachments: attachments
            .as_deref()
            .map(Attachments::from_str)
            .transpose()?,
    })
}

struct RawRule {
    scope: String,
    subject: String,
    sync: Option<String>,
    placement: Option<String>,
    auto_sync: Option<i64>,
    retention: Option<String>,
    versioning: Option<i64>,
    attachments: Option<String>,
    revision: i64,
    updated_at: String,
}

fn raw_rule(conn: &Connection, scope: PolicyScope, subject: &str) -> Result<Option<ScopedRule>> {
    let raw = conn
        .query_row(
            "SELECT scope, subject, sync_mode, placement, auto_sync, retention,
                    versioning, attachments, revision, updated_at
             FROM studio.studio_drive_policy_rules
             WHERE scope = ?1 AND subject = ?2",
            params![scope.as_str(), subject],
            |row| {
                Ok(RawRule {
                    scope: row.get(0)?,
                    subject: row.get(1)?,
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
        .context("failed to read a drive policy rule")?;
    raw.map(rule_from_raw).transpose()
}

fn rule_from_raw(raw: RawRule) -> Result<ScopedRule> {
    let scope = PolicyScope::from_str(&raw.scope)
        .with_context(|| format!("stored policy rule scope `{}` is invalid", raw.scope))?;
    let subject = normalize_rule_subject(scope, &raw.subject)?;
    let fields = parse_policy_fields(
        raw.sync,
        raw.placement,
        raw.auto_sync,
        raw.retention,
        raw.versioning,
        raw.attachments,
    )?;
    Ok(ScopedRule {
        scope,
        subject,
        fields,
        revision: u64::try_from(raw.revision).context("drive policy rule revision is negative")?,
        updated_at: raw.updated_at,
    })
}

/// Every stored workspace and tag rule in deterministic priority order.
pub fn load_all_rules(conn: &Connection) -> Result<Vec<ScopedRule>> {
    ensure_schema(conn)?;
    let mut statement = conn
        .prepare(
            "SELECT scope, subject, sync_mode, placement, auto_sync, retention,
                    versioning, attachments, revision, updated_at
             FROM studio.studio_drive_policy_rules
             ORDER BY CASE scope WHEN 'tag' THEN 0 ELSE 1 END, subject",
        )
        .context("failed to prepare the drive policy rule listing")?;
    let rows = statement
        .query_map([], |row| {
            Ok(RawRule {
                scope: row.get(0)?,
                subject: row.get(1)?,
                sync: row.get(2)?,
                placement: row.get(3)?,
                auto_sync: row.get(4)?,
                retention: row.get(5)?,
                versioning: row.get(6)?,
                attachments: row.get(7)?,
                revision: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })
        .context("failed to query drive policy rules")?
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("failed to read a drive policy rule row")?;
    rows.into_iter().map(rule_from_raw).collect()
}

/// Load all workspace and tag rules indexed by scope and normalized subject.
pub fn load_rules(conn: &Connection) -> Result<ScopedRules> {
    let mut rules = ScopedRules::default();
    for rule in load_all_rules(conn)? {
        rules.insert(rule);
    }
    Ok(rules)
}

/// List rules with optional scope/subject filters. Empty filters are rejected
/// by normalization instead of matching every rule.
pub fn list_rules(
    conn: &Connection,
    scope: Option<PolicyScope>,
    subject: Option<&str>,
) -> Result<Vec<ScopedRule>> {
    ensure_schema(conn)?;
    let normalized = match (scope, subject) {
        (Some(scope), Some(subject)) => Some((scope, normalize_rule_subject(scope, subject)?)),
        (Some(_), None) => None,
        (None, Some(_)) => bail!("`subject` filter requires `scope` (tag or workspace)"),
        (None, None) => None,
    };
    Ok(load_all_rules(conn)?
        .into_iter()
        .filter(|rule| scope.is_none_or(|scope| rule.scope == scope))
        .filter(|rule| match &normalized {
            Some((scope, subject)) => rule.scope == *scope && rule.subject == *subject,
            None => true,
        })
        .collect())
}

fn write_rule(
    conn: &Connection,
    scope: PolicyScope,
    subject: &str,
    update: PolicyFields,
    expected: u64,
) -> Result<ScopedRule> {
    ensure!(
        !update.is_empty(),
        "a policy update must set at least one field"
    );
    let update = update.validated()?;
    let current = raw_rule(conn, scope, subject)?;
    let current_revision = current.as_ref().map(|rule| rule.revision).unwrap_or(0);
    ensure!(
        current_revision == expected,
        "rule revision conflict for `{scope}:{subject}`: expected {expected}, current {current_revision}"
    );
    let base = current.map(|rule| rule.fields).unwrap_or_default();
    let merged = merge(&base, &update).validated()?;
    let next_revision = current_revision
        .checked_add(1)
        .context("drive policy rule revision overflow")?;
    let revision =
        i64::try_from(next_revision).context("drive policy rule revision is too large")?;
    let updated_at = crate::cloud::now_rfc3339();
    let expected_column = i64::try_from(expected).context("rule revision is too large")?;
    let (sync, placement, auto_sync, retention, versioning, attachments) = columns(&merged);
    let changed = conn
        .execute(
            "INSERT INTO studio.studio_drive_policy_rules
             (scope, subject, sync_mode, placement, auto_sync, retention,
              versioning, attachments, revision, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(scope, subject) DO UPDATE SET
                 sync_mode = excluded.sync_mode,
                 placement = excluded.placement,
                 auto_sync = excluded.auto_sync,
                 retention = excluded.retention,
                 versioning = excluded.versioning,
                 attachments = excluded.attachments,
                 revision = excluded.revision,
                 updated_at = excluded.updated_at
             WHERE revision = ?11",
            params![
                scope.as_str(),
                subject,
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
        .context("failed to persist the drive policy rule")?;
    ensure!(
        changed == 1,
        "rule revision conflict for `{scope}:{subject}`: expected {expected}, another writer moved it"
    );
    Ok(ScopedRule {
        scope,
        subject: subject.to_string(),
        fields: merged,
        revision: next_revision,
        updated_at,
    })
}

fn remove_rule(
    conn: &Connection,
    scope: PolicyScope,
    subject: &str,
    expected: u64,
) -> Result<ScopedRule> {
    let current = raw_rule(conn, scope, subject)?
        .with_context(|| format!("policy rule `{scope}:{subject}` was not found"))?;
    ensure!(
        current.revision == expected,
        "rule revision conflict for `{scope}:{subject}`: expected {expected}, current {}",
        current.revision
    );
    let expected_column = i64::try_from(expected).context("rule revision is too large")?;
    let changed = conn
        .execute(
            "DELETE FROM studio.studio_drive_policy_rules
             WHERE scope = ?1 AND subject = ?2 AND revision = ?3",
            params![scope.as_str(), subject, expected_column],
        )
        .context("failed to delete the drive policy rule")?;
    ensure!(
        changed == 1,
        "rule revision conflict for `{scope}:{subject}`: expected {expected}, another writer moved it"
    );
    Ok(current)
}

/// Store a scoped rule with compare-and-swap on `expected` (0 creates).
pub fn save_rule(
    conn: &Connection,
    scope: PolicyScope,
    subject: &str,
    update: PolicyFields,
    expected: u64,
) -> Result<ScopedRule> {
    ensure_schema(conn)?;
    let subject = normalize_rule_subject(scope, subject)?;
    let transaction = conn
        .unchecked_transaction()
        .context("failed to begin the drive policy rule transaction")?;
    let saved = write_rule(&transaction, scope, &subject, update, expected)?;
    transaction
        .commit()
        .context("failed to commit the drive policy rule transaction")?;
    Ok(saved)
}

/// Delete a scoped rule with compare-and-swap on `expected`.
pub fn delete_rule(
    conn: &Connection,
    scope: PolicyScope,
    subject: &str,
    expected: u64,
) -> Result<ScopedRule> {
    ensure_schema(conn)?;
    let subject = normalize_rule_subject(scope, subject)?;
    let transaction = conn
        .unchecked_transaction()
        .context("failed to begin the drive policy rule transaction")?;
    let removed = remove_rule(&transaction, scope, &subject, expected)?;
    transaction
        .commit()
        .context("failed to commit the drive policy rule transaction")?;
    Ok(removed)
}

/// True when the archive schema has been initialized. Studio revision stores
/// can be opened without the archive (tests and frozen-only homes); scoped
/// tag/workspace rules simply have no session facts to match in that case.
fn archive_ready(conn: &Connection) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM sqlite_master
             WHERE (type = 'view' OR type = 'table') AND name = 'sessions_native'
         )",
        [],
        |row| row.get(0),
    )
    .context("failed to inspect the archive schema")
}

fn facts_for_rows(
    conn: &Connection,
    rows: &[SessionRow],
) -> Result<BTreeMap<String, SessionFacts>> {
    if rows.is_empty() {
        return Ok(BTreeMap::new());
    }
    let keys = rows
        .iter()
        .map(|row| (row.provider.clone(), row.session_id.clone()))
        .collect::<Vec<_>>();
    let mut tags = store::tags_for_sessions(conn, &keys)?;
    let mut facts = BTreeMap::new();
    for row in rows {
        let row_tags = tags
            .remove(&(row.provider.clone(), row.session_id.clone()))
            .unwrap_or_default();
        facts.insert(row.global_id.clone(), SessionFacts::from_row(row, row_tags));
    }
    Ok(facts)
}

fn facts_for_canonical(conn: &Connection, canonical_id: &str) -> Result<SessionFacts> {
    if !archive_ready(conn)? {
        return Ok(SessionFacts::empty(canonical_id));
    }
    let Some(row) = store::session_row_by_global_id(conn, canonical_id)? else {
        return Ok(SessionFacts::empty(canonical_id));
    };
    let key = (row.provider.clone(), row.session_id.clone());
    let mut tags = store::tags_for_sessions(conn, std::slice::from_ref(&key))?;
    let row_tags = tags.remove(&key).unwrap_or_default();
    Ok(SessionFacts::from_row(&row, row_tags))
}

const MAX_IMPACT_SESSIONS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldChange {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImpactedSession {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub workspace_key: String,
    pub cwd: Option<String>,
    pub tags: Vec<String>,
    pub changed: bool,
    pub before: BTreeMap<String, String>,
    pub after: BTreeMap<String, String>,
    pub changes: BTreeMap<String, FieldChange>,
    pub conflicts: Vec<PolicyConflict>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleImpact {
    pub matched_sessions: usize,
    pub changed_sessions: usize,
    pub unchanged_sessions: usize,
    pub newly_uploadable: usize,
    pub newly_auto_upload: usize,
    pub sessions_truncated: bool,
    pub sessions: Vec<ImpactedSession>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RulePreflight {
    pub action: &'static str,
    pub scope: PolicyScope,
    pub subject: String,
    pub expected: u64,
    pub current_revision: u64,
    pub next_revision: u64,
    #[serde(rename = "policy", skip_serializing_if = "Option::is_none")]
    pub proposed: Option<PolicyFields>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_policy: Option<PolicyFields>,
    pub digest: String,
    pub impact: RuleImpact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleAction {
    Set,
    Delete,
}

impl RuleAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Delete => "delete",
        }
    }
}

fn policy_summary(effective: &EffectivePolicy) -> BTreeMap<String, String> {
    let mut summary = BTreeMap::new();
    summary.insert("sync".to_string(), effective.sync.to_string());
    summary.insert("placement".to_string(), effective.placement.to_string());
    summary.insert("auto_sync".to_string(), effective.auto_sync.to_string());
    summary.insert("retention".to_string(), effective.retention.to_string());
    summary.insert("versioning".to_string(), effective.versioning.to_string());
    summary.insert("attachments".to_string(), effective.attachments.to_string());
    summary
}

fn compute_rule_preflight(
    conn: &Connection,
    account: AccountPolicy,
    action: RuleAction,
    scope: PolicyScope,
    subject: &str,
    update: PolicyFields,
    expected: u64,
) -> Result<RulePreflight> {
    ensure_schema(conn)?;
    let current = raw_rule(conn, scope, subject)?;
    let current_revision = current.as_ref().map(|rule| rule.revision).unwrap_or(0);
    match action {
        RuleAction::Set => {
            ensure!(
                !update.is_empty(),
                "a policy update must set at least one field"
            );
            ensure!(
                expected == current_revision,
                "rule revision conflict for `{scope}:{subject}`: expected {expected}, current {current_revision}"
            );
        }
        RuleAction::Delete => {
            let existing = current
                .as_ref()
                .with_context(|| format!("policy rule `{scope}:{subject}` was not found"))?;
            ensure!(
                expected == existing.revision,
                "rule revision conflict for `{scope}:{subject}`: expected {expected}, current {}",
                existing.revision
            );
        }
    }
    let (proposed, previous_policy, next_revision) = match action {
        RuleAction::Set => {
            let base = current
                .as_ref()
                .map(|rule| rule.fields.clone())
                .unwrap_or_default();
            let merged = merge(&base, &update).validated()?;
            let next = current_revision
                .checked_add(1)
                .context("drive policy rule revision overflow")?;
            (Some(merged), None, next)
        }
        RuleAction::Delete => (None, current.as_ref().map(|rule| rule.fields.clone()), 0),
    };

    let snapshot = PolicySnapshot::load(conn, account)?;
    let mut rules_after = snapshot.rules().clone();
    match action {
        RuleAction::Set => {
            rules_after.insert(ScopedRule {
                scope,
                subject: subject.to_string(),
                fields: proposed
                    .clone()
                    .context("proposed policy rule fields are missing")?,
                revision: next_revision,
                updated_at: String::new(),
            });
        }
        RuleAction::Delete => {
            rules_after.remove(scope, subject);
        }
    }

    let mut matched_sessions = 0usize;
    let mut changed_sessions = 0usize;
    let mut newly_uploadable = 0usize;
    let mut newly_auto_upload = 0usize;
    let mut sessions_truncated = false;
    let mut sessions = Vec::new();
    let mut digest_sessions = Vec::new();
    for (canonical_id, facts) in snapshot.facts() {
        let stored = snapshot.stored(canonical_id);
        let before = resolve_layers(stored, snapshot.rules(), facts, account);
        let after = resolve_layers(stored, &rules_after, facts, account);
        let before_summary = policy_summary(&before);
        let after_summary = policy_summary(&after);
        let mut changes = BTreeMap::new();
        for (field, from) in &before_summary {
            if let Some(to) = after_summary.get(field) {
                if from != to {
                    changes.insert(
                        field.clone(),
                        FieldChange {
                            from: from.clone(),
                            to: to.clone(),
                        },
                    );
                }
            }
        }
        let matched = match action {
            RuleAction::Set => after
                .explanation
                .matched
                .iter()
                .any(|layer| layer.scope == scope.as_str() && layer.subject == subject),
            RuleAction::Delete => before
                .explanation
                .matched
                .iter()
                .any(|layer| layer.scope == scope.as_str() && layer.subject == subject),
        };
        if matched {
            matched_sessions += 1;
            if !changes.is_empty() {
                changed_sessions += 1;
            }
            if !before.may_upload() && after.may_upload() {
                newly_uploadable += 1;
            }
            if !before.auto_upload() && after.auto_upload() {
                newly_auto_upload += 1;
            }
            if sessions.len() < MAX_IMPACT_SESSIONS {
                sessions.push(ImpactedSession {
                    canonical_id: canonical_id.clone(),
                    provider: facts.provider.clone(),
                    session_id: facts.session_id.clone(),
                    workspace_key: facts.workspace_key.clone(),
                    cwd: facts.cwd.clone(),
                    tags: facts.tags.clone(),
                    changed: !changes.is_empty(),
                    before: before_summary.clone(),
                    after: after_summary.clone(),
                    changes,
                    conflicts: after.explanation.conflicts.clone(),
                });
            } else {
                sessions_truncated = true;
            }
        }
        let mut sorted_tags = facts.tags.clone();
        sorted_tags.sort();
        sorted_tags.dedup();
        digest_sessions.push(serde_json::json!({
            "canonical_id": canonical_id,
            "workspace_key": facts.workspace_key,
            "cwd": facts.cwd,
            "tags": sorted_tags,
            "stored_revision": stored.map(|stored| stored.revision),
            "stored_fields": stored.map(|stored| &stored.fields),
            "before": before_summary,
            "after": after_summary,
        }));
    }

    let digest_material = serde_json::json!({
        "version": 1,
        "action": action.as_str(),
        "scope": scope.as_str(),
        "subject": subject,
        "expected": expected,
        "current_revision": current_revision,
        "proposed": proposed,
        "previous_policy": previous_policy,
        "account_attachments": account.attachments.to_string(),
        "rules": snapshot.rules().iter().collect::<Vec<_>>(),
        "sessions": digest_sessions,
    });
    let digest = crate::session::attachment_hash(
        &serde_json::to_vec(&digest_material)
            .context("failed to encode the drive policy rule preview state")?,
    );

    Ok(RulePreflight {
        action: action.as_str(),
        scope,
        subject: subject.to_string(),
        expected,
        current_revision,
        next_revision,
        proposed,
        previous_policy,
        digest,
        impact: RuleImpact {
            matched_sessions,
            changed_sessions,
            unchanged_sessions: matched_sessions - changed_sessions,
            newly_uploadable,
            newly_auto_upload,
            sessions_truncated,
            sessions,
        },
    })
}

/// Preview the impact of creating or updating a workspace/tag rule.
pub fn preview_rule_set(
    conn: &Connection,
    account: AccountPolicy,
    scope: PolicyScope,
    subject: &str,
    update: PolicyFields,
    expected: u64,
) -> Result<RulePreflight> {
    let subject = normalize_rule_subject(scope, subject)?;
    compute_rule_preflight(
        conn,
        account,
        RuleAction::Set,
        scope,
        &subject,
        update,
        expected,
    )
}

/// Preview the impact of deleting a workspace/tag rule.
pub fn preview_rule_delete(
    conn: &Connection,
    account: AccountPolicy,
    scope: PolicyScope,
    subject: &str,
    expected: u64,
) -> Result<RulePreflight> {
    let subject = normalize_rule_subject(scope, subject)?;
    compute_rule_preflight(
        conn,
        account,
        RuleAction::Delete,
        scope,
        &subject,
        PolicyFields::default(),
        expected,
    )
}

/// Apply a previewed rule set only when the preview digest and CAS revision
/// still match. The check and write share one immediate transaction.
pub fn apply_rule_set(
    conn: &Connection,
    account: AccountPolicy,
    scope: PolicyScope,
    subject: &str,
    update: PolicyFields,
    expected: u64,
    digest: &str,
) -> Result<RulePreflight> {
    ensure_schema(conn)?;
    let subject = normalize_rule_subject(scope, subject)?;
    let digest = digest.trim();
    ensure!(
        !digest.is_empty(),
        "`apply: true` requires the `preview` digest returned by a preview request"
    );
    let transaction =
        rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
            .context("failed to lock the archive for a drive policy rule update")?;
    let preflight = compute_rule_preflight(
        &transaction,
        account,
        RuleAction::Set,
        scope,
        &subject,
        update.clone(),
        expected,
    )?;
    ensure!(
        preflight.digest == digest,
        "policy rule preview is stale: the archive, tags, policies, or rules changed since the preview; run the preview again before applying"
    );
    let saved = write_rule(&transaction, scope, &subject, update, expected)?;
    ensure!(
        saved.revision == preflight.next_revision,
        "policy rule revision changed during apply"
    );
    transaction
        .commit()
        .context("failed to commit the drive policy rule update")?;
    Ok(preflight)
}

/// Apply a previewed rule deletion only when the preview digest and CAS
/// revision still match.
pub fn apply_rule_delete(
    conn: &Connection,
    account: AccountPolicy,
    scope: PolicyScope,
    subject: &str,
    expected: u64,
    digest: &str,
) -> Result<RulePreflight> {
    ensure_schema(conn)?;
    let subject = normalize_rule_subject(scope, subject)?;
    let digest = digest.trim();
    ensure!(
        !digest.is_empty(),
        "`apply: true` requires the `preview` digest returned by a preview request"
    );
    let transaction =
        rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
            .context("failed to lock the archive for a drive policy rule deletion")?;
    let preflight = compute_rule_preflight(
        &transaction,
        account,
        RuleAction::Delete,
        scope,
        &subject,
        PolicyFields::default(),
        expected,
    )?;
    ensure!(
        preflight.digest == digest,
        "policy rule preview is stale: the archive, tags, policies, or rules changed since the preview; run the preview again before applying"
    );
    let removed = remove_rule(&transaction, scope, &subject, expected)?;
    ensure!(
        removed.revision == preflight.current_revision,
        "policy rule revision changed during apply"
    );
    transaction
        .commit()
        .context("failed to commit the drive policy rule deletion")?;
    Ok(preflight)
}

/// Resolve one effective policy from an optional stored override with no
/// scoped rules (session + account layers only). Prefer [`PolicySnapshot`] or
/// [`resolve_layers`] wherever workspace/tag rules may exist.
pub fn resolve_stored(stored: Option<&StoredPolicy>, account: AccountPolicy) -> EffectivePolicy {
    let facts = SessionFacts {
        canonical_id: stored
            .map(|stored| stored.canonical_id.clone())
            .unwrap_or_default(),
        ..SessionFacts::default()
    };
    resolve_layers(stored, &ScopedRules::default(), &facts, account)
}

/// Resolve the effective policy for a canonical session including workspace
/// and tag rules and the session's current tags.
pub fn effective(
    conn: &Connection,
    canonical_id: &str,
    account: AccountPolicy,
) -> Result<(Option<StoredPolicy>, EffectivePolicy)> {
    let snapshot = PolicySnapshot::load_for_canonical(conn, account, canonical_id)?;
    let stored = snapshot.stored(canonical_id).cloned();
    let effective = snapshot.resolve(canonical_id);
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
