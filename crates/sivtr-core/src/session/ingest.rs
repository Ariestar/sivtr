//! One write path from a decoded session into the archive.

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};

use std::path::PathBuf;

use super::{project, NativeLink, Session};
use crate::archive::store::{self, SessionUpsert};

/// Persist one complete snapshot of a session.
///
/// This replaces the existing event log; callers must pass the full snapshot,
/// not a delta. Projection can fail before anything is written.
///
/// # Errors
///
/// Returns an error when projection, the session row, events, or records fail.
pub fn ingest(conn: &Connection, session: &Session) -> Result<()> {
    ingest_snapshot(conn, session, None)
}

/// Persist one complete snapshot and its native link atomically.
///
/// # Errors
///
/// Returns an error when projection, the session row, events, records, or the
/// link fail.
pub fn ingest_with_link(conn: &Connection, session: &Session, link: &NativeLink) -> Result<()> {
    ingest_snapshot(conn, session, Some(link))
}

fn ingest_snapshot(conn: &Connection, session: &Session, link: Option<&NativeLink>) -> Result<()> {
    let source_path = PathBuf::from(
        session
            .source_path
            .clone()
            .unwrap_or_else(|| format!("archive://{}", session.id)),
    );
    let workspace_key = match session
        .cwd
        .as_deref()
        .map(std::path::Path::new)
        .and_then(crate::workspace::repo_identity)
    {
        Some(key) => key,
        None => conn
            .query_row(
                "SELECT workspace_key FROM sessions
                 WHERE provider = ?1 AND session_id = ?2 LIMIT 1",
                [session.provider.as_str(), session.id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .context("failed to read the existing session workspace key")?
            .unwrap_or_default(),
    };
    let usage_events = if source_path.is_file() {
        crate::usage::extract::extract(&session.provider, &source_path)?
    } else {
        Vec::new()
    };
    let records = project(session)?;
    let upsert = SessionUpsert {
        provider: &session.provider,
        session_id: session.id.as_str(),
        source_path: &source_path,
        cwd: session.cwd.as_deref(),
        workspace_key: &workspace_key,
        title: session.title.as_deref(),
        stamp: (0, 0, 0),
        fingerprint: 0,
        records: &records,
        usage_events: &usage_events,
    };
    match link {
        Some(link) => {
            store::upsert_session_with_events_and_link(conn, &upsert, &session.events, link)?
        }
        None => store::upsert_session_with_events(conn, &upsert, &session.events)?,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;
    use crate::session::{SessionEvent, SessionId};

    #[test]
    fn ingest_writes_metadata_and_events() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let mut session = Session::new(
            SessionId::new("s1").unwrap(),
            "claude",
            vec![SessionEvent::Message {
                role: MessageRole::User,
                text: "hi".into(),
                at: None,
            }],
        );
        session.cwd = Some("/repo".into());
        session.title = Some("title".into());
        ingest(&conn, &session).unwrap();

        let title: String = conn
            .query_row(
                "SELECT title FROM sessions WHERE provider = 'claude' AND session_id = 's1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(title, "title");
        assert_eq!(
            crate::session::load(&conn, &session.id)
                .unwrap()
                .expect("session")
                .events,
            session.events
        );
        ingest(&conn, &session).unwrap();
        assert_eq!(
            crate::session::load(&conn, &session.id)
                .unwrap()
                .expect("session")
                .events,
            session.events,
            "re-import must be idempotent"
        );
    }
}
