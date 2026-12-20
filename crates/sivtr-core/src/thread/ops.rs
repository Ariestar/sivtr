//! Thread operations: create, append, fork, merge, compose, split, edit,
//! reorder/exclude, undo/restore, labels, archive/delete, resolve.

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

use crate::agents::AgentProvider;
use crate::record::{MessageRole, WorkRecord, WorkRef};
use crate::session::SessionEvent;

use super::model::*;
use super::store;

pub(crate) fn optional_str(fields: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => bail!("`{key}` must be a string"),
    }
}

pub(crate) fn required_str(fields: &Map<String, Value>, key: &str) -> Result<String> {
    optional_str(fields, key)?.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            format!("missing required `{key}` field"),
        )
    })
}

pub(crate) fn optional_bool(fields: &Map<String, Value>, key: &str, default: bool) -> Result<bool> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => bail!("`{key}` must be a boolean"),
    }
}

pub(crate) fn optional_u64(fields: &Map<String, Value>, key: &str) -> Result<Option<u64>> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                format!("`{key}` must be an unsigned integer"),
            )
        }),
    }
}

pub(crate) fn optional_u32(fields: &Map<String, Value>, key: &str) -> Result<Option<u32>> {
    Ok(optional_u64(fields, key)?.map(|value| u32::try_from(value).unwrap_or(u32::MAX)))
}

pub(crate) fn optional_str_vec(
    fields: &Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<String>>> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let value = item.as_str().ok_or_else(|| {
                    error(
                        ThreadErrorCode::InvalidRequest,
                        format!("`{key}` must be an array of strings"),
                    )
                })?;
                out.push(value.to_string());
            }
            Ok(Some(out))
        }
        Some(_) => bail!("`{key}` must be an array of strings"),
    }
}

fn workspace_facets(cwd: Option<&str>) -> (String, String) {
    let Some(cwd) = cwd.filter(|cwd| !cwd.trim().is_empty()) else {
        return (String::new(), String::new());
    };
    let path = std::path::Path::new(cwd);
    let workspace_key = crate::workspace::repo_identity(path)
        .map(|key| key.to_string())
        .unwrap_or_else(|| cwd.to_string());
    let project = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string();
    (workspace_key, project)
}

pub(crate) fn created_by(fields: &Map<String, Value>) -> String {
    optional_str(fields, "created_by")
        .ok()
        .flatten()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            std::env::var("SIVTR_ACTOR")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "local".to_string())
        })
}

fn initial_sync_state(conn: &Connection, thread: &Thread) -> SyncState {
    let space = store::get_space_optional(conn, &thread.space_id)
        .ok()
        .flatten();
    match (thread.policy, space) {
        (ReplicationPolicy::LocalOnly, _) => SyncState::LocalOnly,
        (_, Some(space)) if !thread_sync_allowed(thread, &space) => SyncState::LocalOnly,
        (ReplicationPolicy::CloudBacked, _) => SyncState::Pending,
        (ReplicationPolicy::Inherit, Some(space)) if space.policy == SpacePolicy::CloudBacked => {
            SyncState::Pending
        }
        _ => SyncState::Pending,
    }
}

/// Build one immutable Turn from prepared body items.
pub fn build_turn(
    conn: &Connection,
    provenance: TurnProvenance,
    derived_from: Option<String>,
    body: Vec<(TurnItemRef, Value)>,
    created_at: Option<&str>,
) -> Result<Turn> {
    let created_at = created_at.map(str::to_string).unwrap_or_else(store::now);
    let turn_id = store::new_id();
    let mut refs = Vec::with_capacity(body.len());
    for (mut reference, value) in body {
        reference.cell = crate::studio::store::put_cell(conn, &value)?;
        refs.push(reference);
    }
    let manifest = TurnManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        provenance,
        derived_from,
        body: refs,
    };
    store::insert_turn(conn, &turn_id, &manifest, &created_at)
}

fn item_reference(
    kind: &str,
    source: &str,
    source_revision: &str,
    index: u64,
    record_ref: Option<String>,
) -> TurnItemRef {
    TurnItemRef {
        cell: String::new(),
        kind: kind.to_string(),
        source: source.to_string(),
        source_revision: source_revision.to_string(),
        index,
        record_ref,
    }
}

fn provenance_from_value(fields: &Map<String, Value>, key: &str) -> Result<Option<TurnProvenance>> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let provenance: TurnProvenance = serde_json::from_value(value.clone())
                .context(format!("invalid `{key}` provenance"))?;
            Ok(Some(provenance))
        }
    }
}

fn base_provenance(fields: &Map<String, Value>) -> Result<TurnProvenance> {
    let mut provenance = provenance_from_value(fields, "provenance")?.unwrap_or_default();
    if provenance.source_kind.trim().is_empty() {
        provenance.source_kind = optional_str(fields, "source_kind")?
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "manual".to_string());
    }
    if provenance.provider.is_none() {
        provenance.provider = optional_str(fields, "provider")?;
    }
    if provenance.source_id.is_none() {
        provenance.source_id = optional_str(fields, "session_id")?;
    }
    Ok(provenance)
}

fn turn_from_explicit_json(
    conn: &Connection,
    value: &Value,
    base: &TurnProvenance,
) -> Result<Turn> {
    let object = value.as_object().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            "turn entries must be objects",
        )
    })?;
    let mut provenance =
        provenance_from_value(object, "provenance")?.unwrap_or_else(|| base.clone());
    if provenance.source_kind.trim().is_empty() {
        provenance.source_kind = base.source_kind.clone();
    }
    let derived_from = optional_str(object, "derived_from")?;
    let mut body = Vec::new();
    let items = object
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (position, item) in items.iter().enumerate() {
        let object = item.as_object().ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "turn item must be an object",
            )
        })?;
        let kind = optional_str(object, "kind")?.unwrap_or_else(|| "event".to_string());
        let value = object
            .get("value")
            .cloned()
            .or_else(|| object.get("record").cloned().map(|record| json!(record)))
            .or_else(|| object.get("event").cloned().map(|event| json!(event)))
            .ok_or_else(|| {
                error(
                    ThreadErrorCode::InvalidRequest,
                    "turn item requires `value`, `record`, or `event`",
                )
            })?;
        let reference = item_reference(
            &kind,
            optional_str(object, "source")?
                .unwrap_or_else(|| provenance.capture_source.clone().unwrap_or_default())
                .as_str(),
            optional_str(object, "source_revision")?
                .unwrap_or_default()
                .as_str(),
            optional_u64(object, "index")?.unwrap_or((position + 1) as u64),
            optional_str(object, "record_ref")?,
        );
        body.push((reference, value));
    }
    if let Some(records) = object.get("records").and_then(Value::as_array) {
        for record in records {
            let parsed: WorkRecord =
                serde_json::from_value(record.clone()).context("invalid record in turn")?;
            body.push((
                item_reference(
                    "record",
                    &provenance.capture_source.clone().unwrap_or_default(),
                    "",
                    parsed.work_ref.index() as u64,
                    Some(parsed.work_ref.to_string()),
                ),
                record.clone(),
            ));
        }
    }
    if let Some(events) = object.get("events").and_then(Value::as_array) {
        for (position, event) in events.iter().enumerate() {
            let _: SessionEvent =
                serde_json::from_value(event.clone()).context("invalid event in turn")?;
            body.push((
                item_reference(
                    "event",
                    &provenance.capture_source.clone().unwrap_or_default(),
                    "",
                    (position + 1) as u64,
                    None,
                ),
                event.clone(),
            ));
        }
    }
    if body.is_empty() {
        bail!("turn contains no items");
    }
    build_turn(conn, provenance, derived_from, body, None)
}

fn event_provenance(
    base: &TurnProvenance,
    provider: Option<&AgentProvider>,
    events: &[SessionEvent],
    start: usize,
    end: usize,
) -> TurnProvenance {
    let mut provenance = base.clone();
    provenance.source_kind = if base.source_kind.trim().is_empty() || base.source_kind == "manual" {
        "agent".to_string()
    } else {
        base.source_kind.clone()
    };
    if provenance.provider.is_none() {
        provenance.provider = provider.map(|provider| provider.command_name().to_string());
    }
    provenance.event_start = Some((start + 1) as u64);
    provenance.event_end = Some(end.max(start + 1) as u64);
    let mut model = provenance.model.clone();
    for event in &events[start..end.min(events.len())] {
        match event {
            SessionEvent::Message { at: Some(at), .. } => {
                if provenance.started_at.is_none() {
                    provenance.started_at = Some(at.clone());
                }
                provenance.ended_at = Some(at.clone());
            }
            SessionEvent::Usage {
                model: Some(found), ..
            } => {
                model = Some(found.clone());
            }
            _ => {}
        }
    }
    provenance.model = model;
    provenance
}

fn turns_from_events(
    conn: &Connection,
    base: &TurnProvenance,
    events: Vec<SessionEvent>,
) -> Result<Vec<Turn>> {
    ensure!(!events.is_empty(), "events array must not be empty");
    let blocks: Vec<crate::agents::AgentBlock> = events
        .iter()
        .filter_map(crate::session::block_from_event)
        .collect();
    let provider = base.provider.as_deref().and_then(AgentProvider::parse);
    let ranges = if blocks.len() == events.len() && provider.is_some() {
        crate::record::chat_turn_ranges(&blocks)
    } else {
        Vec::new()
    };
    let source = base.capture_source.clone().unwrap_or_default();
    let mut turns = Vec::new();
    let mut offset = 0usize;
    if ranges.is_empty() {
        let provenance = event_provenance(base, provider.as_ref(), &events, 0, events.len());
        let mut body = Vec::new();
        for (position, event) in events.into_iter().enumerate() {
            body.push((
                item_reference("event", &source, "", (position + 1) as u64, None),
                serde_json::to_value(&event)?,
            ));
        }
        turns.push(build_turn(conn, provenance, None, body, None)?);
        return Ok(turns);
    }
    for (start, end) in ranges {
        let body_start = if turns.is_empty() { 0 } else { start };
        let provenance = event_provenance(base, provider.as_ref(), &events, body_start, end);
        let mut body = Vec::new();
        for (position, event) in events[body_start..end].iter().enumerate() {
            body.push((
                item_reference(
                    "event",
                    &source,
                    "",
                    (body_start + position + 1) as u64,
                    None,
                ),
                serde_json::to_value(event)?,
            ));
        }
        if !body.is_empty() {
            turns.push(build_turn(conn, provenance, None, body, None)?);
        }
        offset = end;
    }
    let _ = offset;
    if turns.is_empty() {
        let provenance = event_provenance(base, provider.as_ref(), &events, 0, events.len());
        let mut body = Vec::new();
        for (position, event) in events.iter().enumerate() {
            body.push((
                item_reference("event", &source, "", (position + 1) as u64, None),
                serde_json::to_value(event)?,
            ));
        }
        turns.push(build_turn(conn, provenance, None, body, None)?);
    }
    Ok(turns)
}

fn turns_from_records(
    conn: &Connection,
    base: &TurnProvenance,
    records: Vec<WorkRecord>,
) -> Result<Vec<Turn>> {
    ensure!(!records.is_empty(), "records array must not be empty");
    let mut turns = Vec::with_capacity(records.len());
    for record in records {
        let mut provenance = base.clone();
        if provenance.source_kind.trim().is_empty() || provenance.source_kind == "manual" {
            provenance.source_kind = if record.provider().is_some() {
                "agent".to_string()
            } else {
                "terminal".to_string()
            };
        }
        if provenance.provider.is_none() {
            provenance.provider = record
                .provider()
                .map(|provider| provider.command_name().to_string());
        }
        provenance.started_at = provenance
            .started_at
            .or_else(|| record.time.started_at.clone());
        provenance.ended_at = provenance.ended_at.or_else(|| record.time.ended_at.clone());
        provenance.original_ref = Some(record.work_ref.to_string());
        let index = record.work_ref.index() as u64;
        provenance.event_start = provenance.event_start.or(Some(index));
        provenance.event_end = provenance.event_end.or(Some(index));
        provenance.execution = provenance.execution.or_else(|| {
            Some(json!({
                "outcome": record.status.as_ref().map(|status| format!("{:?}", status.outcome).to_ascii_lowercase()),
                "exit_code": record.status.as_ref().and_then(|status| status.exit_code),
            }))
        });
        let source = provenance.capture_source.clone().unwrap_or_default();
        let body = vec![(
            item_reference(
                "record",
                &source,
                "",
                index.max(1),
                Some(record.work_ref.to_string()),
            ),
            serde_json::to_value(&record)?,
        )];
        turns.push(build_turn(conn, provenance, None, body, None)?);
    }
    Ok(turns)
}

pub(crate) fn turns_from_fields(
    conn: &Connection,
    fields: &Map<String, Value>,
) -> Result<Vec<Turn>> {
    let base = base_provenance(fields)?;
    if let Some(turns) = fields.get("turns") {
        let array = turns
            .as_array()
            .ok_or_else(|| error(ThreadErrorCode::InvalidRequest, "`turns` must be an array"))?;
        ensure!(!array.is_empty(), "`turns` must not be empty");
        let mut out = Vec::with_capacity(array.len());
        for turn in array {
            out.push(turn_from_explicit_json(conn, turn, &base)?);
        }
        return Ok(out);
    }
    if let Some(events_value) = fields.get("events") {
        let events: Vec<SessionEvent> =
            serde_json::from_value(events_value.clone()).context("invalid `events` payload")?;
        return turns_from_events(conn, &base, events);
    }
    if let Some(records_value) = fields.get("records") {
        let records: Vec<WorkRecord> =
            serde_json::from_value(records_value.clone()).context("invalid `records` payload")?;
        return turns_from_records(conn, &base, records);
    }
    if let Some(text) = optional_str(fields, "text")? {
        let mut events = vec![SessionEvent::Message {
            role: MessageRole::User,
            text,
            at: None,
        }];
        if let Some(response) = optional_str(fields, "response")? {
            events.push(SessionEvent::Message {
                role: MessageRole::Assistant,
                text: response,
                at: None,
            });
        }
        return turns_from_events(conn, &base, events);
    }
    bail!("request requires `turns`, `events`, `records`, or `text`")
}

/// Resolve a `thread` / `ref` field into (thread id, optional version, optional turn).
type ThreadLocator = (String, Option<String>, Option<String>);

fn parse_thread_locator(reference: &str) -> Result<Option<ThreadLocator>> {
    if !(reference.starts_with("thread/") || reference.contains(":thread/")) {
        return Ok(None);
    }
    let parsed: WorkRef = reference.parse()?;
    let (thread, version, turn) = parsed.path.thread_parts().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRef,
            format!("`{reference}` is not a thread ref"),
        )
    })?;
    Ok(Some((
        thread.to_string(),
        version.map(str::to_string),
        turn.map(str::to_string),
    )))
}

fn resolve_thread_selector(
    fields: &Map<String, Value>,
    reference_key: &str,
) -> Result<(String, Option<String>, Option<String>)> {
    if let Some(reference) = optional_str(fields, reference_key)? {
        if let Some(parsed) = parse_thread_locator(&reference)? {
            return Ok(parsed);
        }
        if fields.get("thread").is_none()
            && fields.get("base").is_none()
            && fields.get("id").is_none()
        {
            let version = optional_str(fields, "version")?;
            let turn = optional_str(fields, "turn_id")?;
            return Ok((reference, version, turn));
        }
    }
    let thread = required_str(fields, "thread")
        .or_else(|_| required_str(fields, "id"))
        .or_else(|_| required_str(fields, "base"))?;
    let version = optional_str(fields, "version")?;
    let turn = optional_str(fields, "turn_id")?;
    if let Some((thread, ref_version, ref_turn)) = parse_thread_locator(&thread)? {
        return Ok((thread, version.or(ref_version), turn.or(ref_turn)));
    }
    Ok((thread, version, turn))
}

fn selector_version(
    conn: &Connection,
    _fields: &Map<String, Value>,
    source: &Value,
) -> Result<(Option<String>, Option<String>, Version)> {
    if let Some(raw) = source.as_str() {
        let raw = raw.trim();
        ensure!(!raw.is_empty(), "source selector must not be empty");
        if let Some((thread, version, _)) = parse_thread_locator(raw)? {
            let version_id = version.unwrap_or_else(|| {
                store::get_thread(conn, &thread)
                    .map(|thread| thread.head_version)
                    .unwrap_or_default()
            });
            let version = store::read_version(conn, &version_id)?;
            return Ok((Some(thread), Some(version_id), version));
        }
        if let Some(version_id) = raw.strip_prefix("version:") {
            let version = store::read_version(conn, version_id)?;
            return Ok((None, Some(version_id.to_string()), version));
        }
        if store::version_exists(conn, raw)? {
            let version = store::read_version(conn, raw)?;
            return Ok((None, Some(raw.to_string()), version));
        }
        let thread = store::get_thread(conn, raw)?;
        let version = store::read_version(conn, &thread.head_version)?;
        return Ok((Some(thread.id.clone()), Some(thread.head_version), version));
    }
    let object = source
        .as_object()
        .ok_or_else(|| error(ThreadErrorCode::InvalidRequest, "source must be an object"))?;
    let version_id = optional_str(object, "version")?;
    let raw_thread_id =
        optional_str(object, "thread")?.or_else(|| optional_str(object, "from").ok().flatten());
    let located = match &raw_thread_id {
        Some(raw) => match parse_thread_locator(raw)? {
            Some((thread, version, _)) => Some((thread, version)),
            None => raw_thread_id.clone().map(|thread| (thread, None)),
        },
        None => None,
    };
    let thread_id = located.as_ref().map(|(thread, _)| thread.clone());
    let locator_version = located.and_then(|(_, version)| version);
    let version_id = version_id.or(locator_version);
    if let Some(version_id) = &version_id {
        let version = store::read_version(conn, version_id)?;
        Ok((thread_id, Some(version_id.clone()), version))
    } else if let Some(thread_id) = thread_id {
        let thread = store::get_thread(conn, &thread_id)?;
        let version = store::read_version(conn, &thread.head_version)?;
        Ok((Some(thread_id), Some(thread.head_version.clone()), version))
    } else {
        if let Some(reference) = optional_str(object, "ref")? {
            let parsed: WorkRef = reference.parse()?;
            let (thread, version, _) = parsed.path.thread_parts().ok_or_else(|| {
                error(
                    ThreadErrorCode::InvalidRef,
                    format!("`{reference}` is not a thread ref"),
                )
            })?;
            let version = match version {
                Some(version) => version.to_string(),
                None => store::get_thread(conn, thread)?.head_version,
            };
            return Ok((
                Some(thread.to_string()),
                Some(version.clone()),
                store::read_version(conn, &version)?,
            ));
        }
        bail!("source requires `thread`, `version`, or `ref`");
    }
}

fn select_turns_from(conn: &Connection, source: &Value, version: &Version) -> Result<Vec<String>> {
    let object = source.as_object();
    let turns = object
        .and_then(|object| object.get("turns"))
        .and_then(Value::as_array);
    let indices = object
        .and_then(|object| object.get("indices"))
        .and_then(Value::as_array);
    if let Some(turns) = turns {
        let mut selected = Vec::with_capacity(turns.len());
        for item in turns {
            if let Some(turn_id) = item.as_str() {
                ensure!(
                    version.turns.iter().any(|candidate| candidate == turn_id),
                    "turn `{turn_id}` is not in version `{}`",
                    version.id
                );
                selected.push(turn_id.to_string());
            } else if let Some(position) = item.as_u64() {
                let position = usize::try_from(position).context("turn index")?;
                ensure!(
                    (1..=version.turns.len()).contains(&position),
                    "turn index {position} is outside version `{}` with {} turns",
                    version.id,
                    version.turns.len()
                );
                selected.push(version.turns[position - 1].clone());
            } else {
                bail!("turn selector must be an id or 1-based position");
            }
        }
        for turn_id in &selected {
            store::read_turn(conn, turn_id)?;
        }
        return Ok(selected);
    }
    if let Some(indices) = indices {
        let mut selected = Vec::with_capacity(indices.len());
        for item in indices {
            let position = item.as_u64().ok_or_else(|| {
                error(
                    ThreadErrorCode::InvalidRequest,
                    "indices must be unsigned integers",
                )
            })?;
            let position = usize::try_from(position).context("turn index")?;
            ensure!(
                (1..=version.turns.len()).contains(&position),
                "turn index {position} is outside version `{}` with {} turns",
                version.id,
                version.turns.len()
            );
            selected.push(version.turns[position - 1].clone());
        }
        return Ok(selected);
    }
    Ok(version.turns.clone())
}

pub fn space_list(conn: &Connection) -> Result<Value> {
    let spaces = store::list_spaces(conn)?;
    let mut out = Vec::with_capacity(spaces.len());
    for space in spaces {
        let threads: i64 = conn.query_row(
            "SELECT COUNT(*) FROM studio.threads WHERE space_id=?1 AND deleted=0",
            [&space.id],
            |row| row.get(0),
        )?;
        let mut value = serde_json::to_value(&space)?;
        value["thread_count"] = json!(threads);
        out.push(value);
    }
    Ok(json!({"spaces": out}))
}

pub fn space_set_policy(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let id = optional_str(fields, "space")?.unwrap_or_else(|| DEFAULT_SPACE_ID.to_string());
    let policy_raw = required_str(fields, "policy")?;
    let policy = SpacePolicy::parse(&policy_raw)?;
    let space = store::update_space_policy(conn, &id, policy)?;
    Ok(json!({"space": space}))
}

pub fn thread_list(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let space = optional_str(fields, "space")?;
    let include_archived = optional_bool(fields, "include_archived", false)?;
    let include_deleted = optional_bool(fields, "include_deleted", false)?;
    let query = optional_str(fields, "query")?;
    let workspaces = match fields.get("workspaces") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            ensure!(items.len() <= 256, "`workspaces` accepts at most 256 keys");
            let mut keys = Vec::with_capacity(items.len());
            for item in items {
                let key = item.as_str().ok_or_else(|| {
                    error(
                        ThreadErrorCode::InvalidRequest,
                        "`workspaces` entries must be strings",
                    )
                })?;
                ensure!(key.len() <= 1024, "workspace key is too long");
                keys.push(key.to_string());
            }
            Some(serde_json::to_string(&keys)?)
        }
        Some(_) => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "`workspaces` must be an array of workspace keys",
            ))
        }
    };
    let active = match fields.get("active") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "`active` must be a boolean",
            ))
        }
    };
    let offset = optional_u32(fields, "offset")?.unwrap_or(0);
    let limit = optional_u32(fields, "limit")?.unwrap_or(50);
    let (total, threads) = store::list_threads_query(
        conn,
        space.as_deref(),
        include_archived,
        include_deleted,
        query.as_deref(),
        offset,
        limit,
        workspaces.as_deref(),
        active,
    )?;
    let workspace_facets = if active == Some(true) {
        Vec::new()
    } else {
        store::list_workspace_facets(
            conn,
            space.as_deref(),
            include_archived,
            include_deleted,
            query.as_deref(),
        )?
    };
    let ids: Vec<String> = threads.iter().map(|thread| thread.id.clone()).collect();
    let head_ids: Vec<String> = threads
        .iter()
        .map(|thread| thread.head_version.clone())
        .collect();
    let active_runs = store::active_runs_for_threads(conn, &ids)?;
    let turn_counts = store::version_turn_counts(conn, &head_ids)?;
    let version_counts = store::version_history_counts(conn, &ids)?;
    let mut rows = Vec::with_capacity(threads.len());
    for thread in threads {
        let mut value = serde_json::to_value(&thread)?;
        value["turn_count"] = json!(turn_counts.get(&thread.head_version).copied().unwrap_or(0));
        value["version_count"] = json!(version_counts.get(&thread.id).copied().unwrap_or(0));
        value["active_run"] = active_runs
            .get(&thread.id)
            .map(serde_json::to_value)
            .transpose()?
            .unwrap_or(Value::Null);
        rows.push(value);
    }
    Ok(json!({
        "total": total,
        "offset": offset,
        "limit": limit,
        "threads": rows,
        "workspaces": workspace_facets,
    }))
}

pub(crate) fn resolve_thread_selector_public(
    fields: &Map<String, Value>,
) -> Result<(String, Option<String>, Option<String>)> {
    resolve_thread_selector(fields, "ref")
}

/// Create a Thread with an initial Version in a caller-owned transaction.
pub(crate) fn create_thread_with_turns_in_tx(
    tx: &Connection,
    fields: &Map<String, Value>,
    title: String,
    turns: &[Turn],
    workspace_cwd: Option<&str>,
    message: &str,
) -> Result<(Thread, Version)> {
    let labels = optional_str_vec(fields, "labels")?.unwrap_or_default();
    let tags = optional_str_vec(fields, "tags")?.unwrap_or_default();
    let space = optional_str(fields, "space")?;
    create_thread_row(
        tx,
        fields,
        title,
        turns,
        Vec::new(),
        VersionRelation::Initial,
        None,
        space,
        labels,
        tags,
        message,
        workspace_cwd,
    )
}

pub fn thread_show(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, selector_turn) = resolve_thread_selector(fields, "ref")?;
    let thread = store::get_thread(conn, &thread_id)?;
    let version_id = selector_version.as_deref().unwrap_or(&thread.head_version);
    let version = store::read_version(conn, version_id)?;
    let turn_offset = optional_u32(fields, "turn_offset")?
        .or(optional_u32(fields, "offset")?)
        .unwrap_or(0) as usize;
    let turn_limit = optional_u32(fields, "turn_limit")?
        .or(optional_u32(fields, "limit")?)
        .unwrap_or(0) as usize;
    let include_items = optional_bool(fields, "include_items", true)?;
    let total_turns = version.turns.len();
    let end = if turn_limit == 0 {
        total_turns
    } else {
        (turn_offset + turn_limit).min(total_turns)
    };
    let slice = if turn_offset >= total_turns {
        &[][..]
    } else {
        &version.turns[turn_offset..end]
    };
    let mut turns = Vec::with_capacity(slice.len());
    for (offset, turn_id) in slice.iter().enumerate() {
        if let Some(selected) = &selector_turn {
            if selected != turn_id {
                continue;
            }
        }
        let (turn, items) = if include_items {
            store::read_turn_with_items(conn, turn_id)?
        } else {
            (store::read_turn(conn, turn_id)?, Vec::new())
        };
        let mut value = serde_json::to_value(&turn)?;
        value["position"] = json!(turn_offset + offset + 1);
        value["number"] = json!(turn_offset + offset + 1);
        if include_items {
            value["items"] = serde_json::to_value(items)?;
        }
        turns.push(value);
    }
    let is_head = version.id == thread.head_version;
    let runs = store::list_runs_for_thread(conn, &thread_id)?;
    let active_run = runs
        .iter()
        .find(|run| run.status == RunStatus::Running)
        .or_else(|| runs.first())
        .cloned();
    Ok(json!({
        "thread": thread,
        "version": version,
        "is_head": is_head,
        "total_turns": total_turns,
        "turn_offset": turn_offset,
        "turn_limit": if turn_limit == 0 { total_turns } else { turn_limit },
        "turns": turns,
        "fork_origin": thread.forked_from,
        "active_run": active_run,
        "runs": runs,
    }))
}

#[allow(clippy::too_many_arguments)]
fn create_thread_row(
    conn: &Connection,
    fields: &Map<String, Value>,
    title: String,
    turns: &[Turn],
    parents: Vec<String>,
    relation: VersionRelation,
    forked_from: Option<ForkOrigin>,
    space_id: Option<String>,
    labels: Vec<String>,
    tags: Vec<String>,
    message: &str,
    workspace_cwd: Option<&str>,
) -> Result<(Thread, Version)> {
    let space_id = space_id.unwrap_or_else(|| DEFAULT_SPACE_ID.to_string());
    store::get_space(conn, &space_id)?;
    let now = store::now();
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents,
        turns: turns.iter().map(|turn| turn.turn_id.clone()).collect(),
        created_by: created_by(fields),
        created_at: now.clone(),
        message: message.to_string(),
        relation,
    };
    let version = store::insert_version(conn, &manifest, &[], &[])?;
    let policy = match optional_str(fields, "policy")? {
        Some(value) => ReplicationPolicy::parse(&value)?,
        None => ReplicationPolicy::Inherit,
    };
    let (workspace_key, project) = workspace_facets(workspace_cwd);
    let mut thread = Thread {
        id: store::new_id(),
        space_id,
        head_version: version.id.clone(),
        title,
        labels,
        tags,
        project,
        workspace_key,
        forked_from,
        pinned: false,
        archived: false,
        deleted: false,
        policy,
        sync_state: SyncState::Pending,
        created_by: created_by(fields),
        created_at: now,
        updated_at: store::now(),
    };
    thread.sync_state = initial_sync_state(conn, &thread);
    store::insert_thread(conn, &thread)?;
    if let Some(cwd) = workspace_cwd {
        let (workspace_key, project) = workspace_facets(Some(cwd));
        store::set_thread_workspace(conn, &thread.id, &workspace_key, cwd, &project)?;
    }
    Ok((thread, version))
}

pub fn thread_create(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    // Importing an existing capture source materializes the legacy session
    // Thread once; explicit metadata is applied to that Thread.
    if let Some(source) = optional_str(fields, "source")? {
        let (thread, created) = super::migrate::import_source(conn, &source)?;
        let title = optional_str(fields, "title")?;
        let labels = optional_str_vec(fields, "labels")?;
        let tags = optional_str_vec(fields, "tags")?;
        let policy = optional_str(fields, "policy")?
            .map(|value| ReplicationPolicy::parse(&value))
            .transpose()?;
        let thread = if title.is_some() || labels.is_some() || tags.is_some() || policy.is_some() {
            store::update_thread_metadata(
                conn,
                &thread.id,
                title.as_deref(),
                labels.as_deref(),
                tags.as_deref(),
                policy,
                None,
            )?
        } else {
            thread
        };
        return Ok(json!({
            "thread": thread,
            "version": store::read_version(conn, &thread.head_version)?,
            "created": created,
        }));
    }
    let turns = turns_from_fields(conn, fields)?;
    ensure!(!turns.is_empty(), "a new thread requires at least one turn");
    let title = optional_str(fields, "title")?
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| "Untitled Thread".to_string());
    let labels = optional_str_vec(fields, "labels")?.unwrap_or_default();
    let tags = optional_str_vec(fields, "tags")?.unwrap_or_default();
    let space = optional_str(fields, "space")?;
    let cwd = optional_str(fields, "cwd")?;
    let tx = conn.unchecked_transaction()?;
    let (thread, version) = create_thread_row(
        &tx,
        fields,
        title.clone(),
        &turns,
        Vec::new(),
        VersionRelation::Initial,
        None,
        space,
        labels,
        tags,
        "initial version",
        cwd.as_deref(),
    )?;
    tx.commit().context("commit thread creation")?;
    Ok(json!({
        "thread": thread,
        "version": version,
        "created": true,
    }))
}

pub(crate) fn append_turns_in_tx(
    tx: &Connection,
    thread: &Thread,
    expected: Option<&str>,
    new_turns: &[Turn],
    relation: VersionRelation,
    message: &str,
    run_id: Option<&str>,
) -> Result<(Thread, Version)> {
    let current = store::get_thread(tx, &thread.id)?;
    let base_version = store::read_version(tx, &current.head_version)?;
    let mut turn_ids = base_version.turns.clone();
    turn_ids.extend(new_turns.iter().map(|turn| turn.turn_id.clone()));
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![base_version.id.clone()],
        turns: turn_ids,
        created_by: "local".to_string(),
        created_at: store::now(),
        message: message.to_string(),
        relation,
    };
    let version = store::insert_version_with_run(tx, &manifest, &[], &[], run_id)?;
    let updated = store::swap_head(
        tx,
        &thread.id,
        expected.or(Some(&current.head_version)),
        &version.id,
        SyncState::Pending,
    )?;
    Ok((updated, version))
}

/// Commit a Run output as a child of the Version the Run planned from.
/// The head advances only if it still equals `parent_version_id`; otherwise the
/// Version is preserved as a branch and the head is untouched.
pub(crate) fn commit_run_output_in_tx(
    tx: &Connection,
    thread_id: &str,
    parent_version_id: &str,
    new_turns: &[Turn],
    message: &str,
    run_id: &str,
) -> Result<(Thread, Version, bool)> {
    let parent = store::read_version(tx, parent_version_id)?;
    let mut turn_ids = parent.turns.clone();
    turn_ids.extend(new_turns.iter().map(|turn| turn.turn_id.clone()));
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![parent.id.clone()],
        turns: turn_ids,
        created_by: "agent".to_string(),
        created_at: store::now(),
        message: message.to_string(),
        relation: VersionRelation::Append,
    };
    let version = store::insert_version_with_run(tx, &manifest, &[], &[], Some(run_id))?;
    let current = store::get_thread(tx, thread_id)?;
    if current.head_version == parent.id {
        let updated = store::swap_head(
            tx,
            thread_id,
            Some(&parent.id),
            &version.id,
            SyncState::Pending,
        )?;
        Ok((updated, version, false))
    } else {
        store::add_history(tx, thread_id, &version.id)?;
        Ok((current, version, true))
    }
}

fn parse_producer(fields: &Map<String, Value>) -> Result<Option<Producer>> {
    let Some(value) = fields.get("producer") else {
        return Ok(None);
    };
    let object = value.as_object().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            "`producer` must be an object",
        )
    })?;
    Ok(Some(Producer {
        provider: required_str(object, "provider")?,
        session_id: required_str(object, "session_id")?,
        lease_holder: optional_str(object, "lease_holder")?,
    }))
}

struct Producer {
    provider: String,
    session_id: String,
    lease_holder: Option<String>,
}

fn lease_active(run: &Run) -> Result<bool> {
    let Some(until) = &run.lease_until else {
        return Ok(true);
    };
    let parsed = chrono::DateTime::parse_from_rfc3339(until)
        .with_context(|| format!("invalid run lease expiry `{until}`"))?;
    Ok(parsed > chrono::Utc::now())
}

fn check_producer(run: &Run, producer: &Producer) -> Result<()> {
    if run.provider != producer.provider
        || run.session_id.as_deref() != Some(producer.session_id.as_str())
    {
        return Err(error(
            ThreadErrorCode::RunConflict,
            format!(
                "producer {}/{} does not match run `{}` ({})",
                producer.provider, producer.session_id, run.id, run.provider
            ),
        ));
    }
    if run.status == RunStatus::Failed || run.status == RunStatus::Cancelled {
        return Err(error(
            ThreadErrorCode::RunConflict,
            format!("run `{}` is not active", run.id),
        ));
    }
    if let Some(holder) = &producer.lease_holder {
        if holder != &run.node_id {
            return Err(error(
                ThreadErrorCode::LeaseConflict,
                "lease holder mismatch for thread run",
            ));
        }
    }
    if !lease_active(run)? {
        return Err(error(
            ThreadErrorCode::LeaseConflict,
            "run lease has expired",
        ));
    }
    Ok(())
}

fn find_run_by_producer(
    conn: &Connection,
    thread_id: &str,
    producer: &Producer,
) -> Result<Option<Run>> {
    let runs = store::list_runs_for_thread(conn, thread_id)?;
    Ok(runs.into_iter().find(|run| {
        run.provider == producer.provider
            && run.session_id.as_deref() == Some(producer.session_id.as_str())
    }))
}

fn divergence_candidate(
    tx: &Connection,
    thread: &Thread,
    base_version_id: &str,
    new_turns: &[Turn],
    message: &str,
) -> Result<(Thread, Version)> {
    let base_version = store::read_version(tx, base_version_id)?;
    let mut turn_ids = base_version.turns.clone();
    turn_ids.extend(new_turns.iter().map(|turn| turn.turn_id.clone()));
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![base_version.id.clone()],
        turns: turn_ids,
        created_by: "external".to_string(),
        created_at: store::now(),
        message: message.to_string(),
        relation: VersionRelation::Append,
    };
    let version = store::insert_version(tx, &manifest, &[], &[])?;
    let candidate = Thread {
        id: store::new_id(),
        space_id: thread.space_id.clone(),
        head_version: version.id.clone(),
        title: format!("{} (diverged candidate)", thread.title),
        labels: vec!["merge-candidate".to_string()],
        tags: thread.tags.clone(),
        pinned: false,
        project: thread.project.clone(),
        workspace_key: thread.workspace_key.clone(),
        forked_from: Some(ForkOrigin {
            thread_id: thread.id.clone(),
            version_id: thread.head_version.clone(),
        }),
        archived: false,
        deleted: false,
        policy: thread.policy,
        sync_state: SyncState::Pending,
        created_by: "external".to_string(),
        created_at: store::now(),
        updated_at: store::now(),
    };
    store::insert_thread(tx, &candidate)?;
    Ok((candidate, version))
}

pub fn thread_append(
    conn: &Connection,
    fields: &Map<String, Value>,
    require_run: bool,
) -> Result<Value> {
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let producer = parse_producer(fields)?;
    if require_run && producer.is_none() {
        return Err(error(
            ThreadErrorCode::RunMissing,
            "external append requires a matching `producer` (provider, session_id, lease_holder)",
        ));
    }
    let expected = optional_str(fields, "expected")?;
    let message = optional_str(fields, "message")?.unwrap_or_default();
    let turns = turns_from_fields(conn, fields)?;
    ensure!(!turns.is_empty(), "append requires at least one turn");
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    ensure!(!thread.deleted, "thread `{thread_id}` is deleted");
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!(
                    "thread `{thread_id}` expected head `{expected}` but current head is `{}`",
                    thread.head_version
                ),
                Some(thread.head_version.clone()),
            ));
        }
    }
    if let Some(producer) = &producer {
        let run = find_run_by_producer(&tx, &thread_id, producer)?;
        let run = match (run, require_run) {
            (Some(run), _) => run,
            (None, true) => {
                return Err(error(
                    ThreadErrorCode::RunMissing,
                    format!(
                        "thread `{thread_id}` has no run for producer {}/{}",
                        producer.provider, producer.session_id
                    ),
                ))
            }
            (None, false) => {
                let (updated, version) = append_turns_in_tx(
                    &tx,
                    &thread,
                    Some(&thread.head_version),
                    &turns,
                    VersionRelation::Append,
                    &message,
                    None,
                )?;
                tx.commit().context("commit append")?;
                return Ok(json!({
                    "status": "appended",
                    "thread": updated,
                    "version": version,
                    "turn_ids": version.turns,
                }));
            }
        };
        check_producer(&run, producer)?;
        if thread.head_version != run.last_version {
            let (candidate, candidate_version) =
                divergence_candidate(&tx, &thread, &run.last_version, &turns, &message)?;
            tx.commit().context("commit divergence candidate")?;
            return Ok(json!({
                "status": "diverged",
                "conflict": true,
                "current_head": thread.head_version,
                "candidate_thread": candidate,
                "candidate_version": candidate_version,
                "message": "external append preserved as a fork candidate; thread head was not overwritten",
            }));
        }
        let (updated, version) = append_turns_in_tx(
            &tx,
            &thread,
            Some(&thread.head_version),
            &turns,
            VersionRelation::Append,
            &message,
            Some(&run.id),
        )?;
        let mut run = run;
        run.last_version = version.id.clone();
        run.updated_at = store::now();
        store::update_run(&tx, &run)?;
        tx.commit().context("commit run append")?;
        return Ok(json!({
            "status": "appended",
            "thread": updated,
            "version": version,
            "turn_ids": version.turns,
            "run": run,
        }));
    }
    let (updated, version) = append_turns_in_tx(
        &tx,
        &thread,
        Some(&thread.head_version),
        &turns,
        VersionRelation::Append,
        &message,
        None,
    )?;
    tx.commit().context("commit append")?;
    Ok(json!({
        "status": "appended",
        "thread": updated,
        "version": version,
        "turn_ids": version.turns,
    }))
}

pub fn thread_fork(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, _) = resolve_thread_selector(fields, "ref")?;
    let source = store::get_thread(conn, &thread_id)?;
    let version_id = selector_version.unwrap_or_else(|| source.head_version.clone());
    let version = store::read_version(conn, &version_id)?;
    let title = optional_str(fields, "title")?
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| format!("{} (fork)", source.title));
    let space_id = optional_str(fields, "space")?.unwrap_or(source.space_id.clone());
    let thread = Thread {
        id: store::new_id(),
        space_id,
        head_version: version.id.clone(),
        title,
        labels: optional_str_vec(fields, "labels")?.unwrap_or_default(),
        tags: optional_str_vec(fields, "tags")?.unwrap_or_else(|| source.tags.clone()),
        project: source.project.clone(),
        workspace_key: source.workspace_key.clone(),
        forked_from: Some(ForkOrigin {
            thread_id: source.id.clone(),
            version_id: version.id.clone(),
        }),
        pinned: false,
        archived: false,
        deleted: false,
        policy: optional_str(fields, "policy")?
            .map(|value| ReplicationPolicy::parse(&value))
            .transpose()?
            .unwrap_or(ReplicationPolicy::Inherit),
        sync_state: SyncState::Pending,
        created_by: created_by(fields),
        created_at: store::now(),
        updated_at: store::now(),
    };
    let tx = conn.unchecked_transaction()?;
    let mut thread = thread;
    thread.sync_state = initial_sync_state(&tx, &thread);
    store::insert_thread(&tx, &thread)?;
    tx.commit().context("commit fork")?;
    Ok(json!({
        "thread": thread,
        "version": version,
        "forked_from": thread.forked_from,
        "zero_copy": true,
    }))
}

pub fn thread_merge(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let expected = optional_str(fields, "expected")?;
    let message = optional_str(fields, "message")?.unwrap_or_default();
    let sources = fields
        .get("sources")
        .or_else(|| fields.get("from"))
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "merge requires `sources` array",
            )
        })?;
    ensure!(!sources.is_empty(), "merge requires at least one source");
    ensure!(sources.len() <= 128, "merge accepts at most 128 sources");
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!(
                    "thread `{thread_id}` expected head `{expected}` but current head is `{}`",
                    thread.head_version
                ),
                Some(thread.head_version.clone()),
            ));
        }
    }
    let base = store::read_version(&tx, &thread.head_version)?;
    let mut merged_turns = base.turns.clone();
    let mut parents = vec![base.id.clone()];
    let mut source_reports = Vec::new();
    for source_value in &sources {
        let (source_thread, source_version_id, source_version_obj) =
            selector_version(&tx, fields, source_value)?;
        let selected = select_turns_from(&tx, source_value, &source_version_obj)?;
        ensure!(!selected.is_empty(), "merge source selects no turns");
        let source_object = source_value.as_object();
        let at = source_object
            .and_then(|object| object.get("at"))
            .and_then(Value::as_u64)
            .map(|value| usize::try_from(value).context("insert position"))
            .transpose()?
            .unwrap_or(merged_turns.len() + 1);
        ensure!(
            at >= 1 && at <= merged_turns.len() + 1,
            "merge insertion position {at} is outside 1..={}",
            merged_turns.len() + 1
        );
        let position = at - 1;
        merged_turns.splice(position..position, selected.iter().cloned());
        if !parents.contains(&source_version_obj.id) {
            parents.push(source_version_obj.id.clone());
        }
        source_reports.push(json!({
            "thread": source_thread,
            "version": source_version_id,
            "turns": selected,
            "at": at,
        }));
    }
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents,
        turns: merged_turns,
        created_by: created_by(fields),
        created_at: store::now(),
        message: message.clone(),
        relation: VersionRelation::Merge,
    };
    let version = store::insert_version(&tx, &manifest, &[], &[])?;
    let updated = store::swap_head(
        &tx,
        &thread_id,
        Some(&thread.head_version),
        &version.id,
        SyncState::Pending,
    )?;
    tx.commit().context("commit merge")?;
    Ok(json!({
        "thread": updated,
        "version": version,
        "sources": source_reports,
    }))
}

pub fn thread_compose(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let sources = fields
        .get("sources")
        .or_else(|| fields.get("from"))
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "compose requires `sources` array",
            )
        })?;
    ensure!(!sources.is_empty(), "compose requires at least one source");
    ensure!(sources.len() <= 128, "compose accepts at most 128 sources");
    let tx = conn.unchecked_transaction()?;
    let mut turn_ids = Vec::new();
    let mut parents = Vec::new();
    for source in &sources {
        let (_, _, version) = selector_version(&tx, fields, source)?;
        let selected = select_turns_from(&tx, source, &version)?;
        ensure!(!selected.is_empty(), "compose source selects no turns");
        turn_ids.extend(selected);
        if !parents.contains(&version.id) {
            parents.push(version.id);
        }
    }
    let title = optional_str(fields, "title")?
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| "Composed Thread".to_string());
    let now = store::now();
    let space_id = optional_str(fields, "space")?.unwrap_or_else(|| DEFAULT_SPACE_ID.to_string());
    store::get_space(&tx, &space_id)?;
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents,
        turns: turn_ids,
        created_by: created_by(fields),
        created_at: now.clone(),
        message: optional_str(fields, "message")?.unwrap_or_default(),
        relation: VersionRelation::Compose,
    };
    let version = store::insert_version(&tx, &manifest, &[], &[])?;
    let policy = match optional_str(fields, "policy")? {
        Some(value) => ReplicationPolicy::parse(&value)?,
        None => ReplicationPolicy::Inherit,
    };
    let mut thread = Thread {
        id: store::new_id(),
        space_id,
        head_version: version.id.clone(),
        title,
        labels: optional_str_vec(fields, "labels")?.unwrap_or_default(),
        tags: optional_str_vec(fields, "tags")?.unwrap_or_default(),
        project: String::new(),
        workspace_key: String::new(),
        forked_from: None,
        pinned: false,
        archived: false,
        deleted: false,
        policy,
        sync_state: SyncState::Pending,
        created_by: created_by(fields),
        created_at: now,
        updated_at: store::now(),
    };
    thread.sync_state = initial_sync_state(&tx, &thread);
    store::insert_thread(&tx, &thread)?;
    tx.commit().context("commit compose")?;
    Ok(json!({
        "thread": thread,
        "version": version,
    }))
}

pub fn thread_split(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, _) = resolve_thread_selector(fields, "ref")?;
    let source_thread = store::get_thread(conn, &thread_id)?;
    let version_id = selector_version.unwrap_or_else(|| source_thread.head_version.clone());
    let source_version = store::read_version(conn, &version_id)?;
    let selected = select_turns_from(conn, &Value::Object(fields.clone()), &source_version)?;
    ensure!(!selected.is_empty(), "split selects no turns");
    let turn_set: BTreeSet<&String> = selected.iter().collect();
    ensure!(
        turn_set.len() == selected.len(),
        "split turn selection must not repeat turns"
    );
    let title = optional_str(fields, "title")?
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| format!("{} (split)", source_thread.title));
    let tx = conn.unchecked_transaction()?;
    let now = store::now();
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![source_version.id.clone()],
        turns: selected,
        created_by: created_by(fields),
        created_at: now.clone(),
        message: optional_str(fields, "message")?.unwrap_or_default(),
        relation: VersionRelation::Split,
    };
    let version = store::insert_version(&tx, &manifest, &[], &[])?;
    let mut thread = Thread {
        id: store::new_id(),
        space_id: source_thread.space_id.clone(),
        head_version: version.id.clone(),
        title,
        labels: optional_str_vec(fields, "labels")?.unwrap_or_default(),
        tags: source_thread.tags.clone(),
        project: source_thread.project.clone(),
        workspace_key: source_thread.workspace_key.clone(),
        forked_from: Some(ForkOrigin {
            thread_id: source_thread.id.clone(),
            version_id: source_version.id.clone(),
        }),
        pinned: false,
        archived: false,
        deleted: false,
        policy: ReplicationPolicy::Inherit,
        sync_state: SyncState::Pending,
        created_by: created_by(fields),
        created_at: now,
        updated_at: store::now(),
    };
    thread.sync_state = initial_sync_state(&tx, &thread);
    store::insert_thread(&tx, &thread)?;
    tx.commit().context("commit split")?;
    Ok(json!({
        "thread": thread,
        "version": version,
        "source_thread": source_thread.id,
        "source_version": source_version.id,
    }))
}

fn resolve_position_turn(
    version: &Version,
    fields: &Map<String, Value>,
) -> Result<(usize, String)> {
    if let Some(position) = optional_u64(fields, "position")? {
        let position = usize::try_from(position).context("turn position")?;
        ensure!(
            (1..=version.turns.len()).contains(&position),
            "turn position {position} is outside version `{}` with {} turns",
            version.id,
            version.turns.len()
        );
        return Ok((position - 1, version.turns[position - 1].clone()));
    }
    let turn_id = required_str(fields, "turn_id").or_else(|_| required_str(fields, "turn"))?;
    let position = version
        .turns
        .iter()
        .position(|candidate| candidate == &turn_id)
        .ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidTurn,
                format!("turn `{turn_id}` is not in version `{}`", version.id),
            )
        })?;
    Ok((position, turn_id))
}

pub fn thread_edit(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, _) = resolve_thread_selector(fields, "ref")?;
    let expected = optional_str(fields, "expected")?;
    let edits_value = fields
        .get("edits")
        .cloned()
        .or_else(|| fields.get("edit").cloned().map(|edit| json!([edit])))
        .ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "edit requires `edits` array",
            )
        })?;
    let edit_array = edits_value
        .as_array()
        .ok_or_else(|| error(ThreadErrorCode::InvalidRequest, "`edits` must be an array"))?;
    ensure!(!edit_array.is_empty(), "`edits` must not be empty");
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!(
                    "thread `{thread_id}` expected head `{expected}` but current head is `{}`",
                    thread.head_version
                ),
                Some(thread.head_version.clone()),
            ));
        }
    }
    let version = store::read_version(
        &tx,
        selector_version.as_deref().unwrap_or(&thread.head_version),
    )?;
    ensure!(
        version.id == thread.head_version || selector_version.is_some(),
        "edit operates on a version; pass `version` for non-head edits"
    );
    let (position, turn_id) = resolve_position_turn(&version, fields)?;
    let (turn, items) = store::read_turn_with_items(&tx, &turn_id)?;
    let mut studio_items: Vec<crate::studio::edit::Item> = items
        .into_iter()
        .map(|item| crate::studio::edit::Item {
            source: if item.reference.source.is_empty() {
                turn.provenance
                    .capture_source
                    .clone()
                    .unwrap_or_else(|| format!("thread/{thread_id}"))
            } else {
                item.reference.source
            },
            revision: if item.reference.source_revision.is_empty() {
                version.id.clone()
            } else {
                item.reference.source_revision
            },
            index: item.reference.index.max(1),
            kind: item.reference.kind,
            record_ref: item.reference.record_ref,
            value: item.value,
        })
        .collect();
    for edit_value in edit_array {
        let edit = crate::studio::edit::Edit::from_json(edit_value.clone())?;
        ensure!(
            !matches!(edit, crate::studio::edit::Edit::Insert { .. }),
            "insert edits are not supported on turns; use merge/compose"
        );
        crate::studio::edit::apply(&mut studio_items, edit)?;
    }
    ensure!(
        !studio_items.is_empty(),
        "edit removed all turn content; use exclude instead"
    );
    for item in &studio_items {
        crate::studio::validate_typed_item(item)?;
    }
    let mut body = Vec::with_capacity(studio_items.len());
    for item in studio_items {
        let reference = TurnItemRef {
            cell: String::new(),
            kind: item.kind,
            source: item.source,
            source_revision: item.revision,
            index: item.index,
            record_ref: item.record_ref,
        };
        body.push((reference, item.value));
    }
    let mut provenance = turn.provenance.clone();
    if provenance.source_kind == "terminal" || provenance.source_kind == "agent" {
        // Provenance stays source-accurate; derived_from identifies the edit.
    } else if provenance.source_kind.is_empty() {
        provenance.source_kind = "derived".to_string();
    }
    let derived = build_turn(&tx, provenance, Some(turn.turn_id.clone()), body, None)?;
    let mut turn_ids = version.turns.clone();
    turn_ids[position] = derived.turn_id.clone();
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![version.id.clone()],
        turns: turn_ids,
        created_by: created_by(fields),
        created_at: store::now(),
        message: optional_str(fields, "message")?.unwrap_or_default(),
        relation: VersionRelation::Edit,
    };
    let new_version = store::insert_version(&tx, &manifest, &[], &[])?;
    let updated = store::swap_head(
        &tx,
        &thread_id,
        Some(&thread.head_version),
        &new_version.id,
        SyncState::Pending,
    )?;
    tx.commit().context("commit edit")?;
    Ok(json!({
        "thread": updated,
        "version": new_version,
        "original_turn_id": turn.turn_id,
        "derived_turn_id": derived.turn_id,
        "turn_id": derived.turn_id,
    }))
}

pub fn thread_exclude(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, _) = resolve_thread_selector(fields, "ref")?;
    let expected = optional_str(fields, "expected")?;
    let excluded = fields
        .get("turns")
        .or_else(|| fields.get("exclude"))
        .or_else(|| fields.get("indices"))
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "exclude requires `turns` array",
            )
        })?;
    ensure!(!excluded.is_empty(), "exclude requires at least one turn");
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!("thread `{thread_id}` head mismatch"),
                Some(thread.head_version.clone()),
            ));
        }
    }
    let version = store::read_version(
        &tx,
        selector_version.as_deref().unwrap_or(&thread.head_version),
    )?;
    let mut excluded_ids = BTreeSet::new();
    for item in &excluded {
        if let Some(turn_id) = item.as_str() {
            ensure!(
                version.turns.iter().any(|candidate| candidate == turn_id),
                "turn `{turn_id}` is not in version `{}`",
                version.id
            );
            excluded_ids.insert(turn_id.to_string());
        } else if let Some(position) = item.as_u64() {
            let position = usize::try_from(position).context("turn position")?;
            ensure!(
                (1..=version.turns.len()).contains(&position),
                "turn position {position} is outside version `{}`",
                version.id
            );
            excluded_ids.insert(version.turns[position - 1].clone());
        } else {
            bail!("exclude selectors must be turn ids or 1-based positions");
        }
    }
    let remaining: Vec<String> = version
        .turns
        .iter()
        .filter(|turn_id| !excluded_ids.contains(*turn_id))
        .cloned()
        .collect();
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![version.id.clone()],
        turns: remaining,
        created_by: created_by(fields),
        created_at: store::now(),
        message: optional_str(fields, "message")?.unwrap_or_default(),
        relation: VersionRelation::Exclude,
    };
    let new_version = store::insert_version(&tx, &manifest, &[], &[])?;
    let updated = store::swap_head(
        &tx,
        &thread_id,
        Some(&thread.head_version),
        &new_version.id,
        SyncState::Pending,
    )?;
    tx.commit().context("commit exclude")?;
    Ok(json!({
        "thread": updated,
        "version": new_version,
    }))
}

pub fn thread_reorder(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, _) = resolve_thread_selector(fields, "ref")?;
    let expected = optional_str(fields, "expected")?;
    let order = fields
        .get("turns")
        .or_else(|| fields.get("order"))
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "reorder requires `turns` order array",
            )
        })?;
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!("thread `{thread_id}` head mismatch"),
                Some(thread.head_version.clone()),
            ));
        }
    }
    let version = store::read_version(
        &tx,
        selector_version.as_deref().unwrap_or(&thread.head_version),
    )?;
    let mut ordered = Vec::with_capacity(order.len());
    for item in &order {
        if let Some(turn_id) = item.as_str() {
            ordered.push(turn_id.to_string());
        } else if let Some(position) = item.as_u64() {
            let position = usize::try_from(position).context("turn position")?;
            ensure!(
                (1..=version.turns.len()).contains(&position),
                "turn position {position} is outside version `{}`",
                version.id
            );
            ordered.push(version.turns[position - 1].clone());
        } else {
            bail!("reorder selectors must be turn ids or 1-based positions");
        }
    }
    ensure!(
        ordered.len() == version.turns.len(),
        "reorder must list every turn once ({} given, {} present)",
        ordered.len(),
        version.turns.len()
    );
    let original: BTreeSet<&String> = version.turns.iter().collect();
    let ordered_set: BTreeSet<&String> = ordered.iter().collect();
    ensure!(
        original == ordered_set && ordered_set.len() == ordered.len(),
        "reorder must be a permutation of the version's turns"
    );
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![version.id.clone()],
        turns: ordered,
        created_by: created_by(fields),
        created_at: store::now(),
        message: optional_str(fields, "message")?.unwrap_or_default(),
        relation: VersionRelation::Reorder,
    };
    let new_version = store::insert_version(&tx, &manifest, &[], &[])?;
    let updated = store::swap_head(
        &tx,
        &thread_id,
        Some(&thread.head_version),
        &new_version.id,
        SyncState::Pending,
    )?;
    tx.commit().context("commit reorder")?;
    Ok(json!({
        "thread": updated,
        "version": new_version,
    }))
}

pub fn thread_undo(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let expected = optional_str(fields, "expected")?;
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!("thread `{thread_id}` head mismatch"),
                Some(thread.head_version.clone()),
            ));
        }
    }
    let head = store::read_version(&tx, &thread.head_version)?;
    let parent_id = head.parents.first().cloned().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidVersion,
            format!("version `{}` has no parent to undo to", head.id),
        )
    })?;
    let parent = store::read_version(&tx, &parent_id)?;
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![head.id.clone()],
        turns: parent.turns,
        created_by: created_by(fields),
        created_at: store::now(),
        message: format!("undo to {}", parent.id),
        relation: VersionRelation::Restore,
    };
    let new_version = store::insert_version(&tx, &manifest, &[], &[])?;
    let updated = store::swap_head(
        &tx,
        &thread_id,
        Some(&thread.head_version),
        &new_version.id,
        SyncState::Pending,
    )?;
    tx.commit().context("commit undo")?;
    Ok(json!({
        "thread": updated,
        "version": new_version,
        "restored_from": parent.id,
    }))
}

pub fn thread_restore(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, _) = resolve_thread_selector(fields, "ref")?;
    let expected = optional_str(fields, "expected")?;
    let target_version_id = optional_str(fields, "version")?
        .or(selector_version)
        .or_else(|| optional_str(fields, "checkpoint").ok().flatten())
        .ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "restore requires `version`",
            )
        })?;
    let target_version_id = resolve_version_selector(conn, &target_version_id)?;
    let tx = conn.unchecked_transaction()?;
    let thread = store::get_thread(&tx, &thread_id)?;
    if let Some(expected) = expected.as_deref() {
        if thread.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!("thread `{thread_id}` head mismatch"),
                Some(thread.head_version.clone()),
            ));
        }
    }
    let target = store::read_version(&tx, &target_version_id)?;
    let head = store::read_version(&tx, &thread.head_version)?;
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: vec![head.id.clone()],
        turns: target.turns,
        created_by: created_by(fields),
        created_at: store::now(),
        message: format!("restore {}", target.id),
        relation: VersionRelation::Restore,
    };
    let new_version = store::insert_version(&tx, &manifest, &[], &[])?;
    let updated = store::swap_head(
        &tx,
        &thread_id,
        Some(&thread.head_version),
        &new_version.id,
        SyncState::Pending,
    )?;
    tx.commit().context("commit restore")?;
    Ok(json!({
        "thread": updated,
        "version": new_version,
        "restored_from": target.id,
    }))
}

pub(crate) fn resolve_version_selector(conn: &Connection, selector: &str) -> Result<String> {
    if store::version_exists(conn, selector)? {
        return Ok(selector.to_string());
    }
    // Support `thread/<id>@<version>` refs and checkpoint/label selectors.
    if selector.starts_with("thread/") || selector.contains(":thread/") {
        let parsed: WorkRef = selector.parse()?;
        if let Some((thread, Some(version), _)) = parsed.path.thread_parts() {
            let _ = store::get_thread(conn, thread)?;
            store::read_version(conn, version)?;
            return Ok(version.to_string());
        }
    }
    if let Some(label) = selector.strip_prefix("label:") {
        let found: Option<String> = conn
            .query_row(
                "SELECT version_id FROM studio.thread_version_labels WHERE label=?1 ORDER BY created_at DESC LIMIT 1",
                [label],
                |row| row.get(0),
            )
            .optional()
            .context("resolve version label")?;
        if let Some(version) = found {
            return Ok(version);
        }
    }
    store::read_version(conn, selector).map(|version| version.id)
}

pub fn thread_versions(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let thread = store::get_thread(conn, &thread_id)?;
    let mut versions = store::version_history(conn, &thread_id)?;
    let reachable = store::reachable_versions(conn, &thread.head_version)?;
    let mut seen: BTreeSet<String> = versions.iter().map(|version| version.id.clone()).collect();
    for version in reachable {
        if seen.insert(version.id.clone()) {
            versions.push(version);
        }
    }
    let rows: Vec<Value> = versions
        .iter()
        .map(|version| {
            let mut value = serde_json::to_value(version)?;
            value["is_head"] = json!(version.id == thread.head_version);
            value["turn_count"] = json!(version.turns.len());
            value["parents"] = json!(version.parents);
            Ok(value)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "thread": thread,
        "head": thread.head_version,
        "versions": rows,
    }))
}

pub fn thread_label(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let label = required_str(fields, "label")?;
    ensure!(!label.trim().is_empty(), "label must not be empty");
    let remove = optional_bool(fields, "remove", false)?;
    if let Some(version) = optional_str(fields, "version")? {
        store::read_version(conn, &version)?;
        if remove {
            store::remove_version_label(conn, &version, &label)?;
        } else {
            store::add_version_label(conn, &version, &label)?;
        }
        return Ok(json!({
            "version": store::read_version(conn, &version)?,
        }));
    }
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let thread = store::get_thread(conn, &thread_id)?;
    let mut labels = thread.labels.clone();
    if remove {
        labels.retain(|item| item != &label);
    } else if !labels.contains(&label) {
        labels.push(label);
    }
    let updated =
        store::update_thread_metadata(conn, &thread_id, None, Some(&labels), None, None, None)?;
    Ok(json!({"thread": updated}))
}

pub fn thread_update(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let title = optional_str(fields, "title")?;
    let labels = optional_str_vec(fields, "labels")?;
    let tags = optional_str_vec(fields, "tags")?;
    let policy = optional_str(fields, "policy")?
        .map(|value| ReplicationPolicy::parse(&value))
        .transpose()?;
    let pinned = match fields.get("pinned") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "`pinned` must be a boolean",
            ))
        }
    };
    let updated = store::update_thread_metadata(
        conn,
        &thread_id,
        title.as_deref(),
        labels.as_deref(),
        tags.as_deref(),
        policy,
        pinned,
    )?;
    Ok(json!({"thread": updated}))
}

pub fn thread_archive(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let archived = optional_bool(fields, "archived", true)?;
    let updated = store::update_thread_state(conn, &thread_id, Some(archived), None, None)?;
    Ok(json!({"thread": updated, "archived": archived}))
}

pub fn thread_delete(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let (thread_id, _, _) = resolve_thread_selector(fields, "ref")?;
    let deleted = optional_bool(fields, "deleted", true)?;
    let updated = store::update_thread_state(conn, &thread_id, None, Some(deleted), None)?;
    Ok(json!({
        "thread": updated,
        "deleted": deleted,
        "tombstone": deleted,
        "reversible": true,
    }))
}

/// Load the immutable body items for a Thread ref (whole turn or one part).
pub fn resolve_thread_ref(
    conn: &Connection,
    reference: &WorkRef,
) -> Result<(Version, Turn, Vec<StoreItem>)> {
    let (thread_id, version_id, turn_id) = reference.path.thread_parts().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRef,
            format!("`{reference}` is not a thread ref"),
        )
    })?;
    let thread = store::get_thread(conn, thread_id)?;
    let version = store::read_version(conn, version_id.unwrap_or(&thread.head_version))?;
    let turn_id = turn_id.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            format!("thread ref `{reference}` must select a turn"),
        )
    })?;
    let (turn, items) = store::read_turn_with_items(conn, turn_id)?;
    let filtered = if let Some(part) = reference.part() {
        // Part selection addresses parts inside the turn's projected record.
        items
            .into_iter()
            .filter(|item| match &item.value {
                Value::Object(object) if item.reference.kind == "record" => object
                    .get("parts")
                    .and_then(Value::as_array)
                    .is_some_and(|parts| {
                        parts.iter().any(|part_value| {
                            part_value.get("seq").and_then(Value::as_u64) == Some(part as u64)
                        })
                    }),
                _ => false,
            })
            .collect()
    } else {
        items
    };
    ensure!(
        !filtered.is_empty(),
        "thread ref `{reference}` has no matching content"
    );
    Ok((
        version,
        turn,
        filtered
            .into_iter()
            .map(|item| StoreItem {
                reference: item.reference,
                value: item.value,
            })
            .collect(),
    ))
}

#[derive(Debug, Clone)]
pub struct StoreItem {
    pub reference: TurnItemRef,
    pub value: Value,
}

/// Convenience wrapper for mask/replace requests (`index` selects the body
/// item inside the addressed Turn, 1-based; `path` is a JSON pointer).
pub fn thread_edit_with_single(
    conn: &Connection,
    fields: &Map<String, Value>,
    action: &str,
) -> Result<Value> {
    let path = required_str(fields, "path")?;
    let index = optional_u64(fields, "index")?.unwrap_or(1);
    let mut edit = Map::new();
    edit.insert("action".to_string(), json!(action));
    edit.insert("index".to_string(), json!(index));
    edit.insert("path".to_string(), json!(path));
    if action == "replace" {
        let value = fields.get("value").cloned().ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "replace requires a `value` field",
            )
        })?;
        edit.insert("value".to_string(), value);
    }
    let mut next = fields.clone();
    next.insert("edits".to_string(), json!([Value::Object(edit)]));
    thread_edit(conn, &next)
}
