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
    let summary = connection.query_row(
        "SELECT COUNT(*),
                COALESCE(SUM(record_count), 0),
                COUNT(DISTINCT cwd),
                COUNT(DISTINCT substr(COALESCE(ended_at, started_at), 1, 10)),
                COALESCE(SUM(CASE WHEN starred = 1 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM((julianday(COALESCE(ended_at, started_at)) - julianday(started_at)) * 86400000), 0)
         FROM sessions_native",
        [],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, f64>(5)?,
            ))
        },
    )?;
    let secret_findings =
        connection.query_row("SELECT COUNT(*) FROM secret_findings", [], |row| {
            row.get::<_, i64>(0)
        })?;
    let usage = connection.query_row(
        "SELECT COALESCE(SUM(input_tokens), 0),
                COALESCE(SUM(output_tokens), 0),
                COALESCE(SUM(cache_read_tokens), 0),
                COUNT(*)
         FROM usage_events",
        [],
        |row| {
            Ok(WebUsage {
                input_tokens: row.get(0)?,
                output_tokens: row.get(1)?,
                cache_read_tokens: row.get(2)?,
                requests: row.get(3)?,
                cost_microdollars: 0,
            })
        },
    )?;
    let providers = connection
        .prepare(
            "SELECT provider AS key, COUNT(*) AS sessions, COALESCE(SUM(record_count), 0) AS records
             FROM sessions_native GROUP BY provider ORDER BY sessions DESC",
        )?
        .query_map([], |row| {
            Ok(WebStatBucket {
                key: row.get(0)?,
                sessions: row.get(1)?,
                records: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let projects = connection
        .prepare(
            "SELECT COALESCE(NULLIF(project, ''), '—') AS key,
                    COUNT(*) AS sessions,
                    COALESCE(SUM(record_count), 0) AS records
             FROM sessions_native GROUP BY project ORDER BY sessions DESC",
        )?
        .query_map([], |row| {
            Ok(WebStatBucket {
                key: row.get(0)?,
                sessions: row.get(1)?,
                records: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(WebLibraryStats {
        active_days: summary.3,
        sessions: summary.0,
        records: summary.1,
        workspaces: summary.2,
        secret_findings,
        starred_sessions: summary.4,
        total_duration_ms: summary.5,
        providers,
        projects,
        usage,
    })
}

pub fn sessions(connection: &Connection) -> Result<Vec<WebSessionRow>> {
    let rows = connection
        .prepare(
            "SELECT s.provider, s.session_id, s.source_path, s.title, s.cwd,
                    s.started_at, s.ended_at, s.record_count, s.project, s.starred, s.size,
                    COALESCE(SUM(u.input_tokens), 0),
                    COALESCE(SUM(u.output_tokens), 0),
                    COALESCE(SUM(u.cache_read_tokens), 0),
                    GROUP_CONCAT(DISTINCT u.model),
                    s.parent_global_id, s.relation
             FROM sessions_native s
             LEFT JOIN usage_events u ON u.session_row = s.id
             GROUP BY s.id
             ORDER BY COALESCE(s.ended_at, s.started_at, '') DESC",
        )?
        .query_map([], |row| {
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
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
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
            "SELECT b.media_type, b.data
             FROM session_attachments a JOIN attachment_blobs b ON b.hash = a.hash
             WHERE a.session_row = ?1 ORDER BY a.seq",
        )
        .context("failed to prepare the session attachment query")?;
    let rows = stmt
        .query_map([session_row], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .context("failed to read the session attachments")?;
    let mut attachments = Vec::new();
    for row in rows {
        let (media_type, data) = row.context("failed to read a session attachment")?;
        attachments.push(WebAttachment {
            media_type,
            name: None,
            at: None,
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
                name: None,
                at: None,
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
        assert_eq!(attachments[0].data, "aGVsbG8=");
    }
}
