//! L02: collections with multi-membership, smart conditions, and explained
//! rule conflicts. Rules are scoped to their owning collection only.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use chrono::{DateTime, Local, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::archive::store::{self, LibraryState, LibraryVisibility, SessionRow};

use super::{
    ensure_op, is_explicit_member, resolve_batch, resolve_session, session_json, state,
    tags_for_row, SessionRef, MAX_SCAN,
};
use crate::studio::parse_request;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RuleEffect {
    #[default]
    Include,
    Exclude,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RuleField {
    Provider,
    Workspace,
    RecordCount,
    Sync,
    Date,
    Tag,
}

impl RuleField {
    fn as_str(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Workspace => "workspace",
            Self::RecordCount => "record_count",
            Self::Sync => "sync",
            Self::Date => "date",
            Self::Tag => "tag",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RuleOp {
    Eq,
    In,
    Gt,
    Gte,
    Lt,
    Lte,
    Has,
    After,
    Before,
    On,
}

impl RuleOp {
    fn as_str(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::In => "in",
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::Has => "has",
            Self::After => "after",
            Self::Before => "before",
            Self::On => "on",
        }
    }
}

/// Rules are scoped to their owning collection. A global rule would need its
/// own precedence model next to library states, so it is rejected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RuleScope {
    #[default]
    Collection,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredRule {
    #[serde(default)]
    effect: RuleEffect,
    field: RuleField,
    op: RuleOp,
    value: Value,
    #[serde(default)]
    scope: RuleScope,
}

#[derive(Debug, Clone, Copy)]
enum Cmp {
    Eq,
    Gt,
    Gte,
    Lt,
    Lte,
}

#[derive(Debug, Clone, Copy)]
enum DateOp {
    After,
    Before,
    On,
}

#[derive(Debug, Clone)]
enum Condition {
    ProviderEq(String),
    ProviderIn(Vec<String>),
    WorkspaceEq(String),
    WorkspaceIn(Vec<String>),
    RecordCount(Cmp, i64),
    Sync { cloud: bool },
    Date(DateOp, DateTime<Utc>),
    Tag(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Rule {
    position: usize,
    effect: RuleEffect,
    raw: StoredRule,
    condition: Condition,
}

#[derive(Debug, Clone)]
pub(crate) struct Collection {
    pub(crate) id: String,
    pub(crate) name: String,
    name_key: String,
    description: String,
    created_at: String,
    updated_at: String,
    rules: Vec<Rule>,
}

#[derive(Debug)]
pub(crate) struct Membership {
    pub(crate) member: bool,
    pub(crate) explicit: bool,
    pub(crate) includes: Vec<usize>,
    pub(crate) unmatched: Vec<usize>,
    pub(crate) excludes: Vec<usize>,
    pub(crate) reason: String,
}

fn normalize_workspace(value: &str) -> String {
    value
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn value_string(value: &Value, field: &str) -> Result<String> {
    let text = value
        .as_str()
        .with_context(|| format!("rule `{field}` value must be a string"))?
        .trim();
    anyhow::ensure!(!text.is_empty(), "rule `{field}` value must not be empty");
    anyhow::ensure!(
        text.chars().count() <= 4096,
        "rule `{field}` value is too long"
    );
    anyhow::ensure!(
        !text.chars().any(char::is_control),
        "rule `{field}` value must not contain control characters"
    );
    Ok(text.to_string())
}

fn value_strings(value: &Value, field: &str) -> Result<Vec<String>> {
    let values = value
        .as_array()
        .with_context(|| format!("rule `{field}` value must be an array of strings"))?;
    anyhow::ensure!(
        !values.is_empty(),
        "rule `{field}` value must contain at least one entry"
    );
    anyhow::ensure!(
        values.len() <= 128,
        "rule `{field}` value accepts at most 128 entries"
    );
    values
        .iter()
        .map(|value| value_string(value, field))
        .collect()
}

fn compile_rule(stored: StoredRule, position: usize) -> Result<Rule> {
    let condition = match (stored.field, stored.op) {
        (RuleField::Provider, RuleOp::Eq) => {
            Condition::ProviderEq(value_string(&stored.value, "provider")?)
        }
        (RuleField::Provider, RuleOp::In) => {
            Condition::ProviderIn(value_strings(&stored.value, "provider")?)
        }
        (RuleField::Workspace, RuleOp::Eq) => {
            let value = normalize_workspace(&value_string(&stored.value, "workspace")?);
            anyhow::ensure!(
                !value.is_empty(),
                "rule `workspace` value must not be empty"
            );
            Condition::WorkspaceEq(value)
        }
        (RuleField::Workspace, RuleOp::In) => {
            let values = value_strings(&stored.value, "workspace")?
                .into_iter()
                .map(|value| normalize_workspace(&value))
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>();
            anyhow::ensure!(
                !values.is_empty(),
                "rule `workspace` value must contain at least one path"
            );
            Condition::WorkspaceIn(values)
        }
        (RuleField::RecordCount, op) => {
            let cmp = match op {
                RuleOp::Eq => Cmp::Eq,
                RuleOp::Gt => Cmp::Gt,
                RuleOp::Gte => Cmp::Gte,
                RuleOp::Lt => Cmp::Lt,
                RuleOp::Lte => Cmp::Lte,
                other => anyhow::bail!(
                    "rule field `record_count` does not support op `{}`",
                    other.as_str()
                ),
            };
            let count = stored
                .value
                .as_i64()
                .or_else(|| {
                    stored
                        .value
                        .as_u64()
                        .and_then(|value| i64::try_from(value).ok())
                })
                .with_context(|| "rule `record_count` value must be a non-negative integer")?;
            anyhow::ensure!(count >= 0, "rule `record_count` value must not be negative");
            Condition::RecordCount(cmp, count)
        }
        (RuleField::Sync, RuleOp::Eq) => {
            let value = value_string(&stored.value, "sync")?;
            let cloud = match value.to_ascii_lowercase().as_str() {
                "cloud" => true,
                "local" => false,
                "offloaded" => anyhow::bail!(
                    "rule `sync` value `offloaded` is not a library condition: offloaded sessions have no local archive row; use the offloaded session listing instead"
                ),
                other => anyhow::bail!(
                    "rule `sync` value `{other}` is invalid; use cloud or local"
                ),
            };
            Condition::Sync { cloud }
        }
        (RuleField::Date, op) => {
            let date_op = match op {
                RuleOp::After => DateOp::After,
                RuleOp::Before => DateOp::Before,
                RuleOp::On => DateOp::On,
                other => {
                    anyhow::bail!("rule field `date` does not support op `{}`", other.as_str())
                }
            };
            let text = value_string(&stored.value, "date")?;
            let timestamp = crate::time::parse_timestamp(&text).with_context(|| {
                format!("rule `date` value `{text}` is not a supported timestamp")
            })?;
            Condition::Date(date_op, timestamp)
        }
        (RuleField::Tag, RuleOp::Has) => {
            let tag = value_string(&stored.value, "tag")?;
            Condition::Tag(crate::archive::ops::normalize_tag(&tag)?)
        }
        (field, op) => anyhow::bail!(
            "rule field `{}` does not support op `{}`",
            field.as_str(),
            op.as_str()
        ),
    };
    Ok(Rule {
        position,
        effect: stored.effect,
        raw: stored,
        condition,
    })
}

fn compile_rules(stored: Vec<StoredRule>) -> Result<Vec<Rule>> {
    anyhow::ensure!(stored.len() <= 64, "a collection accepts at most 64 rules");
    stored
        .into_iter()
        .enumerate()
        .map(|(position, stored)| compile_rule(stored, position))
        .collect()
}

/// Validate collection rules received from cross-device sync and return the
/// canonical stored payload strings. Unknown fields, unsupported ops, and
/// out-of-range values fail before anything is written.
pub(super) fn validate_rules_for_sync(values: &[Value]) -> Result<Vec<String>> {
    anyhow::ensure!(values.len() <= 64, "a collection accepts at most 64 rules");
    let mut stored = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        let rule: StoredRule = serde_json::from_value(value.clone())
            .with_context(|| format!("rule {} is invalid", index + 1))?;
        stored.push(rule);
    }
    let _ = compile_rules(stored.clone())?;
    stored
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            serde_json::to_string(rule)
                .with_context(|| format!("failed to encode rule {}", index + 1))
        })
        .collect()
}

fn compare(actual: i64, cmp: Cmp, expected: i64) -> bool {
    match cmp {
        Cmp::Eq => actual == expected,
        Cmp::Gt => actual > expected,
        Cmp::Gte => actual >= expected,
        Cmp::Lt => actual < expected,
        Cmp::Lte => actual <= expected,
    }
}

fn activity(row: &SessionRow) -> Option<DateTime<Utc>> {
    row.ended_at
        .as_deref()
        .or(row.started_at.as_deref())
        .and_then(crate::time::parse_timestamp)
}

impl Rule {
    fn matches(&self, row: &SessionRow, tags: &[String]) -> bool {
        match &self.condition {
            Condition::ProviderEq(expected) => row.provider.eq_ignore_ascii_case(expected),
            Condition::ProviderIn(expected) => expected
                .iter()
                .any(|value| row.provider.eq_ignore_ascii_case(value)),
            Condition::WorkspaceEq(expected) => {
                row.workspace_key.eq_ignore_ascii_case(expected)
                    || row
                        .cwd
                        .as_deref()
                        .is_some_and(|cwd| normalize_workspace(cwd) == *expected)
            }
            Condition::WorkspaceIn(expected) => expected.iter().any(|value| {
                row.workspace_key.eq_ignore_ascii_case(value)
                    || row
                        .cwd
                        .as_deref()
                        .is_some_and(|cwd| normalize_workspace(cwd) == *value)
            }),
            Condition::RecordCount(cmp, expected) => compare(row.record_count, *cmp, *expected),
            Condition::Sync { cloud } => row.cloud_backed == *cloud,
            Condition::Date(op, expected) => activity(row).is_some_and(|actual| match op {
                DateOp::After => actual > *expected,
                DateOp::Before => actual < *expected,
                DateOp::On => {
                    actual.with_timezone(&Local).date_naive()
                        == expected.with_timezone(&Local).date_naive()
                }
            }),
            Condition::Tag(expected) => tags.iter().any(|tag| tag.eq_ignore_ascii_case(expected)),
        }
    }
}

/// Evaluate one session against one collection. Explicit membership and an
/// all-include-rules match are OR-ed; any matching exclude rule vetoes.
/// Exclusions always win, which is the privacy-preserving default.
pub(crate) fn evaluate(
    collection: &Collection,
    row: &SessionRow,
    tags: &[String],
    explicit: bool,
) -> Membership {
    let mut include_rules = Vec::new();
    let mut matched_includes = Vec::new();
    let mut excludes = Vec::new();
    for rule in &collection.rules {
        match rule.effect {
            RuleEffect::Include => {
                include_rules.push(rule.position);
                if rule.matches(row, tags) {
                    matched_includes.push(rule.position);
                }
            }
            RuleEffect::Exclude => {
                if rule.matches(row, tags) {
                    excludes.push(rule.position);
                }
            }
        }
    }
    let unmatched = include_rules
        .iter()
        .filter(|position| !matched_includes.contains(*position))
        .copied()
        .collect::<Vec<_>>();
    let include_match = !include_rules.is_empty() && unmatched.is_empty();
    let member = (explicit || include_match) && excludes.is_empty();
    let positions = |positions: &[usize]| {
        positions
            .iter()
            .map(|position| format!("rule {position}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let reason = if !excludes.is_empty() {
        if include_match || explicit {
            format!("{} excluded the session", positions(&excludes))
        } else {
            format!("{} matched", positions(&excludes))
        }
    } else if explicit && include_match {
        format!(
            "explicit membership plus all include rules matched ({})",
            positions(&matched_includes)
        )
    } else if explicit {
        "explicit membership".to_string()
    } else if include_match {
        format!(
            "all include rules matched ({})",
            positions(&matched_includes)
        )
    } else if include_rules.is_empty() {
        "no include rules and no explicit membership".to_string()
    } else {
        format!(
            "not all include rules matched; unmatched: {}",
            positions(&unmatched)
        )
    };
    Membership {
        member,
        explicit,
        includes: matched_includes,
        unmatched,
        excludes,
        reason,
    }
}

fn rule_json(rule: &Rule) -> Value {
    json!({
        "position": rule.position,
        "effect": rule.raw.effect,
        "field": rule.raw.field,
        "op": rule.raw.op,
        "value": rule.raw.value,
        "scope": rule.raw.scope,
    })
}

fn membership_json(membership: &Membership) -> Value {
    json!({
        "member": membership.member,
        "explicit": membership.explicit,
        "matched_includes": membership.includes,
        "unmatched_includes": membership.unmatched,
        "matched_excludes": membership.excludes,
        "reason": membership.reason,
    })
}

pub(super) fn load_all(conn: &Connection) -> Result<Vec<Collection>> {
    let mut collections = Vec::new();
    if !super::schema_ready(conn)? {
        return Ok(collections);
    }
    let mut indexes = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, name, name_key, description, created_at, updated_at
                 FROM studio_collections ORDER BY name_key",
            )
            .context("failed to prepare the collection listing")?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Collection {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    name_key: row.get(2)?,
                    description: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                    rules: Vec::new(),
                })
            })
            .context("failed to read the collection listing")?;
        for row in rows {
            let collection = row.context("failed to read a collection")?;
            indexes.insert(collection.id.clone(), collections.len());
            collections.push(collection);
        }
    }
    let mut stmt = conn
        .prepare(
            "SELECT collection_id, position, payload FROM studio_collection_rules
             ORDER BY collection_id, position",
        )
        .context("failed to prepare the collection rule listing")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .context("failed to read the collection rule listing")?;
    for row in rows {
        let (collection_id, position, payload) = row.context("failed to read a collection rule")?;
        let Some(index) = indexes.get(&collection_id).copied() else {
            anyhow::bail!("collection rule references unknown collection `{collection_id}`");
        };
        let stored: StoredRule = serde_json::from_str(&payload).with_context(|| {
            format!("collection `{collection_id}` rule {position} holds invalid JSON")
        })?;
        let position = usize::try_from(position).context("collection rule position is negative")?;
        collections[index]
            .rules
            .push(compile_rule(stored, position)?);
    }
    Ok(collections)
}

pub(crate) fn resolve(conn: &Connection, needle: &str) -> Result<Collection> {
    let needle = needle.trim();
    anyhow::ensure!(!needle.is_empty(), "collection must not be empty");
    let collections = load_all(conn)?;
    if let Some(collection) = collections
        .iter()
        .find(|collection| collection.id == needle)
    {
        return Ok(collection.clone());
    }
    let key = needle.to_lowercase();
    let matches: Vec<&Collection> = collections
        .iter()
        .filter(|collection| collection.name_key == key)
        .collect();
    if matches.is_empty() {
        anyhow::bail!("collection `{needle}` was not found");
    }
    if matches.len() == 1 {
        return Ok(Collection::clone(matches[0]));
    }
    anyhow::bail!("collection name `{needle}` is ambiguous; use its id")
}

pub(crate) fn explicit_members(conn: &Connection, collection_id: &str) -> Result<HashSet<String>> {
    let mut stmt = conn
        .prepare("SELECT session_id FROM studio_collection_sessions WHERE collection_id = ?1")
        .context("failed to prepare the explicit membership query")?;
    let rows = stmt
        .query_map([collection_id], |row| row.get::<_, String>(0))
        .context("failed to read explicit collection members")?;
    rows.collect::<std::result::Result<HashSet<_>, _>>()
        .context("failed to read an explicit collection member")
}

fn explicit_map_for_ids(
    conn: &Connection,
    global_ids: &[String],
) -> Result<HashMap<String, HashSet<String>>> {
    let mut memberships: HashMap<String, HashSet<String>> = HashMap::new();
    for chunk in global_ids.chunks(400) {
        let placeholders = (0..chunk.len())
            .map(|offset| format!("?{}", offset + 1))
            .collect::<Vec<_>>()
            .join(",");
        let mut stmt = conn
            .prepare(&format!(
                "SELECT collection_id, session_id FROM studio_collection_sessions
                 WHERE session_id IN ({placeholders})"
            ))
            .context("failed to prepare the explicit membership lookup")?;
        let values: Vec<&str> = chunk.iter().map(String::as_str).collect();
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("failed to read the explicit membership lookup")?;
        for row in rows {
            let (collection_id, session_id) =
                row.context("failed to read an explicit membership")?;
            memberships
                .entry(collection_id)
                .or_default()
                .insert(session_id);
        }
    }
    Ok(memberships)
}

fn explicit_count(conn: &Connection, collection_id: &str) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM studio_collection_sessions WHERE collection_id = ?1",
        [collection_id],
        |row| row.get(0),
    )
    .context("failed to count explicit collection members")
}

pub(super) fn validate_name(name: &str) -> Result<String> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "collection name must not be empty");
    anyhow::ensure!(
        name.chars().count() <= 64,
        "collection name is too long (maximum 64 characters)"
    );
    anyhow::ensure!(
        !name.chars().any(char::is_control),
        "collection name must not contain control characters"
    );
    Ok(name.to_string())
}

pub(super) fn validate_description(description: String) -> Result<String> {
    anyhow::ensure!(
        description.chars().count() <= 2000,
        "collection description is too long (maximum 2000 characters)"
    );
    anyhow::ensure!(
        !description
            .chars()
            .any(|value| value.is_control() && value != '\n' && value != '\t'),
        "collection description must not contain control characters"
    );
    Ok(description)
}

fn collection_json(
    conn: &Connection,
    collection: &Collection,
    members: Option<usize>,
    members_truncated: bool,
) -> Result<Value> {
    Ok(json!({
        "id": collection.id,
        "name": collection.name,
        "description": collection.description,
        "created_at": collection.created_at,
        "updated_at": collection.updated_at,
        "rules": collection.rules.iter().map(rule_json).collect::<Vec<_>>(),
        "explicit_members": explicit_count(conn, &collection.id)?,
        "members": members,
        "members_truncated": members_truncated,
    }))
}

fn insert_rules(conn: &Connection, collection_id: &str, rules: &[Rule]) -> Result<()> {
    for rule in rules {
        let payload =
            serde_json::to_string(&rule.raw).context("failed to encode a collection rule")?;
        conn.execute(
            "INSERT INTO studio_collection_rules (collection_id, position, payload)
             VALUES (?1, ?2, ?3)",
            params![collection_id, rule.position as i64, payload],
        )
        .context("failed to store a collection rule")?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRequest {
    op: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    rules: Vec<StoredRule>,
}

pub(super) fn create(conn: &Connection, request: Value) -> Result<Value> {
    let request: CreateRequest = parse_request(request, "collection_create")?;
    ensure_op(&request.op, "collection_create")?;
    let name = validate_name(&request.name)?;
    let description = validate_description(request.description)?;
    let rules = compile_rules(request.rules)?;
    let id = uuid::Uuid::now_v7().to_string();
    let tx = conn
        .unchecked_transaction()
        .context("failed to begin the collection transaction")?;
    tx.execute(
        "INSERT INTO studio_collections (id, name, name_key, description)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            id.as_str(),
            name.as_str(),
            name.to_lowercase(),
            description.as_str()
        ],
    )
    .with_context(|| format!("collection name `{name}` is already in use"))?;
    insert_rules(&tx, &id, &rules)?;
    tx.commit()
        .context("failed to commit the collection transaction")?;
    let collection = resolve(conn, &id)?;
    Ok(json!({
        "op": "collection_create",
        "collection": collection_json(conn, &collection, None, false)?,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateRequest {
    op: String,
    collection: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    rules: Option<Vec<StoredRule>>,
}

pub(super) fn update(conn: &Connection, request: Value) -> Result<Value> {
    let request: UpdateRequest = parse_request(request, "collection_update")?;
    ensure_op(&request.op, "collection_update")?;
    let collection = resolve(conn, &request.collection)?;
    anyhow::ensure!(
        request.name.is_some() || request.description.is_some() || request.rules.is_some(),
        "`collection_update` needs at least one of `name`, `description`, or `rules`"
    );
    let name = request.name.as_deref().map(validate_name).transpose()?;
    let description = request.description.map(validate_description).transpose()?;
    let rules = request.rules.map(compile_rules).transpose()?;
    let tx = conn
        .unchecked_transaction()
        .context("failed to begin the collection update")?;
    if let Some(name) = name.as_deref() {
        tx.execute(
            "UPDATE studio_collections SET name = ?2, name_key = ?3 WHERE id = ?1",
            params![collection.id.as_str(), name, name.to_lowercase()],
        )
        .with_context(|| format!("collection name `{name}` is already in use"))?;
    }
    if let Some(description) = description.as_deref() {
        tx.execute(
            "UPDATE studio_collections SET description = ?2 WHERE id = ?1",
            params![collection.id.as_str(), description],
        )
        .context("failed to update the collection description")?;
    }
    if let Some(rules) = rules.as_deref() {
        tx.execute(
            "DELETE FROM studio_collection_rules WHERE collection_id = ?1",
            [collection.id.as_str()],
        )
        .context("failed to replace the collection rules")?;
        insert_rules(&tx, &collection.id, rules)?;
    }
    tx.execute(
        "UPDATE studio_collections
         SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?1",
        [collection.id.as_str()],
    )
    .context("failed to touch the collection timestamp")?;
    tx.commit()
        .context("failed to commit the collection update")?;
    let collection = resolve(conn, &collection.id)?;
    Ok(json!({
        "op": "collection_update",
        "collection": collection_json(conn, &collection, None, false)?,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteRequest {
    op: String,
    collection: String,
}

pub(super) fn delete(conn: &Connection, request: Value) -> Result<Value> {
    let request: DeleteRequest = parse_request(request, "collection_delete")?;
    ensure_op(&request.op, "collection_delete")?;
    let collection = resolve(conn, &request.collection)?;
    let tx = conn
        .unchecked_transaction()
        .context("failed to begin the collection deletion")?;
    tx.execute(
        "DELETE FROM studio_collection_rules WHERE collection_id = ?1",
        [collection.id.as_str()],
    )
    .context("failed to delete the collection rules")?;
    tx.execute(
        "DELETE FROM studio_collection_sessions WHERE collection_id = ?1",
        [collection.id.as_str()],
    )
    .context("failed to delete the collection memberships")?;
    tx.execute(
        "DELETE FROM studio_collections WHERE id = ?1",
        [collection.id.as_str()],
    )
    .context("failed to delete the collection")?;
    tx.commit()
        .context("failed to commit the collection deletion")?;
    Ok(json!({
        "op": "collection_delete",
        "deleted": true,
        "collection": { "id": collection.id, "name": collection.name },
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRequest {
    op: String,
}

pub(super) fn list(conn: &Connection, request: Value) -> Result<Value> {
    let request: ListRequest = parse_request(request, "collection_list")?;
    ensure_op(&request.op, "collection_list")?;
    let collections = load_all(conn)?;
    if collections.is_empty() {
        return Ok(json!({
            "op": "collection_list",
            "collections": Vec::<Value>::new(),
            "members_truncated": false,
        }));
    }
    let facts = store::list_session_rows_matching(
        conn,
        &store::SessionListQuery {
            limit: MAX_SCAN,
            ..store::SessionListQuery::default()
        },
    )?;
    let truncated = facts.len() >= MAX_SCAN;
    let tags = collections_tags(conn, &facts)?;
    let explicit = explicit_map_for_ids(
        conn,
        &facts
            .iter()
            .map(|row| row.global_id.clone())
            .collect::<Vec<_>>(),
    )?;
    let mut items = Vec::with_capacity(collections.len());
    for collection in &collections {
        let members = if truncated {
            None
        } else {
            Some(
                facts
                    .iter()
                    .filter(|row| {
                        let is_explicit =
                            is_explicit_member(&explicit, &collection.id, &row.global_id);
                        evaluate(collection, row, tags_for_row(&tags, row), is_explicit).member
                    })
                    .count(),
            )
        };
        items.push(collection_json(conn, collection, members, truncated)?);
    }
    Ok(json!({
        "op": "collection_list",
        "collections": items,
        "members_truncated": truncated,
    }))
}

fn collections_tags(
    conn: &Connection,
    rows: &[SessionRow],
) -> Result<HashMap<(String, String), Vec<String>>> {
    let keys = rows
        .iter()
        .map(|row| (row.provider.clone(), row.session_id.clone()))
        .collect::<Vec<_>>();
    store::tags_for_sessions(conn, &keys)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MembersBatchRequest {
    op: String,
    collection: String,
    sessions: Vec<SessionRef>,
}

pub(super) fn add(conn: &Connection, request: Value) -> Result<Value> {
    let request: MembersBatchRequest = parse_request(request, "collection_add")?;
    ensure_op(&request.op, "collection_add")?;
    let collection = resolve(conn, &request.collection)?;
    let rows = resolve_batch(conn, &request.sessions)?;
    let tx = conn
        .unchecked_transaction()
        .context("failed to begin the collection membership transaction")?;
    let mut added = 0;
    let mut unchanged = 0;
    for row in &rows {
        let changed = tx
            .execute(
                "INSERT OR IGNORE INTO studio_collection_sessions
                 (collection_id, session_id) VALUES (?1, ?2)",
                params![collection.id.as_str(), row.global_id.as_str()],
            )
            .context("failed to add an explicit collection member")?;
        if changed > 0 {
            added += 1;
        } else {
            unchanged += 1;
        }
    }
    tx.commit()
        .context("failed to commit the collection membership transaction")?;
    Ok(json!({
        "op": "collection_add",
        "collection": { "id": collection.id, "name": collection.name },
        "added": added,
        "unchanged": unchanged,
        "explicit_members": explicit_count(conn, &collection.id)?,
    }))
}

pub(super) fn remove(conn: &Connection, request: Value) -> Result<Value> {
    let request: MembersBatchRequest = parse_request(request, "collection_remove")?;
    ensure_op(&request.op, "collection_remove")?;
    let collection = resolve(conn, &request.collection)?;
    let rows = resolve_batch(conn, &request.sessions)?;
    let tx = conn
        .unchecked_transaction()
        .context("failed to begin the collection membership transaction")?;
    let mut removed = 0;
    let mut unchanged = 0;
    for row in &rows {
        let changed = tx
            .execute(
                "DELETE FROM studio_collection_sessions
                 WHERE collection_id = ?1 AND session_id = ?2",
                params![collection.id.as_str(), row.global_id.as_str()],
            )
            .context("failed to remove an explicit collection member")?;
        if changed > 0 {
            removed += 1;
        } else {
            unchanged += 1;
        }
    }
    tx.commit()
        .context("failed to commit the collection membership transaction")?;
    Ok(json!({
        "op": "collection_remove",
        "collection": { "id": collection.id, "name": collection.name },
        "removed": removed,
        "unchanged": unchanged,
        "explicit_members": explicit_count(conn, &collection.id)?,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MembersRequest {
    op: String,
    collection: String,
    #[serde(default)]
    state: Option<LibraryVisibility>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    offset: Option<u32>,
}

pub(super) fn members(conn: &Connection, request: Value) -> Result<Value> {
    let request: MembersRequest = parse_request(request, "collection_members")?;
    ensure_op(&request.op, "collection_members")?;
    let collection = resolve(conn, &request.collection)?;
    let state = request.state.unwrap_or_default();
    let limit = request.limit.unwrap_or(100);
    anyhow::ensure!(limit <= 1000, "`limit` must be at most 1000");
    let offset = request.offset.unwrap_or(0);
    anyhow::ensure!(offset <= 1_000_000, "`offset` must be at most 1000000");
    let limit = usize::try_from(limit).context("member limit is out of range")?;
    let offset = usize::try_from(offset).context("member offset is out of range")?;

    let facts = store::list_session_rows_matching(
        conn,
        &store::SessionListQuery {
            visibility: state,
            limit: MAX_SCAN,
            ..store::SessionListQuery::default()
        },
    )?;
    anyhow::ensure!(
        facts.len() < MAX_SCAN,
        "collection scan exceeded {MAX_SCAN} sessions; narrow the state filter"
    );
    let tags = collections_tags(conn, &facts)?;
    let explicit = explicit_members(conn, &collection.id)?;
    let mut matched = Vec::new();
    for row in &facts {
        let membership = evaluate(
            &collection,
            row,
            tags_for_row(&tags, row),
            explicit.contains(&row.global_id),
        );
        if membership.member {
            matched.push((row, membership));
        }
    }
    let total = matched.len();
    let page = matched
        .into_iter()
        .skip(offset)
        .take(limit)
        .collect::<Vec<_>>();
    let states = state::state_map(
        conn,
        &page
            .iter()
            .map(|(row, _)| row.global_id.clone())
            .collect::<Vec<_>>(),
    )?;
    let items = page
        .into_iter()
        .map(|(row, membership)| {
            let row_state = states
                .get(&row.global_id)
                .copied()
                .unwrap_or(LibraryState::Active);
            let row_tags = tags_for_row(&tags, row);
            let mut item = session_json(row, row_state, row_tags, &[]);
            if let Some(object) = item.as_object_mut() {
                object.insert("membership".to_string(), membership_json(&membership));
            }
            item
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "op": "collection_members",
        "collection": { "id": collection.id, "name": collection.name },
        "state": state,
        "total": total,
        "count": items.len(),
        "offset": offset,
        "limit": limit,
        "items": items,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExplainRequest {
    op: String,
    collection: String,
    session: SessionRef,
}

pub(super) fn explain(conn: &Connection, request: Value) -> Result<Value> {
    let request: ExplainRequest = parse_request(request, "collection_explain")?;
    ensure_op(&request.op, "collection_explain")?;
    let collection = resolve(conn, &request.collection)?;
    let row = resolve_session(conn, &request.session)?;
    let explicit = explicit_members(conn, &collection.id)?.contains(&row.global_id);
    let tags = collections_tags(conn, std::slice::from_ref(&row))?;
    let membership = evaluate(&collection, &row, tags_for_row(&tags, &row), explicit);
    let state = state::state_of(conn, &row.global_id)?;
    Ok(json!({
        "op": "collection_explain",
        "collection": {
            "id": collection.id,
            "name": collection.name,
            "rules": collection.rules.iter().map(rule_json).collect::<Vec<_>>(),
        },
        "session": format!("{}/{}", row.provider, row.session_id),
        "global_id": row.global_id,
        "state": state.as_str(),
        "membership": membership_json(&membership),
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ForSessionRequest {
    op: String,
    session: SessionRef,
}

pub(super) fn for_session(conn: &Connection, request: Value) -> Result<Value> {
    let request: ForSessionRequest = parse_request(request, "collection_for_session")?;
    ensure_op(&request.op, "collection_for_session")?;
    let row = resolve_session(conn, &request.session)?;
    let collections = load_all(conn)?;
    let state = state::state_of(conn, &row.global_id)?;
    if collections.is_empty() {
        return Ok(json!({
            "op": "collection_for_session",
            "session": format!("{}/{}", row.provider, row.session_id),
            "global_id": row.global_id,
            "state": state.as_str(),
            "collections": Vec::<Value>::new(),
        }));
    }
    let explicit = explicit_map_for_ids(conn, std::slice::from_ref(&row.global_id))?;
    let tags = collections_tags(conn, std::slice::from_ref(&row))?;
    let row_tags = tags_for_row(&tags, &row);
    let items = collections
        .iter()
        .map(|collection| {
            let is_explicit = is_explicit_member(&explicit, &collection.id, &row.global_id);
            let membership = evaluate(collection, &row, row_tags, is_explicit);
            json!({
                "id": collection.id,
                "name": collection.name,
                "membership": membership_json(&membership),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "op": "collection_for_session",
        "session": format!("{}/{}", row.provider, row.session_id),
        "global_id": row.global_id,
        "state": state.as_str(),
        "collections": items,
    }))
}

/// Membership of one page of rows across every collection, used by the
/// library listing so the Inspector sees the same answer as the collection
/// listing.
pub(crate) fn memberships_for_rows(
    conn: &Connection,
    rows: &[SessionRow],
    tags: &HashMap<(String, String), Vec<String>>,
) -> Result<HashMap<String, Vec<String>>> {
    let mut result = HashMap::new();
    if rows.is_empty() {
        return Ok(result);
    }
    let collections = load_all(conn)?;
    if collections.is_empty() {
        return Ok(result);
    }
    let explicit = explicit_map_for_ids(
        conn,
        &rows
            .iter()
            .map(|row| row.global_id.clone())
            .collect::<Vec<_>>(),
    )?;
    for row in rows {
        let row_tags = tags_for_row(tags, row);
        let mut names = Vec::new();
        for collection in &collections {
            let is_explicit = is_explicit_member(&explicit, &collection.id, &row.global_id);
            if evaluate(collection, row, row_tags, is_explicit).member {
                names.push(collection.name.clone());
            }
        }
        if !names.is_empty() {
            result.insert(row.global_id.clone(), names);
        }
    }
    Ok(result)
}
