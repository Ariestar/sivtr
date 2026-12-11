//! Append-only persistence for [`SessionEvent`]s.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, Transaction};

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
fn read_meta_rows(conn: &Connection, sql: &str, value: &str) -> Result<Vec<SessionMetaRow>> {
    let mut stmt = conn
        .prepare(sql)
        .context("failed to prepare session metadata")?;
    let rows = stmt
        .query_map([value], |row| {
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
        .context("failed to read session metadata")
}

fn read_provider_rows(
    conn: &Connection,
    sql: &str,
    session_id: &str,
    provider: &str,
) -> Result<Vec<SessionMetaRow>> {
    let mut stmt = conn
        .prepare(sql)
        .context("failed to prepare session metadata")?;
    let rows = stmt
        .query_map(params![session_id, provider], |row| {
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
        .context("failed to read session metadata")
}

fn session_from_row(conn: &Connection, row: SessionMetaRow) -> Result<super::Session> {
    let (row, provider, native, cwd, title, source_path) = row;
    let events = replay(conn, row)?;
    let mut session = super::Session::new(SessionId::new(native)?, provider, events);
    session.cwd = cwd;
    session.title = title;
    session.source_path = Some(source_path);
    Ok(session)
}

pub fn load(conn: &Connection, session_id: &SessionId) -> Result<Option<super::Session>> {
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session load snapshot")?;
    let session = load_inner(&tx, session_id);
    tx.commit()
        .context("failed to close the session load snapshot")?;
    session
}

fn load_inner(conn: &Connection, session_id: &SessionId) -> Result<Option<super::Session>> {
    let columns = "id, provider, session_id, cwd, title, source_path FROM sessions";
    let mut rows = read_meta_rows(
        conn,
        &format!("SELECT {columns} WHERE session_id = ?1 LIMIT 2"),
        session_id.as_str(),
    )?;
    if rows.is_empty() {
        rows = read_meta_rows(
            conn,
            &format!("SELECT {columns} WHERE global_id = ?1 LIMIT 2"),
            session_id.as_str(),
        )?;
    }
    if rows.is_empty() {
        rows = read_meta_rows(
            conn,
            &format!("SELECT {columns} WHERE canonical_id = ?1 LIMIT 2"),
            session_id.as_str(),
        )?;
    }
    if rows.len() > 1 {
        anyhow::bail!(
            "session id `{session_id}` is ambiguous across providers; load it through its provider"
        );
    }
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    session_from_row(conn, row).map(Some)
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
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session load snapshot")?;
    let session = load_for_inner(&tx, provider, session_id);
    tx.commit()
        .context("failed to close the session load snapshot")?;
    session
}

fn load_for_inner(
    conn: &Connection,
    provider: &str,
    session_id: &SessionId,
) -> Result<Option<super::Session>> {
    let columns = "id, provider, session_id, cwd, title, source_path FROM sessions";
    let mut rows = read_provider_rows(
        conn,
        &format!("SELECT {columns} WHERE provider = ?2 AND session_id = ?1 LIMIT 2"),
        session_id.as_str(),
        provider,
    )?;
    if rows.is_empty() {
        rows = read_provider_rows(
            conn,
            &format!("SELECT {columns} WHERE provider = ?2 AND canonical_id = ?1 LIMIT 2"),
            session_id.as_str(),
            provider,
        )?;
    }
    if rows.len() > 1 {
        anyhow::bail!("session id `{session_id}` is ambiguous inside provider `{provider}`");
    }
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    session_from_row(conn, row).map(Some)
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
    #[test]
    fn exact_session_key_wins_over_a_canonical_alias() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, session_id, canonical_id, source_path)
             VALUES ('claude', 'a', 'b', 'memory://a'),
                    ('claude', 'b', 'b', 'memory://b')",
            [],
        )
        .unwrap();
        let rows: Vec<i64> = {
            let mut stmt = conn
                .prepare("SELECT id FROM sessions WHERE provider = 'claude' ORDER BY session_id")
                .unwrap();
            let mapped = stmt.query_map([], |row| row.get(0)).unwrap();
            mapped.collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        let tx = conn.unchecked_transaction().unwrap();
        replace_events(
            &tx,
            rows[0],
            &[SessionEvent::Message {
                role: MessageRole::User,
                text: "row a".into(),
                at: None,
            }],
        )
        .unwrap();
        replace_events(
            &tx,
            rows[1],
            &[SessionEvent::Message {
                role: MessageRole::User,
                text: "row b".into(),
                at: None,
            }],
        )
        .unwrap();
        tx.commit().unwrap();
        let loaded = load_for(&conn, "claude", &SessionId::new("b").unwrap())
            .unwrap()
            .expect("session");
        assert!(matches!(
            &loaded.events[0],
            SessionEvent::Message { text, .. } if text == "row b"
        ));
    }
}
