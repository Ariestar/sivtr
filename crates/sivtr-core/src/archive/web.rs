//! Read models for the web management surface.
//!
//! These queries live here so the daemon, CLI, and tests read one projection
//! of the archive instead of each writing its own SQL.

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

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
    pub parent_session_id: Option<String>,
    pub relation: Option<String>,
    pub library_state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebStatBucket {
    pub key: String,
    pub sessions: i64,
    pub records: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub requests: i64,
    pub cost_microdollars: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

/// One page of archived records.
pub struct SessionRecordPage {
    pub total: u64,
    pub records: Vec<SessionRecordRow>,
}

pub struct SessionRecordRow {
    pub idx: i64,
    pub blob: Vec<u8>,
}

pub fn stats(connection: &Connection) -> Result<WebLibraryStats> {
    let summary =
        crate::archive::stats::compute(connection, &crate::archive::stats::StatsQuery::default())?;
    let workspaces: i64 = connection.query_row(
        "SELECT COUNT(DISTINCT cwd) FROM sessions_native WHERE cwd IS NOT NULL AND cwd != ''",
        [],
        |row| row.get(0),
    )?;
    let totals = &summary.usage.totals;
    Ok(WebLibraryStats {
        active_days: i64::try_from(summary.active_days).unwrap_or(i64::MAX),
        sessions: i64::try_from(summary.sessions).unwrap_or(i64::MAX),
        records: i64::try_from(summary.records).unwrap_or(i64::MAX),
        workspaces,
        secret_findings: i64::try_from(summary.secret_findings).unwrap_or(i64::MAX),
        starred_sessions: i64::try_from(summary.starred_sessions).unwrap_or(i64::MAX),
        total_duration_ms: summary.total_duration_ms as f64,
        providers: summary
            .providers
            .into_iter()
            .map(|bucket| WebStatBucket {
                key: bucket.key,
                sessions: i64::try_from(bucket.sessions).unwrap_or(i64::MAX),
                records: i64::try_from(bucket.records).unwrap_or(i64::MAX),
            })
            .collect(),
        projects: summary
            .projects
            .into_iter()
            .map(|bucket| WebStatBucket {
                key: bucket.key,
                sessions: i64::try_from(bucket.sessions).unwrap_or(i64::MAX),
                records: i64::try_from(bucket.records).unwrap_or(i64::MAX),
            })
            .collect(),
        usage: WebUsage {
            input_tokens: i64::try_from(totals.input_tokens).unwrap_or(i64::MAX),
            output_tokens: i64::try_from(totals.output_tokens).unwrap_or(i64::MAX),
            cache_read_tokens: i64::try_from(totals.cache_read_tokens).unwrap_or(i64::MAX),
            requests: i64::try_from(totals.requests).unwrap_or(i64::MAX),
            cost_microdollars: totals.cost.microdollars,
        },
    })
}

fn session_select(connection: &Connection) -> Result<String> {
    let has_library_state: bool = connection
        .query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM sqlite_master
                 WHERE type = 'table' AND name = 'studio_library_state'
             )",
            [],
            |row| row.get(0),
        )
        .context("failed to inspect the library state table")?;
    let state = if has_library_state {
        "COALESCE((SELECT l.state FROM studio_library_state l
                   WHERE l.session_id = s.global_id), 'active')"
    } else {
        "'active'"
    };
    Ok(format!(
        "SELECT s.provider, s.session_id, s.source_path, s.title, s.cwd,
            s.started_at, s.ended_at, s.record_count, s.project, s.starred, s.size,
            COALESCE(SUM(u.input_tokens), 0),
            COALESCE(SUM(u.output_tokens), 0),
            COALESCE(SUM(u.cache_read_tokens), 0),
            GROUP_CONCAT(DISTINCT u.model),
            s.parent_global_id, s.relation, {state}
     FROM sessions_native s
     LEFT JOIN usage_events u ON u.session_row = s.id"
    ))
}

fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WebSessionRow> {
    Ok(WebSessionRow {
        provider: row.get(0)?,
        session_id: row.get(1)?,
        source_path: row.get(2)?,
        title: row.get(3)?,
        cwd: row.get(4)?,
        started_at: row.get(5)?,
        ended_at: row.get(6)?,
        record_count: row.get(7)?,
        project: row.get(8)?,
        starred: row.get::<_, i64>(9)? != 0,
        size: row.get(10)?,
        input_tokens: row.get(11)?,
        output_tokens: row.get(12)?,
        cache_read_tokens: row.get(13)?,
        models: row.get(14)?,
        parent_session_id: row.get(15)?,
        relation: row.get(16)?,
        library_state: row.get(17)?,
    })
}

/// One page of web session rows plus facets for the library filters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSessionPage {
    pub total: u64,
    pub rows: Vec<WebSessionRow>,
    pub workspaces: Vec<WebStatBucket>,
    pub providers: Vec<WebStatBucket>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebSessionSort {
    #[default]
    Recent,
    Title,
    Records,
    Tokens,
}

impl WebSessionSort {
    fn order_by(self) -> &'static str {
        match self {
            Self::Recent => "COALESCE(s.ended_at, s.started_at, '') DESC, s.id DESC",
            Self::Title => {
                "sivtr_lower(COALESCE(NULLIF(s.title, ''), s.project)) ASC, s.id DESC"
            }
            Self::Records => "s.record_count DESC, s.id DESC",
            Self::Tokens => {
                "(COALESCE(SUM(u.input_tokens), 0) + COALESCE(SUM(u.output_tokens), 0) + COALESCE(SUM(u.cache_read_tokens), 0)) DESC, s.id DESC"
            }
        }
    }
}

/// Server-side library filters. `limit == 0` means every matching row.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WebSessionQuery {
    pub query: Option<String>,
    pub workspace: Option<String>,
    pub provider: Option<String>,
    pub sort: WebSessionSort,
    pub offset: u32,
    pub limit: u32,
    /// Library state filter. Missing means the default browse view, which
    /// excludes archived and trashed sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<crate::archive::store::LibraryVisibility>,
}

const SESSION_FILTER: &str = "WHERE (?1 IS NULL
            OR instr(sivtr_lower(COALESCE(s.title, '')), ?1) > 0
            OR instr(sivtr_lower(s.project), ?1) > 0
            OR instr(sivtr_lower(COALESCE(s.cwd, '')), ?1) > 0
            OR instr(sivtr_lower(s.provider), ?1) > 0
            OR instr(sivtr_lower(s.session_id), ?1) > 0)
       AND (?2 IS NULL
            OR (?2 = '—' AND COALESCE(s.cwd, '') = '')
            OR sivtr_lower(replace(COALESCE(s.cwd, ''), '\\', '/')) = ?2)
       AND (?3 IS NULL OR s.provider = ?3)";

/// List sessions with the library's server-side filters and facets.
pub fn sessions(connection: &Connection, query: &WebSessionQuery) -> Result<WebSessionPage> {
    let needle = query.query.as_deref().map(str::to_lowercase);
    let workspace = query
        .workspace
        .as_deref()
        .map(|value| value.replace('\\', "/").to_lowercase());
    let provider = query.provider.as_deref();
    let visibility = query.state.unwrap_or_default();
    let filter = format!(
        "{SESSION_FILTER}{}",
        crate::archive::store::library_visibility_sql(connection, "s", visibility)?
    );
    let total: i64 = connection
        .query_row(
            &format!("SELECT COUNT(*) FROM sessions_native s {filter}"),
            rusqlite::params![needle, workspace, provider],
            |row| row.get(0),
        )
        .context("failed to count the web session listing")?;
    let limit = if query.limit == 0 {
        -1_i64
    } else {
        i64::from(query.limit.min(500))
    };
    let sql = format!(
        "{}
         {filter}
         GROUP BY s.id
         ORDER BY {}
         LIMIT ?4 OFFSET ?5",
        session_select(connection)?,
        query.sort.order_by()
    );
    let mut stmt = connection
        .prepare(&sql)
        .context("failed to prepare the web session listing")?;
    let rows = stmt
        .query_map(
            rusqlite::params![needle, workspace, provider, limit, i64::from(query.offset),],
            session_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let (workspaces, providers) = facets(connection, visibility)?;
    Ok(WebSessionPage {
        total: u64::try_from(total).unwrap_or_default(),
        rows,
        workspaces,
        providers,
    })
}

fn facets(
    connection: &Connection,
    visibility: crate::archive::store::LibraryVisibility,
) -> Result<(Vec<WebStatBucket>, Vec<WebStatBucket>)> {
    let visibility = crate::archive::store::library_visibility_sql(connection, "s", visibility)?;
    let workspaces = connection
        .prepare(&format!(
            "SELECT COALESCE(NULLIF(replace(s.cwd, '\\', '/'), ''), '—') AS key,
                    COUNT(*) AS sessions,
                    COALESCE(SUM(s.record_count), 0) AS records
             FROM sessions_native s
             WHERE 1 = 1 {visibility}
             GROUP BY replace(s.cwd, '\\', '/')
             ORDER BY sessions DESC, key ASC"
        ))?
        .query_map([], |row| {
            Ok(WebStatBucket {
                key: row.get(0)?,
                sessions: row.get(1)?,
                records: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let providers = connection
        .prepare(&format!(
            "SELECT s.provider AS key, COUNT(*) AS sessions,
                    COALESCE(SUM(s.record_count), 0) AS records
             FROM sessions_native s
             WHERE 1 = 1 {visibility}
             GROUP BY s.provider
             ORDER BY sessions DESC, key ASC"
        ))?
        .query_map([], |row| {
            Ok(WebStatBucket {
                key: row.get(0)?,
                sessions: row.get(1)?,
                records: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((workspaces, providers))
}

/// One session by provider-native address.
pub fn session(
    connection: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<WebSessionRow>> {
    connection
        .query_row(
            &format!(
                "{}
                 WHERE s.provider = ?1 AND s.session_id = ?2
                 GROUP BY s.id",
                session_select(connection)?
            ),
            rusqlite::params![provider, session_id],
            session_row,
        )
        .optional()
        .context("failed to read the web session")
}

/// One inline attachment carried by a session event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAttachment {
    pub media_type: String,
    pub name: Option<String>,
    pub at: Option<String>,
    pub data: String,
}

/// All inline attachments for one session, in event order.
///
/// The bytes are served separately from records: record pages stay small and
/// search never sees the base64 payload.
pub fn attachments(
    connection: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<Vec<WebAttachment>>> {
    let session_row: Option<i64> = connection
        .query_row(
            "SELECT id FROM sessions_native WHERE provider = ?1 AND session_id = ?2",
            rusqlite::params![provider, session_id],
            |row| row.get(0),
        )
        .optional()
        .context("failed to resolve the attachment session")?;
    let Some(session_row) = session_row else {
        return Ok(None);
    };
    use base64::Engine as _;
    let mut stmt = connection
        .prepare(
            "SELECT b.media_type, a.name, a.at, b.data
             FROM session_attachments a JOIN attachment_blobs b ON b.hash = a.hash
             WHERE a.session_row = ?1 ORDER BY a.seq",
        )
        .context("failed to prepare the session attachment query")?;
    let rows = stmt
        .query_map([session_row], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Vec<u8>>(3)?,
            ))
        })
        .context("failed to read the session attachments")?;
    let mut attachments = Vec::new();
    for row in rows {
        let (media_type, name, at, data) = row.context("failed to read a session attachment")?;
        attachments.push(WebAttachment {
            media_type,
            name,
            at,
            data: base64::engine::general_purpose::STANDARD.encode(data),
        });
    }
    Ok(Some(attachments))
}

pub fn session_records(
    connection: &Connection,
    provider: &str,
    session_id: &str,
    offset: u32,
    limit: u32,
) -> Result<Option<SessionRecordPage>> {
    let session_row: Option<i64> = connection
        .query_row(
            "SELECT id FROM sessions_native WHERE provider = ?1 AND session_id = ?2",
            rusqlite::params![provider, session_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(session_row) = session_row else {
        return Ok(None);
    };
    let limit = limit.clamp(1, 100);
    let total = connection.query_row(
        "SELECT COUNT(*) FROM records WHERE session_row = ?1",
        [session_row],
        |row| row.get::<_, i64>(0),
    )?;
    let page = crate::archive::store::load_captured_records_page(
        connection,
        session_row,
        offset as usize,
        limit as usize,
        crate::archive::store::BlobMode::Full,
    )?;
    let records = match page {
        Some(records) => records,
        None => {
            // Event bodies have no stored turn boundaries; replay and slice.
            crate::archive::store::load_records_by_row(
                connection,
                session_row,
                crate::archive::store::BlobMode::Full,
            )?
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect()
        }
    };
    let records = records
        .into_iter()
        .map(|record| {
            let mut serializer = rmp_serde::encode::Serializer::new(Vec::new()).with_struct_map();
            record
                .serialize(&mut serializer)
                .context("Failed to encode the session record")?;
            Ok(SessionRecordRow {
                idx: record.work_ref.index() as i64,
                blob: serializer.into_inner(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(SessionRecordPage {
        total: total as u64,
        records,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{NativeLink, Session, SessionEvent, SessionId};

    #[test]
    fn attachments_are_served_separately_from_records() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("image-session").unwrap();
        let bytes = b"hello";
        let hash = crate::session::attachment_hash(bytes);
        let mut session = Session::from_events(
            id.clone(),
            "claude",
            vec![SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("shot.png".into()),
                at: Some("2026-01-01T00:00:00Z".into()),
                hash: hash.clone(),
                bytes: 5,
            }],
        );
        session.attachments.insert(hash, bytes.to_vec());
        crate::archive::session_store::ingest(
            &conn,
            &session,
            Some(&NativeLink {
                session_id: id.clone(),
                provider: "claude".into(),
                native_id: "image-session".into(),
                path: None,
            }),
            crate::archive::SessionOrigin::Native,
        )
        .unwrap();

        let attachments = attachments(&conn, "claude", "image-session")
            .unwrap()
            .expect("session");
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].media_type, "image/png");
        assert_eq!(attachments[0].name.as_deref(), Some("shot.png"));
        assert_eq!(attachments[0].at.as_deref(), Some("2026-01-01T00:00:00Z"));
        use base64::Engine as _;
        assert_eq!(
            attachments[0].data,
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
    }

    #[test]
    fn session_pages_and_single_lookup_share_one_projection() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        for (provider, native) in [("claude", "s1"), ("codex", "s2")] {
            let id = SessionId::new(native).unwrap();
            let mut session = Session::from_events(
                id.clone(),
                provider,
                vec![SessionEvent::Message {
                    role: crate::record::MessageRole::User,
                    text: "hi".into(),
                    at: None,
                }],
            );
            if provider == "claude" {
                session.cwd = Some("D:\\Repo".into());
            }
            crate::archive::session_store::ingest(
                &conn,
                &session,
                Some(&NativeLink {
                    session_id: id,
                    provider: provider.into(),
                    native_id: native.into(),
                    path: None,
                }),
                crate::archive::SessionOrigin::Native,
            )
            .unwrap();
        }
        let all = sessions(&conn, &WebSessionQuery::default()).unwrap();
        assert_eq!(all.total, 2);
        assert_eq!(all.rows.len(), 2);
        assert_eq!(all.workspaces.len(), 2);
        assert_eq!(all.providers.len(), 2);
        let by_workspace = sessions(
            &conn,
            &WebSessionQuery {
                workspace: Some("d:/repo".into()),
                ..WebSessionQuery::default()
            },
        )
        .unwrap();
        assert_eq!(by_workspace.total, 1);
        assert_eq!(by_workspace.rows[0].provider, "claude");
        let first = sessions(
            &conn,
            &WebSessionQuery {
                limit: 1,
                ..WebSessionQuery::default()
            },
        )
        .unwrap();
        assert_eq!(first.total, 2);
        assert_eq!(first.rows.len(), 1);
        let filtered = sessions(
            &conn,
            &WebSessionQuery {
                query: Some("codex".into()),
                ..WebSessionQuery::default()
            },
        )
        .unwrap();
        assert_eq!(filtered.total, 1);
        assert_eq!(filtered.rows[0].provider, "codex");
        let one = session(&conn, "codex", "s2").unwrap().expect("session");
        assert_eq!(one.provider, "codex");
        assert_eq!(one.session_id, "s2");
        assert!(session(&conn, "codex", "missing").unwrap().is_none());
    }

    #[test]
    fn session_rows_expose_library_states_and_filter_each_visibility() {
        use crate::archive::store::LibraryVisibility;
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        for native in ["active-one", "archived-one", "trashed-one"] {
            let id = SessionId::new(native).unwrap();
            let mut session = Session::from_events(
                id,
                "claude",
                vec![SessionEvent::Message {
                    role: crate::record::MessageRole::User,
                    text: native.into(),
                    at: None,
                }],
            );
            session.source_path = Some(format!("{native}.jsonl"));
            crate::archive::session_store::ingest(
                &conn,
                &session,
                None,
                crate::archive::SessionOrigin::Native,
            )
            .unwrap();
        }
        crate::studio::execute(
            &conn,
            serde_json::json!({
                "op": "library_archive",
                "sessions": ["claude/archived-one"],
            }),
        )
        .unwrap();
        crate::studio::execute(
            &conn,
            serde_json::json!({
                "op": "library_trash",
                "sessions": ["claude/trashed-one"],
            }),
        )
        .unwrap();

        let list = |state: Option<LibraryVisibility>| {
            sessions(
                &conn,
                &WebSessionQuery {
                    state,
                    ..WebSessionQuery::default()
                },
            )
            .unwrap()
        };
        let active = list(Some(LibraryVisibility::Active));
        assert_eq!(active.total, 1);
        assert_eq!(active.rows[0].session_id, "active-one");
        assert_eq!(active.rows[0].library_state, "active");
        let archived = list(Some(LibraryVisibility::Archived));
        assert_eq!(archived.total, 1);
        assert_eq!(archived.rows[0].session_id, "archived-one");
        assert_eq!(archived.rows[0].library_state, "archived");
        let trashed = list(Some(LibraryVisibility::Trashed));
        assert_eq!(trashed.total, 1);
        assert_eq!(trashed.rows[0].session_id, "trashed-one");
        assert_eq!(trashed.rows[0].library_state, "trashed");
        let all = list(Some(LibraryVisibility::All));
        assert_eq!(all.total, 3);
        assert_eq!(
            all.rows
                .iter()
                .filter(|row| row.library_state == "active")
                .count(),
            1
        );
        assert_eq!(list(None).total, 1, "missing state defaults to active");
        let archived_row = session(&conn, "claude", "archived-one")
            .unwrap()
            .expect("archived session");
        assert_eq!(archived_row.library_state, "archived");
    }

    #[test]
    fn stats_usage_comes_from_the_shared_usage_summary() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, global_id, source_path)
             VALUES ('claude', 'global-1', '<test>')",
            [],
        )
        .unwrap();
        let row = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO native_links (session_row, provider, native_id, path)
             VALUES (?1, 'claude', 'native-1', '<test>')",
            [row],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO usage_events
             (session_row, model, input_tokens, output_tokens, cache_read_tokens, occurred_at)
             VALUES (?1, 'claude-sonnet-4-5-20250929', 1000000, 0, 0, '2026-01-01T00:00:00Z')",
            [row],
        )
        .unwrap();

        let web = stats(&conn).unwrap();
        assert_eq!(web.usage.input_tokens, 1_000_000);
        assert_eq!(web.usage.requests, 1);
        assert!(web.usage.cost_microdollars > 0);
        let shared =
            crate::archive::stats::compute(&conn, &crate::archive::stats::StatsQuery::default())
                .unwrap();
        assert_eq!(
            web.usage.cost_microdollars,
            shared.usage.totals.cost.microdollars
        );
    }
}
