//! Thread graph persistence on the shared Studio revision/cell/blob store.
//!
//! Immutable Turn and Version manifests live in `studio.db` next to the
//! reusable Studio `cells` / `blobs` / `revisions` tables. Every read verifies
//! content hashes before returning bytes to callers. Agent Runs live in a
//! node-local table and are never part of Version manifests or sync payloads.

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use super::model::*;

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ','now')";

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

pub fn hash_bytes(bytes: &[u8]) -> String {
    crate::session::attachment_hash(bytes)
}

/// Initialize the Thread schema on the shared Studio database.
pub fn init(conn: &Connection) -> Result<()> {
    crate::studio::store::init(conn).context("open shared revision store for threads")?;
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS studio.thread_spaces(
            id         TEXT PRIMARY KEY,
            name       TEXT NOT NULL,
            kind       TEXT NOT NULL CHECK(kind IN ('personal','team')),
            policy     TEXT NOT NULL CHECK(policy IN ('cloud-backed','local-only')),
            team_group TEXT,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS studio.threads(
            id                   TEXT PRIMARY KEY,
            space_id             TEXT NOT NULL REFERENCES thread_spaces(id),
            head_version         TEXT NOT NULL,
            title                TEXT NOT NULL DEFAULT '',
            labels               TEXT NOT NULL DEFAULT '[]',
            tags                 TEXT NOT NULL DEFAULT '[]',
            workspace_key        TEXT NOT NULL DEFAULT '',
            workspace_path       TEXT NOT NULL DEFAULT '',
            project              TEXT NOT NULL DEFAULT '',
            forked_from_thread   TEXT,
            forked_from_version  TEXT,
            archived             INTEGER NOT NULL DEFAULT 0,
            deleted              INTEGER NOT NULL DEFAULT 0,
            pinned               INTEGER NOT NULL DEFAULT 0,
            policy               TEXT NOT NULL DEFAULT 'inherit',
            sync_state           TEXT NOT NULL DEFAULT 'pending',
            created_by           TEXT NOT NULL DEFAULT '',
            created_at           TEXT NOT NULL,
            updated_at           TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS studio.threads_space ON threads(space_id, updated_at DESC);
        CREATE TABLE IF NOT EXISTS studio.thread_versions(
            id         TEXT PRIMARY KEY,
            manifest   BLOB NOT NULL,
            created_at TEXT NOT NULL,
            run_id     TEXT
        );
        CREATE TABLE IF NOT EXISTS studio.thread_version_labels(
            version_id TEXT NOT NULL REFERENCES thread_versions(id) ON DELETE CASCADE,
            label      TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY(version_id, label)
        );
        CREATE TABLE IF NOT EXISTS studio.thread_version_annotations(
            version_id TEXT NOT NULL REFERENCES thread_versions(id) ON DELETE CASCADE,
            position   INTEGER NOT NULL,
            kind       TEXT NOT NULL,
            label      TEXT,
            PRIMARY KEY(version_id, position, kind)
        );
        CREATE TABLE IF NOT EXISTS studio.thread_version_history(
            thread_id  TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
            version_id TEXT NOT NULL REFERENCES thread_versions(id),
            seq        INTEGER NOT NULL,
            PRIMARY KEY(thread_id, version_id)
        );
        CREATE TABLE IF NOT EXISTS studio.thread_turns(
            turn_id       TEXT PRIMARY KEY,
            content_hash  TEXT NOT NULL,
            manifest      BLOB NOT NULL,
            source_kind   TEXT NOT NULL DEFAULT '',
            provider      TEXT NOT NULL DEFAULT '',
            source_id     TEXT NOT NULL DEFAULT '',
            capture_source TEXT NOT NULL DEFAULT '',
            model         TEXT NOT NULL DEFAULT '',
            created_at    TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS studio.thread_turns_source
            ON thread_turns(capture_source, source_id);
        CREATE TABLE IF NOT EXISTS studio.thread_runs(
            id                  TEXT PRIMARY KEY,
            thread_id           TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
            base_version        TEXT NOT NULL,
            last_version        TEXT NOT NULL,
            provider            TEXT NOT NULL,
            profile_fingerprint TEXT NOT NULL,
            command             TEXT NOT NULL,
            node_id             TEXT NOT NULL,
            cwd                 TEXT NOT NULL,
            session_id          TEXT,
            status              TEXT NOT NULL CHECK(status IN ('running','idle','failed','cancelled')),
            lease_until         TEXT,
            error               TEXT,
            created_at          TEXT NOT NULL,
            updated_at          TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS studio.thread_runs_thread
            ON thread_runs(thread_id, updated_at DESC);
        CREATE UNIQUE INDEX IF NOT EXISTS studio.thread_runs_one_running
            ON thread_runs(thread_id) WHERE status='running';
        DROP TABLE IF EXISTS studio.thread_bindings;
        CREATE TABLE IF NOT EXISTS studio.thread_legacy_refs(
            session_id   TEXT NOT NULL,
            record_index INTEGER NOT NULL,
            thread_id    TEXT NOT NULL,
            version_id   TEXT NOT NULL,
            turn_id      TEXT NOT NULL,
            PRIMARY KEY(session_id, record_index)
        );
        CREATE TABLE IF NOT EXISTS studio.thread_migrations(
            source_kind TEXT NOT NULL,
            source_id   TEXT NOT NULL,
            thread_id   TEXT,
            version_id  TEXT,
            detail      TEXT,
            migrated_at TEXT NOT NULL,
            PRIMARY KEY(source_kind, source_id)
        );
        CREATE TABLE IF NOT EXISTS studio.thread_replicas(
            thread_id   TEXT PRIMARY KEY,
            remote_head TEXT NOT NULL,
            synced_at   TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS studio.thread_meta(
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        ",
    )
    .context("initialize thread schema")?;
    ensure_studio_column(conn, "threads", "pinned", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_studio_column(conn, "thread_versions", "run_id", "TEXT")?;
    ensure_default_space(conn)?;
    Ok(())
}

fn ensure_studio_column(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<()> {
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1, 'studio') WHERE name=?2)",
            params![table, column],
            |row| row.get(0),
        )
        .with_context(|| format!("inspect studio.{table} columns"))?;
    if !exists {
        conn.execute(
            &format!("ALTER TABLE studio.{table} ADD COLUMN {column} {definition}"),
            [],
        )
        .with_context(|| format!("add studio.{table}.{column}"))?;
    }
    Ok(())
}

/// Default personal/team Space policy follows the PRD: cloud-backed by
/// default, with explicit local-only as the privacy exception.
pub fn default_space_policy() -> SpacePolicy {
    SpacePolicy::CloudBacked
}

pub fn ensure_default_space(conn: &Connection) -> Result<Space> {
    if let Some(space) = get_space_optional(conn, DEFAULT_SPACE_ID)? {
        return Ok(space);
    }
    let space = Space {
        id: DEFAULT_SPACE_ID.to_string(),
        name: "Personal".to_string(),
        kind: SpaceKind::Personal,
        policy: default_space_policy(),
        team_group: None,
        created_at: now(),
    };
    insert_space(conn, &space)?;
    Ok(space)
}

pub fn insert_space(conn: &Connection, space: &Space) -> Result<()> {
    conn.execute(
        "INSERT INTO studio.thread_spaces(id,name,kind,policy,team_group,created_at)
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            space.id,
            space.name,
            match space.kind {
                SpaceKind::Personal => "personal",
                SpaceKind::Team => "team",
            },
            space.policy.as_str(),
            space.team_group,
            space.created_at,
        ],
    )
    .context("insert thread space")?;
    Ok(())
}

fn space_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Space> {
    Ok(Space {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: match row.get::<_, String>(2)?.as_str() {
            "team" => SpaceKind::Team,
            _ => SpaceKind::Personal,
        },
        policy: SpacePolicy::parse(&row.get::<_, String>(3)?).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, error.into())
        })?,
        team_group: row.get(4)?,
        created_at: row.get(5)?,
    })
}

pub fn get_space_optional(conn: &Connection, id: &str) -> Result<Option<Space>> {
    conn.query_row(
        "SELECT id,name,kind,policy,team_group,created_at FROM studio.thread_spaces WHERE id=?1",
        [id],
        space_from_row,
    )
    .optional()
    .context("read thread space")
}

pub fn get_space(conn: &Connection, id: &str) -> Result<Space> {
    get_space_optional(conn, id)?
        .ok_or_else(|| error(ThreadErrorCode::NotFound, format!("unknown space `{id}`")))
}

pub fn list_spaces(conn: &Connection) -> Result<Vec<Space>> {
    let mut stmt = conn
        .prepare("SELECT id,name,kind,policy,team_group,created_at FROM studio.thread_spaces ORDER BY created_at,id")
        .context("list spaces")?;
    let rows = stmt.query_map([], space_from_row).context("query spaces")?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("read spaces")
}

pub fn update_space_policy(conn: &Connection, id: &str, policy: SpacePolicy) -> Result<Space> {
    let changed = conn
        .execute(
            "UPDATE studio.thread_spaces SET policy=?2 WHERE id=?1",
            params![id, policy.as_str()],
        )
        .context("update space policy")?;
    ensure!(changed > 0, "unknown space `{id}`");
    get_space(conn, id)
}

pub fn ensure_group_space(conn: &Connection, group: &str) -> Result<Space> {
    let id = format!("team:{}", group.to_ascii_lowercase());
    if let Some(space) = get_space_optional(conn, &id)? {
        return Ok(space);
    }
    let space = Space {
        id: id.clone(),
        name: group.to_string(),
        kind: SpaceKind::Team,
        policy: SpacePolicy::CloudBacked,
        team_group: Some(group.to_string()),
        created_at: now(),
    };
    insert_space(conn, &space)?;
    Ok(space)
}

fn parse_json_array(text: &str, field: &str) -> Result<Vec<String>> {
    serde_json::from_str(text).with_context(|| format!("corrupt thread {field}"))
}

fn parse_fork_origin(thread: Option<String>, version: Option<String>) -> Option<ForkOrigin> {
    match (thread, version) {
        (Some(thread_id), Some(version_id)) => Some(ForkOrigin {
            thread_id,
            version_id,
        }),
        _ => None,
    }
}

fn thread_from_row(row: &rusqlite::Row<'_>) -> Result<Thread> {
    let policy_text: String = row.get("policy")?;
    let sync_text: String = row.get("sync_state")?;
    Ok(Thread {
        id: row.get("id")?,
        space_id: row.get("space_id")?,
        head_version: row.get("head_version")?,
        title: row.get("title")?,
        labels: parse_json_array(&row.get::<_, String>("labels")?, "labels")?,
        tags: parse_json_array(&row.get::<_, String>("tags")?, "tags")?,
        project: row.get("project")?,
        workspace_key: row.get("workspace_key")?,
        forked_from: parse_fork_origin(
            row.get("forked_from_thread")?,
            row.get("forked_from_version")?,
        ),
        archived: row.get::<_, i64>("archived")? != 0,
        deleted: row.get::<_, i64>("deleted")? != 0,
        pinned: row.get::<_, i64>("pinned")? != 0,
        policy: ReplicationPolicy::parse(&policy_text)?,
        sync_state: SyncState::parse(&sync_text)?,
        created_by: row.get("created_by")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

const THREAD_COLUMNS: &str = "id,space_id,head_version,title,labels,tags,workspace_key,workspace_path,project,forked_from_thread,forked_from_version,archived,deleted,pinned,policy,sync_state,created_by,created_at,updated_at";

fn query_thread(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
) -> Result<Option<Thread>> {
    let mut stmt = conn.prepare(sql).context("prepare thread query")?;
    let mut rows = stmt.query(params).context("query thread")?;
    let Some(row) = rows.next().context("read thread row")? else {
        return Ok(None);
    };
    thread_from_row(row).map(Some)
}

/// Insert a Thread row with its head Version and history entry. Head creation is
/// part of the caller's transaction when one is open.
pub fn insert_thread(conn: &Connection, thread: &Thread) -> Result<()> {
    conn.execute(
        "INSERT INTO studio.threads(
            id,space_id,head_version,title,labels,tags,workspace_key,workspace_path,project,
            forked_from_thread,forked_from_version,archived,deleted,pinned,policy,sync_state,
            created_by,created_at,updated_at
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,'',?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
        params![
            thread.id,
            thread.space_id,
            thread.head_version,
            thread.title,
            serde_json::to_string(&thread.labels)?,
            serde_json::to_string(&thread.tags)?,
            thread.workspace_key,
            thread.project,
            thread
                .forked_from
                .as_ref()
                .map(|origin| origin.thread_id.as_str()),
            thread
                .forked_from
                .as_ref()
                .map(|origin| origin.version_id.as_str()),
            i64::from(thread.archived),
            i64::from(thread.deleted),
            i64::from(thread.pinned),
            thread.policy.as_str(),
            thread.sync_state.as_str(),
            thread.created_by,
            thread.created_at,
            thread.updated_at,
        ],
    )
    .context("insert thread")?;
    add_history(conn, &thread.id, &thread.head_version)?;
    Ok(())
}

pub fn set_thread_workspace(
    conn: &Connection,
    id: &str,
    workspace_key: &str,
    workspace_path: &str,
    project: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE studio.threads SET workspace_key=?2, workspace_path=?3, project=?4 WHERE id=?1",
        params![id, workspace_key, workspace_path, project],
    )
    .context("update thread workspace facets")?;
    Ok(())
}

pub fn get_thread_optional(conn: &Connection, id: &str) -> Result<Option<Thread>> {
    let sql = format!("SELECT {THREAD_COLUMNS} FROM studio.threads WHERE id=?1");
    query_thread(conn, &sql, &[&id])
}

pub fn get_thread(conn: &Connection, id: &str) -> Result<Thread> {
    get_thread_optional(conn, id)?.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidThread,
            format!("unknown thread `{id}`"),
        )
    })
}

pub(crate) fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM studio.thread_meta WHERE key=?1",
        [key],
        |row| row.get(0),
    )
    .optional()
    .context("read thread meta")
}

pub(crate) fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO studio.thread_meta(key,value) VALUES (?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )
    .context("write thread meta")?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WorkspaceFacet {
    pub key: String,
    pub label: String,
    pub count: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn list_threads_query(
    conn: &Connection,
    space_id: Option<&str>,
    include_archived: bool,
    include_deleted: bool,
    query: Option<&str>,
    offset: u32,
    limit: u32,
    workspaces: Option<&str>,
    active: Option<bool>,
) -> Result<(usize, Vec<Thread>)> {
    let needle = query
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let filter = "WHERE (?1 IS NULL OR space_id = ?1)
       AND (?2 OR archived = 0)
       AND (?3 OR deleted = 0)
       AND (?4 = ''
            OR instr(lower(title), ?4) > 0
            OR instr(lower(tags), ?4) > 0
            OR instr(lower(project), ?4) > 0
            OR instr(lower(workspace_key), ?4) > 0)
       AND (?7 IS NULL OR workspace_key IN (SELECT value FROM json_each(?7)))
       AND (?8 IS NULL
            OR (?8 = 1 AND (pinned = 1 OR EXISTS (
                SELECT 1 FROM studio.thread_runs r
                WHERE r.thread_id = studio.threads.id AND r.status = 'running')))
            OR (?8 = 0 AND NOT (pinned = 1 OR EXISTS (
                SELECT 1 FROM studio.thread_runs r
                WHERE r.thread_id = studio.threads.id AND r.status = 'running'))))";
    let total: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM studio.threads {filter}"),
            params![
                space_id,
                include_archived,
                include_deleted,
                needle,
                0i64,
                0i64,
                workspaces,
                active
            ],
            |row| row.get(0),
        )
        .context("count threads")?;
    let total = usize::try_from(total).context("thread count out of range")?;
    let limit = if limit == 0 { -1 } else { i64::from(limit) };
    let sql = format!(
        "SELECT {THREAD_COLUMNS} FROM studio.threads {filter}
         ORDER BY updated_at DESC, id DESC LIMIT ?5 OFFSET ?6"
    );
    let mut stmt = conn.prepare(&sql).context("prepare thread list")?;
    let mut rows = stmt
        .query(params![
            space_id,
            include_archived,
            include_deleted,
            needle,
            limit,
            i64::from(offset),
            workspaces,
            active
        ])
        .context("query threads")?;
    let mut threads = Vec::new();
    while let Some(row) = rows.next().context("read thread row")? {
        threads.push(thread_from_row(row)?);
    }
    Ok((total, threads))
}

/// Workspace facets for the Thread list filter, ignoring the workspace filter
/// itself so selected options stay visible as the subset changes.
pub fn list_workspace_facets(
    conn: &Connection,
    space_id: Option<&str>,
    include_archived: bool,
    include_deleted: bool,
    query: Option<&str>,
) -> Result<Vec<WorkspaceFacet>> {
    let needle = query
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let filter = "WHERE (?1 IS NULL OR space_id = ?1)
       AND (?2 OR archived = 0)
       AND (?3 OR deleted = 0)
       AND (?4 = ''
            OR instr(lower(title), ?4) > 0
            OR instr(lower(tags), ?4) > 0
            OR instr(lower(project), ?4) > 0
            OR instr(lower(workspace_key), ?4) > 0)";
    let mut stmt = conn
        .prepare(&format!(
            "SELECT workspace_key, MAX(project), COUNT(*)
             FROM studio.threads {filter}
             GROUP BY workspace_key"
        ))
        .context("prepare workspace facets")?;
    let rows = stmt
        .query_map(
            params![space_id, include_archived, include_deleted, needle],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )
        .context("query workspace facets")?;
    let mut facets = Vec::new();
    for row in rows {
        let (key, project, count) = row.context("read workspace facet row")?;
        let count = usize::try_from(count).context("workspace facet count out of range")?;
        let label = if !project.trim().is_empty() {
            project.trim().to_string()
        } else if !key.trim().is_empty() {
            key.trim().to_string()
        } else {
            "No workspace".to_string()
        };
        facets.push(WorkspaceFacet { key, label, count });
    }
    facets.sort_by(|left, right| {
        left.label
            .to_ascii_lowercase()
            .cmp(&right.label.to_ascii_lowercase())
            .then_with(|| left.key.cmp(&right.key))
    });
    Ok(facets)
}

/// Compare-and-swap the Thread head. A stale expected head returns the current
/// head in the structured error; nothing is written.
pub fn swap_head(
    conn: &Connection,
    thread_id: &str,
    expected: Option<&str>,
    next_version: &str,
    sync_state: SyncState,
) -> Result<Thread> {
    let current = get_thread_optional(conn, thread_id)?.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidThread,
            format!("unknown thread `{thread_id}`"),
        )
    })?;
    if let Some(expected) = expected {
        if current.head_version != expected {
            return Err(error_with_head(
                ThreadErrorCode::HeadConflict,
                format!(
                    "thread `{thread_id}` expected head `{expected}` but current head is `{}`",
                    current.head_version
                ),
                Some(current.head_version.clone()),
            ));
        }
    }
    let changed = conn
        .execute(
            "UPDATE studio.threads
             SET head_version=?3, sync_state=?4, updated_at=?5
             WHERE id=?1 AND head_version=?2",
            params![
                thread_id,
                current.head_version,
                next_version,
                sync_state.as_str(),
                now()
            ],
        )
        .context("compare-and-swap thread head")?;
    if changed == 0 {
        let current = get_thread_optional(conn, thread_id)?
            .map(|thread| thread.head_version)
            .unwrap_or_default();
        return Err(error_with_head(
            ThreadErrorCode::HeadConflict,
            format!("thread `{thread_id}` head changed during update"),
            Some(current),
        ));
    }
    add_history(conn, thread_id, next_version)?;
    get_thread(conn, thread_id)
}

pub fn update_thread_state(
    conn: &Connection,
    thread_id: &str,
    archived: Option<bool>,
    deleted: Option<bool>,
    sync_state: Option<SyncState>,
) -> Result<Thread> {
    let current = get_thread(conn, thread_id)?;
    conn.execute(
        "UPDATE studio.threads SET archived=?2, deleted=?3, sync_state=?4, updated_at=?5 WHERE id=?1",
        params![
            thread_id,
            i64::from(archived.unwrap_or(current.archived)),
            i64::from(deleted.unwrap_or(current.deleted)),
            sync_state.unwrap_or(current.sync_state).as_str(),
            now()
        ],
    )
    .context("update thread state")?;
    get_thread(conn, thread_id)
}

#[allow(clippy::too_many_arguments)]
pub fn update_thread_metadata(
    conn: &Connection,
    thread_id: &str,
    title: Option<&str>,
    labels: Option<&[String]>,
    tags: Option<&[String]>,
    policy: Option<ReplicationPolicy>,
    pinned: Option<bool>,
) -> Result<Thread> {
    let current = get_thread(conn, thread_id)?;
    let labels = labels.map_or_else(|| current.labels.clone(), |items| items.to_vec());
    let tags = tags.map_or_else(|| current.tags.clone(), |items| items.to_vec());
    let title = title.unwrap_or(&current.title);
    conn.execute(
        "UPDATE studio.threads SET title=?2, labels=?3, tags=?4, policy=?5, pinned=?6, updated_at=?7 WHERE id=?1",
        params![
            thread_id,
            title,
            serde_json::to_string(&labels)?,
            serde_json::to_string(&tags)?,
            policy.unwrap_or(current.policy).as_str(),
            i64::from(pinned.unwrap_or(current.pinned)),
            now()
        ],
    )
    .context("update thread metadata")?;
    get_thread(conn, thread_id)
}

fn run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let status_text: String = row.get(10)?;
    let status = RunStatus::parse(&status_text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(10, rusqlite::types::Type::Text, error.into())
    })?;
    let command_text: String = row.get(4)?;
    let command: Vec<String> = serde_json::from_str(&command_text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, error.into())
    })?;
    Ok(Run {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        base_version: row.get(2)?,
        last_version: row.get(3)?,
        command,
        provider: row.get(5)?,
        profile_fingerprint: row.get(6)?,
        node_id: row.get(7)?,
        cwd: row.get(8)?,
        session_id: row.get(9)?,
        status,
        lease_until: row.get(11)?,
        error: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

const RUN_COLUMNS: &str = "id,thread_id,base_version,last_version,command,provider,profile_fingerprint,node_id,cwd,session_id,status,lease_until,error,created_at,updated_at";

pub fn get_run(conn: &Connection, id: &str) -> Result<Run> {
    conn.query_row(
        &format!("SELECT {RUN_COLUMNS} FROM studio.thread_runs WHERE id=?1"),
        [id],
        run_from_row,
    )
    .optional()
    .context("read thread run")?
    .ok_or_else(|| error(ThreadErrorCode::NotFound, format!("unknown run `{id}`")))
}

pub fn list_runs_for_thread(conn: &Connection, thread_id: &str) -> Result<Vec<Run>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM studio.thread_runs WHERE thread_id=?1 ORDER BY updated_at DESC, id DESC"
        ))
        .context("prepare thread runs")?;
    let rows = stmt
        .query_map([thread_id], run_from_row)
        .context("query thread runs")?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("read thread runs")
}

pub fn active_runs_for_threads(
    conn: &Connection,
    thread_ids: &[String],
) -> Result<std::collections::HashMap<String, Run>> {
    if thread_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let placeholders = std::iter::repeat_n("?", thread_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT {RUN_COLUMNS} FROM studio.thread_runs
         WHERE status='running' AND thread_id IN ({placeholders})
         ORDER BY updated_at DESC, id DESC"
    );
    let mut stmt = conn.prepare(&sql).context("prepare active runs")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(thread_ids.iter()), run_from_row)
        .context("query active runs")?;
    let mut map = std::collections::HashMap::new();
    for row in rows {
        let run = row.context("read active run")?;
        map.entry(run.thread_id.clone()).or_insert(run);
    }
    Ok(map)
}

/// Mark Runs left in `running` by a previous process as failed so a restart
/// cannot leave a Thread permanently blocked by an orphaned Run.
pub fn recover_interrupted_runs(conn: &Connection) -> Result<usize> {
    init(conn)?;
    let changed = conn
        .execute(
            "UPDATE studio.thread_runs
             SET status='failed', error=COALESCE(error, 'interrupted by daemon restart'),
                 lease_until=NULL, updated_at=?1
             WHERE status='running'",
            params![now()],
        )
        .context("recover interrupted thread runs")?;
    Ok(changed)
}

pub fn insert_run(conn: &Connection, run: &Run) -> Result<()> {
    conn.execute(
        "INSERT INTO studio.thread_runs(
            id,thread_id,base_version,last_version,provider,profile_fingerprint,command,
            node_id,cwd,session_id,status,lease_until,error,created_at,updated_at
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![
            run.id,
            run.thread_id,
            run.base_version,
            run.last_version,
            run.provider,
            run.profile_fingerprint,
            serde_json::to_string(&run.command)?,
            run.node_id,
            run.cwd,
            run.session_id,
            run.status.as_str(),
            run.lease_until,
            run.error,
            run.created_at,
            run.updated_at,
        ],
    )
    .context("insert thread run")?;
    Ok(())
}

pub fn update_run(conn: &Connection, run: &Run) -> Result<()> {
    conn.execute(
        "UPDATE studio.thread_runs SET
            base_version=?2, last_version=?3, provider=?4, profile_fingerprint=?5, command=?6,
            node_id=?7, cwd=?8, session_id=?9, status=?10, lease_until=?11, error=?12, updated_at=?13
         WHERE id=?1",
        params![
            run.id,
            run.base_version,
            run.last_version,
            run.provider,
            run.profile_fingerprint,
            serde_json::to_string(&run.command)?,
            run.node_id,
            run.cwd,
            run.session_id,
            run.status.as_str(),
            run.lease_until,
            run.error,
            run.updated_at,
        ],
    )
    .context("update thread run")?;
    Ok(())
}

/// Store one immutable Turn manifest and return its metadata. Existing turn ids
/// are immutable; attempting to overwrite one with different bytes fails.
pub fn insert_turn(
    conn: &Connection,
    turn_id: &str,
    manifest: &TurnManifest,
    created_at: &str,
) -> Result<Turn> {
    let bytes = serde_json::to_vec(manifest).context("encode turn manifest")?;
    let content_hash = hash_bytes(&bytes);
    if let Some(existing) = read_turn_optional(conn, turn_id)? {
        ensure!(
            existing.content_hash == content_hash,
            "turn `{turn_id}` already exists with different content"
        );
        return Ok(existing);
    }
    conn.execute(
        "INSERT INTO studio.thread_turns(turn_id,content_hash,manifest,source_kind,provider,source_id,capture_source,model,created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            turn_id,
            content_hash,
            bytes,
            manifest.provenance.source_kind,
            manifest.provenance.provider.as_deref().unwrap_or(""),
            manifest.provenance.source_id.as_deref().unwrap_or(""),
            manifest.provenance.capture_source.as_deref().unwrap_or(""),
            manifest.provenance.model.as_deref().unwrap_or(""),
            created_at,
        ],
    )
    .context("insert thread turn")?;
    Ok(Turn {
        turn_id: turn_id.to_string(),
        content_hash,
        provenance: manifest.provenance.clone(),
        derived_from: manifest.derived_from.clone(),
        body: manifest.body.clone(),
        created_at: created_at.to_string(),
    })
}

#[derive(Debug, Clone)]
pub struct StoredTurn {
    pub turn: Turn,
    pub manifest: TurnManifest,
}

fn read_stored_turn_optional(conn: &Connection, turn_id: &str) -> Result<Option<StoredTurn>> {
    let row: Option<(String, Vec<u8>, String)> = conn
        .query_row(
            "SELECT content_hash,manifest,created_at FROM studio.thread_turns WHERE turn_id=?1",
            [turn_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .context("read thread turn")?;
    let Some((content_hash, bytes, created_at)) = row else {
        return Ok(None);
    };
    ensure!(
        hash_bytes(&bytes) == content_hash,
        "corrupt turn manifest for `{turn_id}`"
    );
    let manifest: TurnManifest = serde_json::from_slice(&bytes).context("decode turn manifest")?;
    Ok(Some(StoredTurn {
        turn: Turn {
            turn_id: turn_id.to_string(),
            content_hash,
            provenance: manifest.provenance.clone(),
            derived_from: manifest.derived_from.clone(),
            body: manifest.body.clone(),
            created_at,
        },
        manifest,
    }))
}

pub fn read_turn_optional(conn: &Connection, turn_id: &str) -> Result<Option<Turn>> {
    let Some(stored) = read_stored_turn_optional(conn, turn_id)? else {
        return Ok(None);
    };
    // Verify every stored body cell hash on read. Missing or altered bytes are
    // hard errors, never silently skipped.
    for item in &stored.turn.body {
        crate::studio::store::get_cell(conn, &item.cell)
            .with_context(|| format!("verify turn `{turn_id}` body item"))?;
    }
    Ok(Some(stored.turn))
}

pub fn read_turn(conn: &Connection, turn_id: &str) -> Result<Turn> {
    read_turn_optional(conn, turn_id)?.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidTurn,
            format!("unknown turn `{turn_id}`"),
        )
    })
}

pub fn read_turn_items(conn: &Connection, turn_id: &str) -> Result<Vec<TurnItem>> {
    read_turn_with_items(conn, turn_id).map(|(_, items)| items)
}

/// Read one Turn manifest and its body items, verifying each cell exactly once.
pub fn read_turn_with_items(conn: &Connection, turn_id: &str) -> Result<(Turn, Vec<TurnItem>)> {
    let stored = read_stored_turn_optional(conn, turn_id)?.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidTurn,
            format!("unknown turn `{turn_id}`"),
        )
    })?;
    let mut items = Vec::with_capacity(stored.turn.body.len());
    for reference in stored.turn.body.clone() {
        let value = crate::studio::store::get_cell(conn, &reference.cell)
            .with_context(|| format!("read turn `{turn_id}` body item"))?;
        items.push(TurnItem { reference, value });
    }
    Ok((stored.turn, items))
}

fn version_from_manifest(
    id: String,
    manifest: VersionManifest,
    labels: Vec<String>,
    annotations: Vec<VersionAnnotation>,
    run_id: Option<String>,
) -> Version {
    Version {
        id,
        parents: manifest.parents,
        turns: manifest.turns,
        created_by: manifest.created_by,
        created_at: manifest.created_at,
        message: manifest.message,
        relation: manifest.relation,
        labels,
        annotations,
        run_id,
    }
}

pub fn version_turn_count(conn: &Connection, version_id: &str) -> Result<usize> {
    let row: Option<Vec<u8>> = conn
        .query_row(
            "SELECT manifest FROM studio.thread_versions WHERE id=?1",
            [version_id],
            |row| row.get(0),
        )
        .optional()
        .context("read thread version turn count")?;
    let bytes = row.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidVersion,
            format!("unknown version `{version_id}`"),
        )
    })?;
    ensure!(
        hash_bytes(&bytes) == version_id,
        "corrupt version manifest for `{version_id}`"
    );
    let manifest: VersionManifest =
        serde_json::from_slice(&bytes).context("decode version manifest")?;
    Ok(manifest.turns.len())
}

pub fn read_version_optional(conn: &Connection, version_id: &str) -> Result<Option<Version>> {
    let row: Option<(Vec<u8>, Option<String>)> = conn
        .query_row(
            "SELECT manifest, run_id FROM studio.thread_versions WHERE id=?1",
            [version_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .context("read thread version")?;
    let Some((bytes, run_id)) = row else {
        return Ok(None);
    };
    ensure!(
        hash_bytes(&bytes) == version_id,
        "corrupt version manifest for `{version_id}`"
    );
    let manifest: VersionManifest =
        serde_json::from_slice(&bytes).context("decode version manifest")?;
    let mut labels_stmt = conn
        .prepare(
            "SELECT label FROM studio.thread_version_labels WHERE version_id=?1 ORDER BY label",
        )
        .context("prepare version labels")?;
    let labels = labels_stmt
        .query_map([version_id], |row| row.get::<_, String>(0))
        .context("query version labels")?
        .collect::<rusqlite::Result<Vec<_>>>()
        .context("read version labels")?;
    let mut annotations_stmt = conn
        .prepare("SELECT position,kind,label FROM studio.thread_version_annotations WHERE version_id=?1 ORDER BY position,kind")
        .context("prepare version annotations")?;
    let annotations = annotations_stmt
        .query_map([version_id], |row| {
            Ok(VersionAnnotation {
                position: row.get::<_, i64>(0)?.max(0) as u64,
                kind: row.get(1)?,
                label: row.get(2)?,
            })
        })
        .context("query version annotations")?
        .collect::<rusqlite::Result<Vec<_>>>()
        .context("read version annotations")?;
    Ok(Some(version_from_manifest(
        version_id.to_string(),
        manifest,
        labels,
        annotations,
        run_id,
    )))
}

pub fn read_version(conn: &Connection, version_id: &str) -> Result<Version> {
    read_version_optional(conn, version_id)?.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidVersion,
            format!("unknown version `{version_id}`"),
        )
    })
}

pub fn version_exists(conn: &Connection, version_id: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM studio.thread_versions WHERE id=?1)",
        [version_id],
        |row| row.get(0),
    )
    .context("check version existence")
}

/// Persist a Version manifest. Identical bytes/different id impossible because
/// id is the hash. Labels and annotations are metadata keyed by Version id.
pub fn insert_version(
    conn: &Connection,
    manifest: &VersionManifest,
    labels: &[String],
    annotations: &[VersionAnnotation],
) -> Result<Version> {
    insert_version_with_run(conn, manifest, labels, annotations, None)
}

pub fn insert_version_with_run(
    conn: &Connection,
    manifest: &VersionManifest,
    labels: &[String],
    annotations: &[VersionAnnotation],
    run_id: Option<&str>,
) -> Result<Version> {
    let bytes = serde_json::to_vec(manifest).context("encode version manifest")?;
    let id = hash_bytes(&bytes);
    if !version_exists(conn, &id)? {
        conn.execute(
            "INSERT INTO studio.thread_versions(id,manifest,created_at,run_id) VALUES (?1,?2,?3,?4)",
            params![id, bytes, manifest.created_at, run_id],
        )
        .context("insert thread version")?;
        for label in labels {
            add_version_label(conn, &id, label)?;
        }
        for annotation in annotations {
            conn.execute(
                "INSERT OR REPLACE INTO studio.thread_version_annotations(version_id,position,kind,label) VALUES (?1,?2,?3,?4)",
                params![
                    id,
                    i64::try_from(annotation.position)?,
                    annotation.kind,
                    annotation.label
                ],
            )
            .context("insert version annotation")?;
        }
    } else {
        for label in labels {
            add_version_label(conn, &id, label)?;
        }
        for annotation in annotations {
            conn.execute(
                "INSERT OR REPLACE INTO studio.thread_version_annotations(version_id,position,kind,label) VALUES (?1,?2,?3,?4)",
                params![
                    id,
                    i64::try_from(annotation.position)?,
                    annotation.kind,
                    annotation.label
                ],
            )
            .context("insert version annotation")?;
        }
    }
    read_version(conn, &id)
}

pub fn add_version_label(conn: &Connection, version_id: &str, label: &str) -> Result<()> {
    let label = label.trim();
    ensure!(!label.is_empty(), "version label must not be empty");
    conn.execute(
        "INSERT OR IGNORE INTO studio.thread_version_labels(version_id,label,created_at) VALUES (?1,?2,?3)",
        params![version_id, label, now()],
    )
    .context("add version label")?;
    Ok(())
}

pub fn remove_version_label(conn: &Connection, version_id: &str, label: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM studio.thread_version_labels WHERE version_id=?1 AND label=?2",
        params![version_id, label],
    )
    .context("remove version label")?;
    Ok(())
}

pub fn add_history(conn: &Connection, thread_id: &str, version_id: &str) -> Result<()> {
    let next: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM studio.thread_version_history WHERE thread_id=?1",
            [thread_id],
            |row| row.get(0),
        )
        .context("next version history sequence")?;
    conn.execute(
        "INSERT OR IGNORE INTO studio.thread_version_history(thread_id,version_id,seq) VALUES (?1,?2,?3)",
        params![thread_id, version_id, next],
    )
    .context("record version history")?;
    Ok(())
}

pub fn version_history_counts(
    conn: &Connection,
    thread_ids: &[String],
) -> Result<std::collections::HashMap<String, usize>> {
    if thread_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let placeholders = std::iter::repeat_n("?", thread_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT thread_id, COUNT(*) FROM studio.thread_version_history
         WHERE thread_id IN ({placeholders}) GROUP BY thread_id"
    );
    let mut stmt = conn
        .prepare(&sql)
        .context("prepare version history counts")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(thread_ids.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .context("query version history counts")?;
    let mut counts = std::collections::HashMap::new();
    for row in rows {
        let (thread_id, count) = row.context("read version history count")?;
        counts.insert(
            thread_id,
            usize::try_from(count).context("version history count out of range")?,
        );
    }
    Ok(counts)
}

pub fn version_turn_counts(
    conn: &Connection,
    version_ids: &[String],
) -> Result<std::collections::HashMap<String, usize>> {
    if version_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let placeholders = std::iter::repeat_n("?", version_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql =
        format!("SELECT id, manifest FROM studio.thread_versions WHERE id IN ({placeholders})");
    let mut stmt = conn.prepare(&sql).context("prepare version turn counts")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(version_ids.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .context("query version turn counts")?;
    let mut counts = std::collections::HashMap::new();
    for row in rows {
        let (version_id, bytes) = row.context("read version turn count")?;
        ensure!(
            hash_bytes(&bytes) == version_id,
            "corrupt version manifest for `{version_id}`"
        );
        let manifest: VersionManifest =
            serde_json::from_slice(&bytes).context("decode version manifest")?;
        counts.insert(version_id, manifest.turns.len());
    }
    Ok(counts)
}

pub fn version_history_count(conn: &Connection, thread_id: &str) -> Result<usize> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM studio.thread_version_history WHERE thread_id=?1",
            [thread_id],
            |row| row.get(0),
        )
        .context("count version history")?;
    usize::try_from(count).context("version count out of range")
}

pub fn version_history(conn: &Connection, thread_id: &str) -> Result<Vec<Version>> {
    let mut stmt = conn
        .prepare(
            "SELECT version_id FROM studio.thread_version_history WHERE thread_id=?1 ORDER BY seq DESC",
        )
        .context("prepare version history")?;
    let ids = stmt
        .query_map([thread_id], |row| row.get::<_, String>(0))
        .context("query version history")?
        .collect::<rusqlite::Result<Vec<_>>>()
        .context("read version history")?;
    ids.into_iter().map(|id| read_version(conn, &id)).collect()
}

/// All Versions reachable from `head` by parent edges, newest first.
pub fn reachable_versions(conn: &Connection, head: &str) -> Result<Vec<Version>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(head.to_string());
    let mut out = Vec::new();
    while let Some(id) = queue.pop_front() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(version) = read_version_optional(conn, &id)? else {
            continue;
        };
        for parent in &version.parents {
            if !seen.contains(parent) {
                queue.push_back(parent.clone());
            }
        }
        out.push(version);
    }
    out.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(out)
}

pub fn is_ancestor(conn: &Connection, ancestor: &str, descendant: &str) -> Result<bool> {
    if ancestor == descendant {
        return Ok(true);
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(descendant.to_string());
    while let Some(id) = queue.pop_front() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(version) = read_version_optional(conn, &id)? else {
            ensure!(id == descendant, "missing version `{id}` in ancestry graph");
            return Ok(false);
        };
        for parent in version.parents {
            if parent == ancestor {
                return Ok(true);
            }
            if !seen.contains(&parent) {
                queue.push_back(parent);
            }
        }
    }
    Ok(false)
}

pub fn set_legacy_ref(
    conn: &Connection,
    session_id: &str,
    record_index: u64,
    thread_id: &str,
    version_id: &str,
    turn_id: &str,
) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO studio.thread_legacy_refs(session_id,record_index,thread_id,version_id,turn_id)
         VALUES (?1,?2,?3,?4,?5)",
        params![
            session_id,
            i64::try_from(record_index)?,
            thread_id,
            version_id,
            turn_id
        ],
    )
    .context("record legacy ref mapping")?;
    Ok(())
}

pub fn migration_record(
    conn: &Connection,
    source_kind: &str,
    source_id: &str,
) -> Result<Option<(Option<String>, Option<String>)>> {
    conn.query_row(
        "SELECT thread_id,version_id FROM studio.thread_migrations WHERE source_kind=?1 AND source_id=?2",
        params![source_kind, source_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .context("read migration record")
}

pub fn record_migration(
    conn: &Connection,
    source_kind: &str,
    source_id: &str,
    thread_id: Option<&str>,
    version_id: Option<&str>,
    detail: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO studio.thread_migrations(source_kind,source_id,thread_id,version_id,detail,migrated_at)
         VALUES (?1,?2,?3,?4,?5,?6)
         ON CONFLICT(source_kind,source_id) DO UPDATE SET
            thread_id=excluded.thread_id, version_id=excluded.version_id,
            detail=excluded.detail, migrated_at=excluded.migrated_at",
        params![
            source_kind,
            source_id,
            thread_id,
            version_id,
            detail,
            now()
        ],
    )
    .context("record migration")?;
    Ok(())
}

pub fn set_remote_head(conn: &Connection, thread_id: &str, remote_head: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO studio.thread_replicas(thread_id,remote_head,synced_at) VALUES (?1,?2,?3)
         ON CONFLICT(thread_id) DO UPDATE SET remote_head=excluded.remote_head, synced_at=excluded.synced_at",
        params![thread_id, remote_head, now()],
    )
    .context("record remote thread head")?;
    Ok(())
}

pub fn remote_head(conn: &Connection, thread_id: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT remote_head FROM studio.thread_replicas WHERE thread_id=?1",
        [thread_id],
        |row| row.get(0),
    )
    .optional()
    .context("read remote thread head")
}

pub fn thread_tombstone_exists(conn: &Connection, id: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM studio.threads WHERE id=?1 AND deleted=1)",
        [id],
        |row| row.get(0),
    )
    .context("check thread tombstone")
}

/// Validate an id-shaped string used in URIs/requests.
pub fn validate_id(value: &str, label: &str) -> Result<()> {
    ensure!(!value.trim().is_empty(), "{label} must not be empty");
    ensure!(
        !value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '/'),
        "{label} contains invalid characters"
    );
    Ok(())
}

/// Small SQL snippet used in tests and migrations.
pub const NOW_SQL: &str = NOW;

/// Read a JSON value column with context.
pub fn parse_json<T: serde::de::DeserializeOwned>(text: &str, label: &str) -> Result<T> {
    serde_json::from_str(text).with_context(|| format!("decode thread {label}"))
}

/// Validate a value is a JSON object, returning a clear error otherwise.
pub fn require_object<'a>(
    value: &'a Value,
    label: &str,
) -> Result<&'a serde_json::Map<String, Value>> {
    value.as_object().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            format!("{label} must be an object"),
        )
    })
}

/// Convert a Version relation string into the strict enum.
pub fn parse_relation(value: &str) -> Result<VersionRelation> {
    VersionRelation::parse(value)
        .map_err(|err| error(ThreadErrorCode::InvalidRequest, err.to_string()))
}

/// Check a `source` selector looks usable; detailed resolution happens in ops.
pub fn ensure_nonempty(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() {
        bail!("{label} must not be empty");
    }
    Ok(())
}

/// Raw version manifest bytes, verified against the Version id.
pub fn version_manifest_bytes(conn: &Connection, version_id: &str) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = conn
        .query_row(
            "SELECT manifest FROM studio.thread_versions WHERE id=?1",
            [version_id],
            |row| row.get(0),
        )
        .context("read thread version manifest")?;
    ensure!(
        hash_bytes(&bytes) == version_id,
        "corrupt version manifest for `{version_id}`"
    );
    Ok(bytes)
}

/// Raw Turn manifest bytes and created timestamp, verified against content hash.
pub fn turn_manifest_bytes(conn: &Connection, turn_id: &str) -> Result<(Vec<u8>, String)> {
    let (content_hash, bytes, created_at): (String, Vec<u8>, String) = conn
        .query_row(
            "SELECT content_hash,manifest,created_at FROM studio.thread_turns WHERE turn_id=?1",
            [turn_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .context("read thread turn manifest")?;
    ensure!(
        hash_bytes(&bytes) == content_hash,
        "corrupt turn manifest for `{turn_id}`"
    );
    Ok((bytes, created_at))
}

/// Insert a remote Version after verifying the manifest hash against its id.
pub fn insert_version_raw(
    conn: &Connection,
    version_id: &str,
    manifest_bytes: &[u8],
    labels: &[String],
    annotations: &[VersionAnnotation],
) -> Result<Version> {
    ensure!(
        hash_bytes(manifest_bytes) == version_id,
        "version `{version_id}` manifest hash mismatch"
    );
    let manifest: VersionManifest =
        serde_json::from_slice(manifest_bytes).context("decode remote version manifest")?;
    let created_at = manifest.created_at.clone();
    conn.execute(
        "INSERT OR IGNORE INTO studio.thread_versions(id,manifest,created_at) VALUES (?1,?2,?3)",
        params![version_id, manifest_bytes, created_at],
    )
    .context("insert remote thread version")?;
    for label in labels {
        add_version_label(conn, version_id, label)?;
    }
    for annotation in annotations {
        conn.execute(
            "INSERT OR REPLACE INTO studio.thread_version_annotations(version_id,position,kind,label) VALUES (?1,?2,?3,?4)",
            params![
                version_id,
                i64::try_from(annotation.position)?,
                annotation.kind,
                annotation.label
            ],
        )
        .context("insert remote version annotation")?;
    }
    read_version(conn, version_id)
}

/// Insert a remote Turn after verifying manifest bytes against its content hash.
pub fn insert_turn_raw(
    conn: &Connection,
    turn_id: &str,
    content_hash: &str,
    manifest_bytes: &[u8],
    created_at: &str,
) -> Result<Turn> {
    ensure!(
        hash_bytes(manifest_bytes) == content_hash,
        "turn `{turn_id}` manifest hash mismatch"
    );
    let manifest: TurnManifest =
        serde_json::from_slice(manifest_bytes).context("decode remote turn manifest")?;
    if let Some(existing) = read_turn_optional(conn, turn_id)? {
        ensure!(
            existing.content_hash == content_hash,
            "turn `{turn_id}` exists with different content"
        );
        return Ok(existing);
    }
    conn.execute(
        "INSERT INTO studio.thread_turns(turn_id,content_hash,manifest,source_kind,provider,source_id,capture_source,model,created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            turn_id,
            content_hash,
            manifest_bytes,
            manifest.provenance.source_kind,
            manifest.provenance.provider.as_deref().unwrap_or(""),
            manifest.provenance.source_id.as_deref().unwrap_or(""),
            manifest.provenance.capture_source.as_deref().unwrap_or(""),
            manifest.provenance.model.as_deref().unwrap_or(""),
            created_at,
        ],
    )
    .context("insert remote thread turn")?;
    Ok(Turn {
        turn_id: turn_id.to_string(),
        content_hash: content_hash.to_string(),
        provenance: manifest.provenance,
        derived_from: manifest.derived_from,
        body: manifest.body,
        created_at: created_at.to_string(),
    })
}
