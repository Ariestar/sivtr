//! One-way, idempotent materialization of legacy archive sessions and Studio
//! tables into the Thread graph.
//!
//! Existing content stays content-addressed: session captures reuse
//! `studio::store::capture`, Studio revisions reuse their cells/blobs, and
//! Studio views/checkpoints/marks become Thread heads / Version labels /
//! annotations. Re-running migration is a no-op because every migrated source
//! is recorded in `studio.thread_migrations`.

use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use super::model::*;
use super::store;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct MigrationReport {
    pub sessions: usize,
    pub revisions: usize,
    pub views: usize,
    pub branches: usize,
    pub checkpoints: usize,
    pub marks: usize,
    pub policies: usize,
    #[serde(default)]
    pub skipped: usize,
}

fn table_exists(conn: &Connection, schema: &str, table: &str) -> Result<bool> {
    conn.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM {schema}.sqlite_master WHERE type='table' AND name=?1)"
        ),
        [table],
        |row| row.get(0),
    )
    .context("check sqlite table existence")
}

fn collect_query<T>(
    conn: &Connection,
    sql: &str,
    map: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = conn.prepare(sql).context("prepare migration query")?;
    let rows = stmt.query_map([], map).context("query migration rows")?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("read migration rows")
}

fn deterministic_id(tag: &str) -> String {
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_URL, tag.as_bytes()).to_string()
}

pub fn turn_id_for_revision_item(revision: &str, position: usize) -> String {
    deterministic_id(&format!("sivtr:thread:turn:{revision}:{position}"))
}

const LEGACY_SESSION_WATERMARK_KEY: &str = "legacy_session_max_id_v1";

fn legacy_session_watermark(conn: &Connection) -> Result<i64> {
    if !table_exists(conn, "main", "sessions")? {
        return Ok(0);
    }
    conn.query_row("SELECT COALESCE(MAX(id),0) FROM main.sessions", [], |row| {
        row.get(0)
    })
    .context("read legacy session watermark")
}

/// Run the one-way legacy migration at most once per legacy session watermark.
/// Repeated Thread reads skip archive scanning entirely; explicit
/// `thread_migrate` still forces a full idempotent pass for new legacy rows.
pub fn migrate_once(conn: &Connection) -> Result<()> {
    store::init(conn)?;
    let watermark = legacy_session_watermark(conn)?;
    let stored = store::meta_get(conn, LEGACY_SESSION_WATERMARK_KEY)?
        .and_then(|value| value.parse::<i64>().ok());
    if stored.is_some_and(|stored| stored >= watermark) {
        return Ok(());
    }
    migrate_all(conn)?;
    Ok(())
}

/// Run all migrations. Idempotent; safe to call explicitly at any time.
pub fn migrate_all(conn: &Connection) -> Result<MigrationReport> {
    store::init(conn)?;
    let mut report = MigrationReport::default();
    if table_exists(conn, "main", "sessions")? {
        migrate_sessions(conn, &mut report)?;
    }
    migrate_studio(conn, &mut report)?;
    migrate_drive_policy(conn, &mut report)?;
    let watermark = legacy_session_watermark(conn)?;
    store::meta_set(conn, LEGACY_SESSION_WATERMARK_KEY, &watermark.to_string())?;
    Ok(report)
}

struct SessionSeed {
    provider: String,
    session_id: Option<String>,
    global_id: String,
    title: Option<String>,
    cwd: Option<String>,
    workspace_key: String,
    project: String,
    started_at: Option<String>,
    ended_at: Option<String>,
    parent_global_id: Option<String>,
    relation: Option<String>,
    library_state: Option<String>,
    tags: Vec<String>,
}

fn session_seeds(conn: &Connection) -> Result<Vec<SessionSeed>> {
    let has_tags = table_exists(conn, "main", "session_tags")?;
    let has_library_state = table_exists(conn, "main", "studio_library_state")?;
    let mut tag_stmt = if has_tags {
        Some(
            conn.prepare(
                "SELECT tag FROM main.session_tags WHERE provider=?1 AND session_id=?2 ORDER BY tag",
            )
            .context("prepare session tag scan")?,
        )
    } else {
        None
    };
    let mut library_stmt = if has_library_state {
        Some(
            conn.prepare("SELECT state FROM main.studio_library_state WHERE session_id=?1")
                .context("prepare library state scan")?,
        )
    } else {
        None
    };
    let mut stmt = conn
        .prepare(
            "SELECT s.provider, s.session_id, s.global_id, s.title, s.cwd, s.workspace_key,
                    s.project, s.started_at, s.ended_at, s.parent_global_id, s.relation
             FROM main.sessions_native s
             ORDER BY COALESCE(s.started_at, s.ended_at, s.synced_at) ASC, s.id ASC",
        )
        .context("prepare session migration scan")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
            ))
        })
        .context("query sessions for migration")?;
    let mut seeds = Vec::new();
    for row in rows {
        let (
            provider,
            session_id,
            global_id,
            title,
            cwd,
            workspace_key,
            project,
            started_at,
            ended_at,
            parent_global_id,
            relation,
        ) = row.context("read session migration row")?;
        let mut tags = Vec::new();
        if let (Some(tag_stmt), Some(native_id)) = (tag_stmt.as_mut(), session_id.as_deref()) {
            let mut tag_rows = tag_stmt
                .query(params![provider, native_id])
                .context("query session tags")?;
            while let Some(tag_row) = tag_rows.next().context("read session tag row")? {
                tags.push(
                    tag_row
                        .get::<_, String>(0)
                        .context("read session migration tag")?,
                );
            }
        }
        let library_state = if let Some(library_stmt) = library_stmt.as_mut() {
            library_stmt
                .query_row([&global_id], |row| row.get::<_, String>(0))
                .optional()
                .context("read library state")?
        } else {
            None
        };
        seeds.push(SessionSeed {
            provider,
            session_id,
            global_id,
            title,
            cwd,
            workspace_key,
            project,
            started_at,
            ended_at,
            parent_global_id,
            relation,
            library_state,
            tags,
        });
    }
    Ok(seeds)
}

fn migrate_sessions(conn: &Connection, report: &mut MigrationReport) -> Result<()> {
    let seeds = session_seeds(conn)?;
    let tx = conn
        .unchecked_transaction()
        .context("begin legacy session migration")?;
    for seed in &seeds {
        if store::migration_record(&tx, "session", &seed.global_id)?.is_some() {
            report.skipped += 1;
            continue;
        }
        materialize_session_in_tx(&tx, seed)?;
        report.sessions += 1;
    }
    // Second pass: wire archive fork/resume lineage now that every session has
    // an identity, without creating a duplicate lineage table.
    for seed in &seeds {
        let (Some(parent), Some(relation)) = (&seed.parent_global_id, &seed.relation) else {
            continue;
        };
        let Some((Some(thread_id), _)) = store::migration_record(&tx, "session", &seed.global_id)?
        else {
            continue;
        };
        let Some((Some(parent_thread), Some(parent_version))) =
            store::migration_record(&tx, "session", parent)?
        else {
            continue;
        };
        if parent_thread == thread_id {
            continue;
        }
        let existing: Option<(Option<String>, Option<String>)> = tx
            .query_row(
                "SELECT forked_from_thread,forked_from_version FROM studio.threads WHERE id=?1",
                [&thread_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if existing.is_some_and(|(_, version)| version.is_some()) {
            continue;
        }
        if matches!(relation.as_str(), "fork" | "resume") {
            tx.execute(
                "UPDATE studio.threads SET forked_from_thread=?2, forked_from_version=?3 WHERE id=?1",
                params![thread_id, parent_thread, parent_version],
            )
            .context("wire migrated session lineage")?;
        }
    }
    tx.commit().context("commit legacy session migration")?;
    Ok(())
}

fn materialize_session(conn: &Connection, seed: &SessionSeed) -> Result<(String, String)> {
    let tx = conn
        .unchecked_transaction()
        .context("begin session thread materialization")?;
    let out = materialize_session_in_tx(&tx, seed)?;
    tx.commit()
        .context("commit session thread materialization")?;
    Ok(out)
}

fn materialize_session_in_tx(
    tx: &rusqlite::Transaction<'_>,
    seed: &SessionSeed,
) -> Result<(String, String)> {
    let studio_revision = crate::studio::store::capture_in_tx(tx, &seed.global_id)
        .with_context(|| format!("capture legacy session `{}`", seed.global_id))?;
    let items = crate::studio::store::items(tx, &studio_revision)
        .with_context(|| format!("load captured revision `{studio_revision}`"))?;
    let thread_id = deterministic_id(&format!("sivtr:thread:session:{}", seed.global_id));
    let created_at = seed
        .started_at
        .clone()
        .or_else(|| seed.ended_at.clone())
        .unwrap_or_else(store::now);
    let provider_agent = crate::agents::AgentProvider::parse(&seed.provider);
    let agent_kind = seed.provider != "terminal";

    let drafts = draft_turns(seed, &items, &studio_revision, provider_agent.as_ref())?;
    let mut turn_ids = Vec::with_capacity(drafts.len());
    let mut turn_index_by_record = Vec::new();
    for (position, draft) in drafts.into_iter().enumerate() {
        let turn_id = if let Some(record_index) = draft.legacy_record_index {
            deterministic_id(&format!(
                "sivtr:thread:session:{}:record:{record_index}",
                seed.global_id
            ))
        } else {
            turn_id_for_revision_item(&studio_revision, position)
        };
        let mut body = Vec::with_capacity(draft.items.len());
        for (item_position, item) in draft.items.iter().enumerate() {
            let cell = crate::studio::store::put_cell(tx, &item.value)?;
            body.push(TurnItemRef {
                cell,
                kind: item.kind.clone(),
                source: item.source.clone(),
                source_revision: if item.revision.is_empty() {
                    studio_revision.clone()
                } else {
                    item.revision.clone()
                },
                index: item.index,
                record_ref: item.record_ref.clone().or_else(|| {
                    draft.provenance.original_ref.clone().and_then(|_| {
                        if item.kind == "record" {
                            item.record_ref.clone()
                        } else {
                            None
                        }
                    })
                }),
            });
            let _ = item_position;
        }
        let manifest = TurnManifest {
            schema_version: THREAD_SCHEMA_VERSION,
            provenance: draft.provenance,
            derived_from: None,
            body,
        };
        let turn = store::insert_turn(tx, &turn_id, &manifest, &created_at)?;
        turn_ids.push(turn.turn_id.clone());
        if let Some(record_index) = draft.legacy_record_index {
            turn_index_by_record.push((record_index, turn.turn_id.clone()));
        }
        if let Some(item) = items.get(position) {
            let _ = item;
        }
    }
    let _ = agent_kind;
    let _ = seed.cwd;

    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents: Vec::new(),
        turns: turn_ids.clone(),
        created_by: "migration".to_string(),
        created_at: created_at.clone(),
        message: "migrated capture source".to_string(),
        relation: VersionRelation::Import,
    };
    let version = store::insert_version(tx, &manifest, &[], &[])?;
    let labels: Vec<String> = Vec::new();
    let thread = Thread {
        id: thread_id.clone(),
        space_id: DEFAULT_SPACE_ID.to_string(),
        head_version: version.id.clone(),
        title: seed
            .title
            .clone()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "{} {}",
                    seed.provider,
                    seed.session_id.as_deref().unwrap_or(&seed.global_id)
                )
            }),
        labels,
        tags: seed.tags.clone(),
        project: seed.project.clone(),
        workspace_key: seed.workspace_key.clone(),
        forked_from: None,
        pinned: false,
        archived: seed.library_state.as_deref() == Some("archived"),
        deleted: seed.library_state.as_deref() == Some("trashed"),
        policy: ReplicationPolicy::Inherit,
        sync_state: SyncState::Pending,
        created_by: "migration".to_string(),
        created_at: created_at.clone(),
        updated_at: store::now(),
    };
    store::insert_thread(tx, &thread)?;
    if let Some(cwd) = &seed.cwd {
        store::set_thread_workspace(tx, &thread_id, &seed.workspace_key, cwd, &seed.project)?;
    }
    for (record_index, turn_id) in turn_index_by_record {
        store::set_legacy_ref(
            tx,
            &seed.global_id,
            record_index,
            &thread_id,
            &version.id,
            &turn_id,
        )?;
    }
    store::record_migration(
        tx,
        "session",
        &seed.global_id,
        Some(&thread_id),
        Some(&version.id),
        Some(&seed.provider),
    )?;
    if store::migration_record(tx, "studio_revision", &studio_revision)?.is_none() {
        store::record_migration(
            tx,
            "studio_revision",
            &studio_revision,
            Some(&thread_id),
            Some(&version.id),
            Some("session_capture"),
        )?;
    }
    Ok((thread_id, version.id))
}

struct TurnDraft {
    provenance: TurnProvenance,
    items: Vec<crate::studio::edit::Item>,
    legacy_record_index: Option<u64>,
}

fn draft_turns(
    seed: &SessionSeed,
    items: &[crate::studio::edit::Item],
    studio_revision: &str,
    provider: Option<&crate::agents::AgentProvider>,
) -> Result<Vec<TurnDraft>> {
    let record_count = items.iter().filter(|item| item.kind == "record").count();
    if record_count > 0 {
        let mut drafts: Vec<TurnDraft> = Vec::new();
        let mut extra_events = Vec::new();
        let mut record_position = 0u64;
        for item in items {
            if item.kind == "record" {
                record_position += 1;
                let record: crate::record::WorkRecord = serde_json::from_value(item.value.clone())
                    .context("decode captured record during migration")?;
                let provenance = TurnProvenance {
                    source_kind: if seed.provider == "terminal" {
                        "terminal".to_string()
                    } else {
                        "agent".to_string()
                    },
                    provider: provider.map(|provider| provider.command_name().to_string()),
                    source_id: seed.session_id.clone(),
                    capture_source: Some(seed.global_id.clone()),
                    event_start: Some(record_position),
                    event_end: Some(record_position),
                    started_at: record.time.started_at.clone(),
                    ended_at: record.time.ended_at.clone(),
                    model: None,
                    execution: Some(json!({
                        "outcome": record.status.as_ref().map(|status| format!("{:?}", status.outcome).to_ascii_lowercase()),
                        "exit_code": record.status.as_ref().and_then(|status| status.exit_code),
                    })),
                    original_ref: Some(record.work_ref.to_string()),
                };
                drafts.push(TurnDraft {
                    provenance,
                    items: vec![item.clone()],
                    legacy_record_index: Some(record_position),
                });
            } else {
                extra_events.push(item.clone());
            }
        }
        if !extra_events.is_empty() {
            if let Some(last) = drafts.last_mut() {
                last.items.extend(extra_events);
            } else {
                drafts.push(TurnDraft {
                    provenance: TurnProvenance {
                        source_kind: "import".into(),
                        provider: provider.map(|provider| provider.command_name().to_string()),
                        source_id: seed.session_id.clone(),
                        capture_source: Some(seed.global_id.clone()),
                        ..Default::default()
                    },
                    items: extra_events,
                    legacy_record_index: None,
                });
            }
        }
        return Ok(drafts);
    }

    // Native event session: group into the same logical rounds the legacy
    // projection produced, preserving leading events in the first Turn.
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let events: Vec<Option<crate::session::SessionEvent>> = items
        .iter()
        .map(|item| serde_json::from_value(item.value.clone()).ok())
        .collect();
    let blocks: Vec<crate::agents::AgentBlock> = events
        .iter()
        .filter_map(|event| event.as_ref().and_then(crate::session::block_from_event))
        .collect();
    let ranges = if blocks.len() == events.len() {
        crate::record::chat_turn_ranges(&blocks)
    } else {
        Vec::new()
    };
    let Some(provider) = provider else {
        return Ok(vec![TurnDraft {
            provenance: event_provenance(
                seed,
                provider,
                items,
                0,
                items.len().saturating_sub(1),
                None,
            ),
            items: items.to_vec(),
            legacy_record_index: Some(1),
        }]);
    };
    if ranges.is_empty() {
        return Ok(vec![TurnDraft {
            provenance: event_provenance(
                seed,
                Some(provider),
                items,
                0,
                items.len().saturating_sub(1),
                Some(1),
            ),
            items: items.to_vec(),
            legacy_record_index: Some(1),
        }]);
    }
    let mut drafts = Vec::new();
    let mut prefix_start = 0usize;
    let mut record_index = 0u64;
    let mut first = true;
    for (start, end) in ranges {
        let sub_session = crate::agents::AgentSession {
            path: std::path::PathBuf::new(),
            id: seed
                .session_id
                .clone()
                .or_else(|| Some(seed.global_id.clone())),
            cwd: seed.cwd.clone(),
            title: seed.title.clone(),
            blocks: blocks[start..end].to_vec(),
        };
        let produced = crate::record::WorkRecord::chat_turns(provider.clone(), &sub_session).len();
        if produced == 0 && !first {
            continue;
        }
        let body_start = if first { prefix_start } else { start };
        first = false;
        prefix_start = end;
        record_index += 1;
        let body = items[body_start..end].to_vec();
        let mut provenance = event_provenance(
            seed,
            Some(provider),
            items,
            body_start,
            end.saturating_sub(1),
            Some(record_index),
        );
        provenance.original_ref = Some(format!("session/{}/{}", seed.global_id, record_index));
        drafts.push(TurnDraft {
            provenance,
            items: body,
            legacy_record_index: Some(record_index),
        });
    }
    if drafts.is_empty() {
        // Every range was filtered by projection; keep the full timeline as one
        // Turn so no source content is lost.
        drafts.push(TurnDraft {
            provenance: event_provenance(
                seed,
                Some(provider),
                items,
                0,
                items.len().saturating_sub(1),
                Some(1),
            ),
            items: items.to_vec(),
            legacy_record_index: Some(1),
        });
    }
    let _ = studio_revision;
    Ok(drafts)
}

fn event_provenance(
    seed: &SessionSeed,
    provider: Option<&crate::agents::AgentProvider>,
    items: &[crate::studio::edit::Item],
    start: usize,
    end: usize,
    record_index: Option<u64>,
) -> TurnProvenance {
    let slice = items
        .get(start..=end.min(items.len().saturating_sub(1)))
        .unwrap_or(&[]);
    let mut started_at = None;
    let mut ended_at = None;
    let mut model = None;
    for item in slice {
        if let Ok(crate::session::SessionEvent::Message { at: Some(at), .. }) =
            serde_json::from_value::<crate::session::SessionEvent>(item.value.clone())
        {
            if started_at.is_none() {
                started_at = Some(at.clone());
            }
            ended_at = Some(at);
        }
        if let Ok(crate::session::SessionEvent::Usage {
            model: Some(found), ..
        }) = serde_json::from_value::<crate::session::SessionEvent>(item.value.clone())
        {
            model = Some(found);
        }
    }
    let event_start = slice.first().map(|item| item.index);
    let event_end = slice.last().map(|item| item.index);
    TurnProvenance {
        source_kind: "agent".to_string(),
        provider: provider.map(|provider| provider.command_name().to_string()),
        source_id: seed.session_id.clone(),
        capture_source: Some(seed.global_id.clone()),
        event_start: event_start.or(record_index),
        event_end: event_end.or(record_index),
        started_at: started_at.or_else(|| seed.started_at.clone()),
        ended_at: ended_at.or_else(|| seed.ended_at.clone()),
        model,
        execution: None,
        original_ref: None,
    }
}

/// Migrate Studio revisions, views, branches, checkpoints and marks.
fn migrate_studio(conn: &Connection, report: &mut MigrationReport) -> Result<()> {
    if !table_exists(conn, "studio", "revisions")? {
        return Ok(());
    }
    let revisions: Vec<String> = collect_query(
        conn,
        "SELECT hash FROM studio.revisions ORDER BY created, hash",
        |row| row.get::<_, String>(0),
    )?;
    let mut memo = std::collections::HashMap::new();
    for revision in &revisions {
        if store::migration_record(conn, "studio_revision", revision)?.is_some() {
            report.skipped += 1;
            continue;
        }
        let mut stack = Vec::new();
        migrate_revision(conn, revision, &mut memo, &mut stack, report)?;
    }
    migrate_views(conn, report)?;
    migrate_branches(conn, report)?;
    migrate_checkpoints_and_marks(conn, report)?;
    Ok(())
}

fn revision_source_thread(conn: &Connection, revision: &str) -> Result<Option<String>> {
    if let Some((Some(thread_id), _)) = store::migration_record(conn, "studio_revision", revision)?
    {
        return Ok(Some(thread_id));
    }
    let items = crate::studio::store::items(conn, revision)?;
    for item in items {
        if let Some((Some(thread_id), _)) = store::migration_record(conn, "session", &item.source)?
        {
            return Ok(Some(thread_id));
        }
    }
    Ok(None)
}

fn migrate_revision(
    conn: &Connection,
    revision: &str,
    memo: &mut std::collections::HashMap<String, String>,
    stack: &mut Vec<String>,
    report: &mut MigrationReport,
) -> Result<String> {
    if let Some(found) = memo.get(revision) {
        return Ok(found.clone());
    }
    if let Some((_, Some(version_id))) = store::migration_record(conn, "studio_revision", revision)?
    {
        memo.insert(revision.to_string(), version_id.clone());
        return Ok(version_id);
    }
    ensure!(
        !stack.iter().any(|id| id == revision),
        "studio revision lineage contains a cycle at `{revision}`"
    );
    stack.push(revision.to_string());
    let items = crate::studio::store::items(conn, revision)
        .with_context(|| format!("load studio revision `{revision}`"))?;

    let mut parent_revisions: Vec<String> = Vec::new();
    let mut relation = VersionRelation::Import;
    if table_exists(conn, "studio", "lineage_edges")? {
        let mut stmt = conn
            .prepare(
                "SELECT parent_revision, relation FROM studio.lineage_edges
                 WHERE child_kind='revision' AND child_id=?1 AND parent_kind='revision'
                 ORDER BY position",
            )
            .context("prepare studio revision lineage")?;
        let rows = stmt
            .query_map([revision], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("query studio revision lineage")?
            .collect::<rusqlite::Result<Vec<_>>>()
            .context("read studio revision lineage")?;
        for (parent, rel) in rows {
            ensure!(
                !parent.trim().is_empty(),
                "studio revision `{revision}` has an empty lineage parent"
            );
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM studio.revisions WHERE hash=?1)",
                    [&parent],
                    |row| row.get(0),
                )
                .context("check studio revision parent")?;
            ensure!(
                exists,
                "studio revision `{revision}` references missing parent `{parent}`"
            );
            parent_revisions.push(parent);
            if relation == VersionRelation::Import {
                relation = VersionRelation::parse(&rel).unwrap_or(VersionRelation::Import);
            }
        }
    }
    let mut parents = Vec::new();
    for parent in &parent_revisions {
        let parent_version = migrate_revision(conn, parent, memo, stack, report)?;
        parents.push(parent_version);
    }
    stack.pop();

    let created_at: String = conn
        .query_row(
            "SELECT created FROM studio.revisions WHERE hash=?1",
            [revision],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(store::now);
    let tx = conn.unchecked_transaction()?;
    let mut turn_ids = Vec::with_capacity(items.len());
    for (position, item) in items.iter().enumerate() {
        let cell = crate::studio::store::put_cell(&tx, &item.value)?;
        let turn_id = turn_id_for_revision_item(revision, position);
        let provenance = TurnProvenance {
            source_kind: "revision".to_string(),
            provider: None,
            source_id: Some(revision.to_string()),
            capture_source: if item.source.is_empty() {
                None
            } else {
                Some(item.source.clone())
            },
            event_start: Some(item.index),
            event_end: Some(item.index),
            started_at: None,
            ended_at: None,
            model: None,
            execution: None,
            original_ref: item.record_ref.clone(),
        };
        let manifest = TurnManifest {
            schema_version: THREAD_SCHEMA_VERSION,
            provenance,
            derived_from: None,
            body: vec![TurnItemRef {
                cell,
                kind: item.kind.clone(),
                source: item.source.clone(),
                source_revision: if item.revision.is_empty() {
                    revision.to_string()
                } else {
                    item.revision.clone()
                },
                index: item.index,
                record_ref: item.record_ref.clone(),
            }],
        };
        store::insert_turn(&tx, &turn_id, &manifest, &created_at)?;
        turn_ids.push(turn_id);
    }
    let manifest = VersionManifest {
        schema_version: THREAD_SCHEMA_VERSION,
        parents,
        turns: turn_ids,
        created_by: "migration".to_string(),
        created_at,
        message: "migrated studio revision".to_string(),
        relation,
    };
    let version = store::insert_version(&tx, &manifest, &[], &[])?;
    store::record_migration(
        &tx,
        "studio_revision",
        revision,
        revision_source_thread(&tx, revision)?.as_deref(),
        Some(&version.id),
        Some("studio_revision"),
    )?;
    tx.commit().context("commit migrated studio revision")?;
    memo.insert(revision.to_string(), version.id.clone());
    report.revisions += 1;
    Ok(version.id)
}

fn migrate_views(conn: &Connection, report: &mut MigrationReport) -> Result<()> {
    let table = table_exists(conn, "studio", "heads")?;
    if !table {
        return Ok(());
    }
    let rows: Vec<(String, String)> = collect_query(
        conn,
        "SELECT h.name, t.revision FROM studio.heads h
         JOIN studio.timeline t ON t.name=h.name AND t.position=h.position
         ORDER BY h.name",
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut memo = std::collections::HashMap::new();
    for (name, revision) in rows {
        if store::migration_record(conn, "view", &name)?.is_some() {
            report.skipped += 1;
            continue;
        }
        let version_id = {
            let mut stack = Vec::new();
            migrate_revision(conn, &revision, &mut memo, &mut stack, report)?
        };
        let source_thread = revision_source_thread(conn, &revision)?.unwrap_or_default();
        let version = store::read_version(conn, &version_id)?;
        store::add_version_label(conn, &version.id, &name)?;
        store::add_version_label(conn, &version.id, &format!("view:{name}"))?;
        let existing: Option<(String, String)> = conn
            .query_row(
                "SELECT id,head_version FROM studio.threads WHERE id=?1",
                [&source_thread],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let thread_id = if existing
            .as_ref()
            .is_some_and(|(_, head)| head == &version.id)
        {
            // The view head is the source Thread's head; the view is a label.
            source_thread.clone()
        } else {
            let id = deterministic_id(&format!("sivtr:thread:view:{name}"));
            let title: String = conn
                .query_row(
                    "SELECT title FROM studio.threads WHERE id=?1",
                    [&source_thread],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_else(|| name.clone());
            let thread = Thread {
                id: id.clone(),
                space_id: DEFAULT_SPACE_ID.to_string(),
                head_version: version.id.clone(),
                title: format!("{title} ({name})"),
                labels: vec![format!("view:{name}")],
                tags: Vec::new(),
                project: String::new(),
                workspace_key: String::new(),
                forked_from: Some(ForkOrigin {
                    thread_id: source_thread.clone(),
                    version_id: version.id.clone(),
                }),
                pinned: false,
                archived: false,
                deleted: false,
                policy: ReplicationPolicy::Inherit,
                sync_state: SyncState::Pending,
                created_by: "migration".to_string(),
                created_at: version.created_at.clone(),
                updated_at: store::now(),
            };
            store::insert_thread(conn, &thread)?;
            id
        };
        store::record_migration(
            conn,
            "view",
            &name,
            Some(&thread_id),
            Some(&version.id),
            Some("studio_view"),
        )?;
        report.views += 1;
    }
    Ok(())
}

fn migrate_branches(conn: &Connection, report: &mut MigrationReport) -> Result<()> {
    if !table_exists(conn, "studio", "branches")? {
        return Ok(());
    }
    let rows: Vec<(String, String)> = collect_query(
        conn,
        "SELECT session, revision FROM studio.branches ORDER BY session",
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut memo = std::collections::HashMap::new();
    for (session, revision) in rows {
        if store::migration_record(conn, "branch", &session)?.is_some() {
            report.skipped += 1;
            continue;
        }
        let version_id = {
            let mut stack = Vec::new();
            migrate_revision(conn, &revision, &mut memo, &mut stack, report)?
        };
        let source_thread = revision_source_thread(conn, &revision)?.unwrap_or_default();
        let version = store::read_version(conn, &version_id)?;
        if let Some((Some(session_thread), _)) = store::migration_record(conn, "session", &session)?
        {
            // Archive branch session already has a Thread; ensure its head
            // points at the exact Studio revision and record fork origin.
            let parent = branch_parent_session(conn, &session)?;
            let parent_mapping = match parent {
                Some(parent) => store::migration_record(conn, "session", &parent)?,
                None => None,
            };
            let (fork_thread, fork_version) = match parent_mapping {
                Some((Some(thread), Some(version))) => (Some(thread), Some(version)),
                _ => (Some(source_thread.clone()), Some(version.id.clone())),
            };
            conn.execute(
                "UPDATE studio.threads
                 SET head_version=?2,
                     forked_from_thread=COALESCE(forked_from_thread, ?3),
                     forked_from_version=COALESCE(forked_from_version, ?4),
                     updated_at=?5
                 WHERE id=?1",
                params![
                    session_thread,
                    version.id,
                    fork_thread,
                    fork_version,
                    store::now()
                ],
            )
            .context("update migrated branch head")?;
            store::add_history(conn, &session_thread, &version.id)?;
            store::record_migration(
                conn,
                "branch",
                &session,
                Some(&session_thread),
                Some(&version.id),
                Some("studio_branch"),
            )?;
        } else {
            let id = deterministic_id(&format!("sivtr:thread:branch:{session}"));
            let thread = Thread {
                id: id.clone(),
                space_id: DEFAULT_SPACE_ID.to_string(),
                head_version: version.id.clone(),
                title: format!("Branch {}", &session[..8.min(session.len())]),
                labels: vec!["studio-branch".to_string()],
                tags: Vec::new(),
                project: String::new(),
                workspace_key: String::new(),
                forked_from: Some(ForkOrigin {
                    thread_id: source_thread.clone(),
                    version_id: version.id.clone(),
                }),
                pinned: false,
                archived: false,
                deleted: false,
                policy: ReplicationPolicy::Inherit,
                sync_state: SyncState::Pending,
                created_by: "migration".to_string(),
                created_at: version.created_at.clone(),
                updated_at: store::now(),
            };
            store::insert_thread(conn, &thread)?;
            store::record_migration(
                conn,
                "branch",
                &session,
                Some(&id),
                Some(&version.id),
                Some("studio_branch"),
            )?;
        }
        report.branches += 1;
    }
    Ok(())
}

fn branch_parent_session(conn: &Connection, branch: &str) -> Result<Option<String>> {
    if table_exists(conn, "studio", "lineage_edges")? {
        let parent = conn
            .query_row(
                "SELECT parent_id FROM studio.lineage_edges
                 WHERE child_kind='branch' AND child_id=?1 AND parent_kind='session'
                 ORDER BY position LIMIT 1",
                [branch],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .context("read branch source session")?;
        if parent.is_some() {
            return Ok(parent);
        }
    }
    Ok(conn
        .query_row(
            "SELECT parent_global_id FROM main.sessions WHERE global_id=?1",
            [branch],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .context("read archive branch parent")?
        .flatten())
}

fn migrate_checkpoints_and_marks(conn: &Connection, report: &mut MigrationReport) -> Result<()> {
    let mut memo = std::collections::HashMap::new();
    if table_exists(conn, "studio", "checkpoints")? {
        let rows: Vec<(String, String)> = collect_query(
            conn,
            "SELECT name, revision FROM studio.checkpoints ORDER BY name",
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        for (name, revision) in rows {
            if store::migration_record(conn, "checkpoint", &name)?.is_some() {
                report.skipped += 1;
                continue;
            }
            let version_id = {
                let mut stack = Vec::new();
                migrate_revision(conn, &revision, &mut memo, &mut stack, report)?
            };
            store::add_version_label(conn, &version_id, &name)?;
            store::add_version_label(conn, &version_id, &format!("checkpoint:{name}"))?;
            store::record_migration(
                conn,
                "checkpoint",
                &name,
                None,
                Some(&version_id),
                Some("studio_checkpoint"),
            )?;
            report.checkpoints += 1;
        }
    }
    if table_exists(conn, "studio", "marks")? {
        let rows: Vec<(String, i64, String, Option<String>)> = collect_query(
            conn,
            "SELECT revision, position, kind, label FROM studio.marks ORDER BY revision, position, kind",
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        for (revision, position, kind, label) in rows {
            let source_id = format!("{revision}:{position}:{kind}");
            if store::migration_record(conn, "mark", &source_id)?.is_some() {
                report.skipped += 1;
                continue;
            }
            let version_id = {
                let mut stack = Vec::new();
                migrate_revision(conn, &revision, &mut memo, &mut stack, report)?
            };
            conn.execute(
                "INSERT OR REPLACE INTO studio.thread_version_annotations(version_id,position,kind,label)
                 VALUES (?1,?2,?3,?4)",
                params![version_id, position, kind, label],
            )
            .context("migrate studio mark annotation")?;
            store::record_migration(
                conn,
                "mark",
                &source_id,
                None,
                Some(&version_id),
                Some("studio_mark"),
            )?;
            report.marks += 1;
        }
    }
    Ok(())
}

fn migrate_drive_policy(conn: &Connection, report: &mut MigrationReport) -> Result<()> {
    if !table_exists(conn, "studio", "studio_drive_policies")? {
        return Ok(());
    }
    let rows: Vec<(String, Option<String>)> = collect_query(
        conn,
        "SELECT canonical_id, sync_mode FROM studio.studio_drive_policies",
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    for (canonical_id, sync_mode) in rows {
        let source_id = format!("drive:{canonical_id}");
        if store::migration_record(conn, "drive_policy", &source_id)?.is_some() {
            continue;
        }
        let Some((Some(thread_id), _)) = store::migration_record(conn, "session", &canonical_id)?
        else {
            continue;
        };
        let policy = match sync_mode.as_deref() {
            Some("local-only") => ReplicationPolicy::LocalOnly,
            Some("encrypted-cloud") | Some("team") => ReplicationPolicy::CloudBacked,
            _ => ReplicationPolicy::Inherit,
        };
        store::update_thread_metadata(conn, &thread_id, None, None, None, Some(policy), None)?;
        store::record_migration(
            conn,
            "drive_policy",
            &source_id,
            Some(&thread_id),
            None,
            Some(sync_mode.as_deref().unwrap_or("inherit")),
        )?;
        report.policies += 1;
    }
    Ok(())
}

fn seed_by_global_id(conn: &Connection, global_id: &str) -> Result<Option<SessionSeed>> {
    Ok(session_seeds(conn)?
        .into_iter()
        .find(|seed| seed.global_id == global_id))
}

/// Import one capture source into a Thread. Existing migrated sources return
/// their Thread (`created = false`) so import is idempotent.
pub fn import_source(conn: &Connection, source: &str) -> Result<(Thread, bool)> {
    store::init(conn)?;
    let resolved = crate::archive::session_store::SessionQuery::parse(source)?
        .resolve_row(conn)?
        .ok_or_else(|| {
            error(
                ThreadErrorCode::NotFound,
                format!("capture source `{source}` is not archived"),
            )
        })?;
    let global_id: String = conn.query_row(
        "SELECT global_id FROM main.sessions WHERE id=?1",
        [resolved],
        |row| row.get(0),
    )?;
    let seed = seed_by_global_id(conn, &global_id)?
        .context("archived session disappeared during import")?;
    if let Some((Some(thread_id), _)) = store::migration_record(conn, "session", &global_id)? {
        return Ok((store::get_thread(conn, &thread_id)?, false));
    }
    let (thread_id, _) = materialize_session(conn, &seed)?;
    Ok((store::get_thread(conn, &thread_id)?, true))
}
