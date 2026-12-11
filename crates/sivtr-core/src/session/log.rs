//! Append-only persistence for [`SessionEvent`]s.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use super::{SessionEvent, SessionId};

type SessionMetaRow = (i64, String, String, Option<String>, Option<String>, String);

/// Replay one session timeline in order.
///
/// # Errors
///
/// Returns an error when a stored event cannot be decoded.
pub fn replay(conn: &Connection, session_row: i64) -> Result<Vec<SessionEvent>> {
    let mut stmt = conn
        .prepare(
            "SELECT payload FROM session_events
             WHERE session_row = ?1 ORDER BY seq ASC",
        )
        .context("failed to prepare the session replay")?;
    let rows = stmt
        .query_map([session_row], |row| row.get::<_, Vec<u8>>(0))
        .context("failed to read the session replay")?;
    rows.map(|row| {
        let payload = row.context("failed to read a session event")?;
        serde_json::from_slice(&payload).context("failed to decode a session event")
    })
    .collect()
}

/// Replace a session's event log inside an existing transaction.
///
/// # Errors
///
/// Returns an error when the delete or insert fails.
pub fn replace_events(
    tx: &Transaction<'_>,
    session_row: i64,
    events: &[SessionEvent],
) -> Result<()> {
    tx.execute(
        "DELETE FROM session_events WHERE session_row = ?1",
        [session_row],
    )
    .context("failed to clear the session events")?;
    let mut insert = tx
        .prepare(
            "INSERT INTO session_events (session_row, seq, event_version, payload)
             VALUES (?1, ?2, 1, ?3)",
        )
        .context("failed to prepare the session event insert")?;
    for (index, event) in events.iter().enumerate() {
        let payload = serde_json::to_vec(event).context("failed to encode a session event")?;
        insert
            .execute(params![session_row, index as i64 + 1, payload])
            .context("failed to replace a session event")?;
    }
    Ok(())
}

/// Load one archived session by id, resolving its provider.
///
/// # Errors
///
/// Returns an error when the id names sessions in more than one provider, or
/// when metadata or events cannot be read.
pub fn load(conn: &Connection, session_id: &SessionId) -> Result<Option<super::Session>> {
    let rows: Vec<SessionMetaRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, provider, session_id, cwd, title, source_path FROM sessions
                 WHERE global_id = ?1 OR session_id = ?1 OR canonical_id = ?1 LIMIT 2",
            )
            .context("failed to prepare session metadata")?;
        let rows = stmt
            .query_map([session_id.as_str()], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })
            .context("failed to read session metadata")?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("failed to read session metadata")?
    };
    if rows.len() > 1 {
        anyhow::bail!(
            "session id `{session_id}` is ambiguous across providers; load it through its provider"
        );
    }
    let Some((row, provider, native, cwd, title, source_path)) = rows.into_iter().next() else {
        return Ok(None);
    };
    let events = replay(conn, row)?;
    let mut session = super::Session::new(SessionId::new(native)?, provider, events);
    session.cwd = cwd;
    session.title = title;
    session.source_path = Some(source_path);
    Ok(Some(session))
}

/// Load one archived session inside a known provider namespace.
///
/// # Errors
///
/// Returns an error when metadata or events cannot be read.
pub fn load_for(
    conn: &Connection,
    provider: &str,
    session_id: &SessionId,
) -> Result<Option<super::Session>> {
    let meta: Option<(i64, Option<String>, Option<String>, String)> = conn
        .query_row(
            "SELECT id, cwd, title, source_path FROM sessions
             WHERE provider = ?1 AND (session_id = ?2 OR canonical_id = ?2) LIMIT 1",
            params![provider, session_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .context("failed to read session metadata")?;
    let Some((row, cwd, title, source_path)) = meta else {
        return Ok(None);
    };
    let events = replay(conn, row)?;
    let mut session = super::Session::new(session_id.clone(), provider, events);
    session.cwd = cwd;
    session.title = title;
    session.source_path = Some(source_path);
    Ok(Some(session))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;

    #[test]
    fn append_assigns_sequences_and_replay_preserves_order() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("s1").unwrap();
        let first = SessionEvent::Message {
            role: MessageRole::User,
            text: "a".into(),
            at: None,
        };
        let second = SessionEvent::Unknown {
            event_kind: "future".into(),
            payload: serde_json::json!({ "x": 1 }),
        };
        let row = seed_session(&conn, "terminal", &id);
        let tx = conn.unchecked_transaction().unwrap();
        replace_events(&tx, row, &[first.clone(), second.clone()]).unwrap();
        tx.commit().unwrap();
        assert_eq!(replay(&conn, row).unwrap(), vec![first, second]);
    }

    #[test]
    fn the_same_session_id_in_two_providers_keeps_separate_logs() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("shared").unwrap();
        let terminal = SessionEvent::Message {
            role: MessageRole::User,
            text: "terminal".into(),
            at: None,
        };
        let codex = SessionEvent::Message {
            role: MessageRole::Assistant,
            text: "codex".into(),
            at: None,
        };
        let terminal_row = seed_session(&conn, "terminal", &id);
        let codex_row = seed_session(&conn, "codex", &id);
        let tx = conn.unchecked_transaction().unwrap();
        replace_events(&tx, terminal_row, std::slice::from_ref(&terminal)).unwrap();
        replace_events(&tx, codex_row, std::slice::from_ref(&codex)).unwrap();
        tx.commit().unwrap();
        assert_eq!(replay(&conn, terminal_row).unwrap(), vec![terminal]);
        assert_eq!(replay(&conn, codex_row).unwrap(), vec![codex]);
    }

    fn seed_session(conn: &Connection, provider: &str, id: &SessionId) -> i64 {
        conn.execute(
            "INSERT INTO sessions (provider, session_id, source_path, global_id)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                provider,
                id.as_str(),
                format!("<{}>", id.as_str()),
                crate::record::global_session_id(
                    crate::agents::AgentProvider::parse(provider).as_ref(),
                    id.as_str()
                ),
            ],
        )
        .unwrap();
        conn.last_insert_rowid()
    }
}
