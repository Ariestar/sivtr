//! One write path from a decoded session into the archive.

use anyhow::{Context, Result};
use rusqlite::{params, Connection};

use super::{append, Session};

/// Persist a session's metadata and append its events.
///
/// # Errors
///
/// Returns an error when the session row or event append fails.
pub fn ingest(conn: &Connection, session: &Session) -> Result<()> {
    let source_path = session
        .source_path
        .clone()
        .unwrap_or_else(|| format!("<{}>", session.id));
    conn.execute(
        "INSERT INTO sessions (provider, session_id, source_path, cwd, title)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(provider, session_id) DO UPDATE SET
             cwd = excluded.cwd,
             title = excluded.title",
        params![
            session.provider,
            session.id.as_str(),
            source_path,
            session.cwd,
            session.title,
        ],
    )
    .context("failed to upsert the session metadata")?;
    append(conn, &session.provider, &session.id, &session.events)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;
    use crate::session::{replay, SessionEvent, SessionId};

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
            replay(&conn, "claude", &session.id).unwrap(),
            session.events
        );
    }
}
