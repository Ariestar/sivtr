//! L01: reversible library states, the default browse filter, and undo.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::archive::store::{self, LibraryState, LibraryVisibility, SessionRow};

use super::{
    collections, ensure_op, resolve_batch, session_json, tags_for_row, AuditItem, MAX_SCAN,
};
use crate::studio::parse_request;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRequest {
    op: String,
    #[serde(default)]
    state: Option<LibraryVisibility>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    workspace: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    collection: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchRequest {
    op: String,
    sessions: Vec<super::SessionRef>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UndoRequest {
    op: String,
    id: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HistoryRequest {
    op: String,
    #[serde(default)]
    limit: Option<u32>,
}

fn optional_nonempty(value: Option<String>, field: &str) -> Result<Option<String>> {
    match value {
        Some(value) => {
            let value = value.trim().to_string();
            anyhow::ensure!(!value.is_empty(), "`{field}` must not be empty");
            Ok(Some(value))
        }
        None => Ok(None),
    }
}

pub(crate) fn state_of(conn: &Connection, global_id: &str) -> Result<LibraryState> {
    if !super::schema_ready(conn)? {
        return Ok(LibraryState::Active);
    }
    let state: Option<String> = conn
        .query_row(
            "SELECT state FROM studio_library_state WHERE session_id = ?1",
            [global_id],
            |row| row.get(0),
        )
        .optional()
        .context("failed to read the library state")?;
    match state.as_deref() {
        None => Ok(LibraryState::Active),
        Some("archived") => Ok(LibraryState::Archived),
        Some("trashed") => Ok(LibraryState::Trashed),
        Some(other) => anyhow::bail!(
            "library state `{other}` for session `{global_id}` is invalid; expected archived or trashed"
        ),
    }
}

pub(crate) fn state_map(
    conn: &Connection,
    global_ids: &[String],
) -> Result<HashMap<String, LibraryState>> {
    let mut states = HashMap::new();
    if !super::schema_ready(conn)? {
        return Ok(states);
    }
    for chunk in global_ids.chunks(400) {
        let placeholders = (0..chunk.len())
            .map(|offset| format!("?{}", offset + 1))
            .collect::<Vec<_>>()
            .join(",");
        let mut stmt = conn
            .prepare(&format!(
                "SELECT session_id, state FROM studio_library_state
                 WHERE session_id IN ({placeholders})"
            ))
            .context("failed to prepare the library state lookup")?;
        let values: Vec<&str> = chunk.iter().map(String::as_str).collect();
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("failed to read the library state lookup")?;
        for row in rows {
            let (global_id, state) = row.context("failed to read a library state")?;
            let state = match state.as_str() {
                "archived" => LibraryState::Archived,
                "trashed" => LibraryState::Trashed,
                other => anyhow::bail!(
                    "library state `{other}` for session `{global_id}` is invalid; expected archived or trashed"
                ),
            };
            states.insert(global_id, state);
        }
    }
    Ok(states)
}

pub(super) fn set_state(conn: &Connection, global_id: &str, state: LibraryState) -> Result<()> {
    match state {
        LibraryState::Active => {
            conn.execute(
                "DELETE FROM studio_library_state WHERE session_id = ?1",
                [global_id],
            )
            .context("failed to clear the library state")?;
        }
        LibraryState::Archived | LibraryState::Trashed => {
            conn.execute(
                "INSERT INTO studio_library_state (session_id, state, updated_at)
                 VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                 ON CONFLICT(session_id) DO UPDATE SET
                     state = excluded.state,
                     updated_at = excluded.updated_at",
                params![global_id, state.as_str()],
            )
            .context("failed to write the library state")?;
        }
    }
    Ok(())
}

fn audit_item_json(item: &AuditItem) -> Value {
    json!({
        "session": format!("{}/{}", item.provider, item.session_id),
        "global_id": item.global_id,
        "before": item.before,
        "after": item.after,
    })
}

pub(super) fn apply(
    conn: &Connection,
    request: Value,
    target: LibraryState,
    op_name: &str,
) -> Result<Value> {
    let request: BatchRequest = parse_request(request, op_name)?;
    ensure_op(&request.op, op_name)?;
    let rows = resolve_batch(conn, &request.sessions)?;
    let tx = conn
        .unchecked_transaction()
        .context("failed to begin the library state transaction")?;
    let mut changed = Vec::new();
    let mut unchanged = Vec::new();
    for row in &rows {
        let before = state_of(&tx, &row.global_id)?;
        if before == target {
            unchanged.push(json!({
                "session": format!("{}/{}", row.provider, row.session_id),
                "global_id": row.global_id,
                "state": target.as_str(),
            }));
            continue;
        }
        set_state(&tx, &row.global_id, target)?;
        changed.push(AuditItem {
            global_id: row.global_id.clone(),
            provider: row.provider.clone(),
            session_id: row.session_id.clone(),
            before,
            after: target,
        });
    }
    for item in &changed {
        // The overlay is not part of the postings revision; move it here so a
        // ranked-query cache cannot keep returning the session we just hid.
        store::bump_search_revision_for_global_id(&tx, &item.global_id)?;
    }
    let audit = if changed.is_empty() {
        None
    } else {
        let items =
            serde_json::to_string(&changed).context("failed to encode the library audit entry")?;
        let kind = match target {
            LibraryState::Archived => "archive",
            LibraryState::Trashed => "trash",
            LibraryState::Active => "restore",
        };
        tx.execute(
            "INSERT INTO studio_library_audit (op, items) VALUES (?1, ?2)",
            params![kind, items],
        )
        .context("failed to record the library audit entry")?;
        Some(tx.last_insert_rowid())
    };
    tx.commit()
        .context("failed to commit the library state transaction")?;
    Ok(json!({
        "op": op_name,
        "state": target.as_str(),
        "audit": audit,
        "changed": changed.iter().map(audit_item_json).collect::<Vec<_>>(),
        "unchanged": unchanged,
    }))
}

pub(super) fn undo(conn: &Connection, request: Value) -> Result<Value> {
    let request: UndoRequest = parse_request(request, "library_undo")?;
    ensure_op(&request.op, "library_undo")?;
    anyhow::ensure!(request.id > 0, "`id` must be a positive audit id");
    let audit: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT op, items, undone_at FROM studio_library_audit WHERE id = ?1",
            [request.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .context("failed to read the library audit entry")?;
    let Some((original_op, items, undone_at)) = audit else {
        anyhow::bail!("library audit entry {} was not found", request.id);
    };
    anyhow::ensure!(
        undone_at.is_none(),
        "library audit entry {} was already undone at {}",
        request.id,
        undone_at.as_deref().unwrap_or_default()
    );
    let items: Vec<AuditItem> = serde_json::from_str(&items)
        .with_context(|| format!("library audit entry {} holds invalid items", request.id))?;
    anyhow::ensure!(
        !items.is_empty(),
        "library audit entry {} holds no sessions",
        request.id
    );

    let tx = conn
        .unchecked_transaction()
        .context("failed to begin the library undo transaction")?;
    let mut conflicts = Vec::new();
    for item in &items {
        if store::session_row_by_global_id(&tx, &item.global_id)?.is_none() {
            conflicts.push(format!(
                "session `{}/{}` is no longer in the local archive",
                item.provider, item.session_id
            ));
            continue;
        }
        let current = state_of(&tx, &item.global_id)?;
        if current != item.after {
            conflicts.push(format!(
                "session `{}/{}` is `{}` but the audit expected `{}`",
                item.provider,
                item.session_id,
                current.as_str(),
                item.after.as_str()
            ));
        }
    }
    anyhow::ensure!(
        conflicts.is_empty(),
        "library audit entry {} cannot be undone: {}",
        request.id,
        conflicts.join("; ")
    );
    for item in &items {
        set_state(&tx, &item.global_id, item.before)?;
        store::bump_search_revision_for_global_id(&tx, &item.global_id)?;
    }
    tx.execute(
        "UPDATE studio_library_audit
         SET undone_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?1",
        [request.id],
    )
    .context("failed to mark the library audit entry undone")?;
    tx.commit()
        .context("failed to commit the library undo transaction")?;
    Ok(json!({
        "op": "library_undo",
        "id": request.id,
        "original_op": original_op,
        "restored": items.iter().map(|item| json!({
            "session": format!("{}/{}", item.provider, item.session_id),
            "global_id": item.global_id,
            "state": item.before.as_str(),
        })).collect::<Vec<_>>(),
    }))
}

pub(super) fn history(conn: &Connection, request: Value) -> Result<Value> {
    let request: HistoryRequest = parse_request(request, "library_history")?;
    ensure_op(&request.op, "library_history")?;
    if !super::schema_ready(conn)? {
        return Ok(json!({ "op": "library_history", "entries": Vec::<Value>::new() }));
    }
    let limit = request.limit.unwrap_or(20);
    anyhow::ensure!(
        (1..=200).contains(&limit),
        "`limit` must be between 1 and 200"
    );
    let mut stmt = conn
        .prepare(
            "SELECT id, op, at, items, undone_at FROM studio_library_audit
             ORDER BY id DESC LIMIT ?1",
        )
        .context("failed to prepare the library history query")?;
    let rows = stmt
        .query_map([i64::from(limit)], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .context("failed to read the library history")?;
    let mut entries = Vec::new();
    for row in rows {
        let (id, op, at, items, undone_at) = row.context("failed to read a library history row")?;
        let items: Vec<AuditItem> = serde_json::from_str(&items)
            .with_context(|| format!("library audit entry {id} holds invalid items"))?;
        entries.push(json!({
            "id": id,
            "op": op,
            "at": at,
            "undone_at": undone_at,
            "items": items.iter().map(audit_item_json).collect::<Vec<_>>(),
        }));
    }
    Ok(json!({ "op": "library_history", "entries": entries }))
}

fn state_counts(conn: &Connection) -> Result<Value> {
    let mut counts = BTreeMap::from([("active", 0_i64), ("archived", 0_i64), ("trashed", 0_i64)]);
    if !super::schema_ready(conn)? {
        return Ok(json!(counts));
    }
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(l.state, 'active') AS state, COUNT(*)
             FROM sessions_native s
             LEFT JOIN studio_library_state l ON l.session_id = s.global_id
             GROUP BY COALESCE(l.state, 'active')",
        )
        .context("failed to prepare the library state counts")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .context("failed to read the library state counts")?;
    for row in rows {
        let (state, count) = row.context("failed to read a library state count")?;
        anyhow::ensure!(
            matches!(state.as_str(), "active" | "archived" | "trashed"),
            "library state `{state}` is invalid; expected active, archived, or trashed"
        );
        counts.insert(
            match state.as_str() {
                "active" => "active",
                "archived" => "archived",
                _ => "trashed",
            },
            count,
        );
    }
    Ok(json!(counts))
}

struct Enrichment {
    tags: HashMap<(String, String), Vec<String>>,
    collections: HashMap<String, Vec<String>>,
}

fn enrich(conn: &Connection, rows: &[SessionRow]) -> Result<Enrichment> {
    let keys: Vec<(String, String)> = rows
        .iter()
        .map(|row| (row.provider.clone(), row.session_id.clone()))
        .collect();
    let tags = store::tags_for_sessions(conn, &keys)?;
    let collections = collections::memberships_for_rows(conn, rows, &tags)?;
    Ok(Enrichment { tags, collections })
}

pub(super) fn list(conn: &Connection, request: Value) -> Result<Value> {
    let request: ListRequest = parse_request(request, "library_list")?;
    ensure_op(&request.op, "library_list")?;
    let state = request.state.unwrap_or_default();
    let provider = optional_nonempty(request.provider, "provider")?;
    let workspace = optional_nonempty(request.workspace, "workspace")?;
    // An empty query clears the text filter instead of failing the listing.
    let query = request
        .query
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_lowercase());
    let collection = optional_nonempty(request.collection, "collection")?;
    let limit = request.limit.unwrap_or(100);
    anyhow::ensure!(limit <= 1000, "`limit` must be at most 1000");
    let offset = request.offset.unwrap_or(0);
    anyhow::ensure!(offset <= 1_000_000, "`offset` must be at most 1000000");

    let workspace_key = workspace.as_deref().map(|value| {
        crate::workspace::repo_identity(std::path::Path::new(value))
            .unwrap_or_else(|| value.to_string())
    });
    let build_query = |load_limit: usize| store::SessionListQuery {
        provider: provider.as_deref(),
        workspace_key: workspace_key.as_deref(),
        workspace_path: workspace.as_deref(),
        project: None,
        query: query.as_deref(),
        starred: None,
        tag: None,
        since: None,
        visibility: state,
        limit: load_limit,
    };

    let limit_usize = usize::try_from(limit).context("library list limit is out of range")?;
    let offset_usize = usize::try_from(offset).context("library list offset is out of range")?;
    let page = if let Some(collection) = collection.as_deref() {
        let facts = store::list_session_rows_matching(conn, &build_query(MAX_SCAN))?;
        anyhow::ensure!(
            facts.len() < MAX_SCAN,
            "library scan exceeded {MAX_SCAN} sessions; narrow the state, provider, or workspace filter"
        );
        let collection = collections::resolve(conn, collection)?;
        let explicit = collections::explicit_members(conn, &collection.id)?;
        let tags = store::tags_for_sessions(
            conn,
            &facts
                .iter()
                .map(|row| (row.provider.clone(), row.session_id.clone()))
                .collect::<Vec<_>>(),
        )?;
        let matching: Vec<SessionRow> = facts
            .into_iter()
            .filter(|row| {
                let row_tags = tags_for_row(&tags, row);
                let membership = collections::evaluate(
                    &collection,
                    row,
                    row_tags,
                    explicit.contains(&row.global_id),
                );
                membership.member
            })
            .collect();
        let total = matching.len();
        let page = matching
            .into_iter()
            .skip(offset_usize)
            .take(limit_usize)
            .collect::<Vec<_>>();
        (page, total)
    } else {
        let total = store::count_session_rows_matching(conn, &build_query(0))?;
        let load_limit = offset_usize.saturating_add(limit_usize).max(1);
        let rows = store::list_session_rows_matching(conn, &build_query(load_limit))?;
        let page = rows
            .into_iter()
            .skip(offset_usize)
            .take(limit_usize)
            .collect::<Vec<_>>();
        (page, total)
    };

    let (rows, total) = page;
    let states = state_map(
        conn,
        &rows
            .iter()
            .map(|row| row.global_id.clone())
            .collect::<Vec<_>>(),
    )?;
    let Enrichment { tags, collections } = enrich(conn, &rows)?;
    let items = rows
        .iter()
        .map(|row| {
            let row_state = states
                .get(&row.global_id)
                .copied()
                .unwrap_or(LibraryState::Active);
            let row_tags = tags_for_row(&tags, row);
            let names = collections.get(&row.global_id).cloned().unwrap_or_default();
            session_json(row, row_state, row_tags, &names)
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "op": "library_list",
        "state": state,
        "total": total,
        "count": items.len(),
        "offset": offset,
        "limit": limit,
        "items": items,
        "counts": state_counts(conn)?,
    }))
}
