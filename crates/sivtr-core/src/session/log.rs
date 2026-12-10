//! Append-only persistence for [`SessionEvent`]s.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use super::{EventSeq, SessionEvent, SessionId};

/// Append events to one session timeline and return their assigned positions.
///
/// # Errors
///
/// Returns an error when the transaction or encoding fails.
pub fn append(
    conn: &Connection,
    provider: &str,
    session_id: &SessionId,
    events: &[SessionEvent],
) -> Result<Vec<EventSeq>> {
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session event append")?;
    let mut seq: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM session_events
             WHERE provider = ?1 AND session_id = ?2",
            params![provider, session_id.as_str()],
            |row| row.get(0),
        )
        .context("failed to read the session head")?;
    let mut assigned = Vec::with_capacity(events.len());
    for event in events {
        seq += 1;
        let payload = serde_json::to_vec(event).context("failed to encode a session event")?;
        tx.execute(
            "INSERT INTO session_events (provider, session_id, seq, payload)
             VALUES (?1, ?2, ?3, ?4)",
            params![provider, session_id.as_str(), seq, payload],
        )
        .context("failed to append a session event")?;
        assigned.push(EventSeq::new(seq as u64));
    }
    tx.commit()
        .context("failed to commit the session event append")?;
    Ok(assigned)
}

/// Replay one session timeline in order.
///
/// # Errors
///
/// Returns an error when a stored event cannot be decoded.
pub fn replay(
    conn: &Connection,
    provider: &str,
    session_id: &SessionId,
) -> Result<Vec<SessionEvent>> {
    let mut stmt = conn
        .prepare(
            "SELECT payload FROM session_events
             WHERE provider = ?1 AND session_id = ?2 ORDER BY seq ASC",
        )
        .context("failed to prepare the session replay")?;
    let rows = stmt
        .query_map(params![provider, session_id.as_str()], |row| {
            row.get::<_, Vec<u8>>(0)
        })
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
    conn: &Connection,
    provider: &str,
    session_id: &SessionId,
    events: &[SessionEvent],
) -> Result<()> {
    conn.execute(
        "DELETE FROM session_events WHERE provider = ?1 AND session_id = ?2",
        params![provider, session_id.as_str()],
    )
    .context("failed to clear the session events")?;
    let mut insert = conn
        .prepare(
            "INSERT INTO session_events (provider, session_id, seq, payload)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .context("failed to prepare the session event insert")?;
    for (index, event) in events.iter().enumerate() {
        let payload = serde_json::to_vec(event).context("failed to encode a session event")?;
        insert
            .execute(params![
                provider,
                session_id.as_str(),
                index as i64 + 1,
                payload
            ])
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
    let mut stmt = conn
        .prepare("SELECT provider, session_id, canonical_id FROM sessions")
        .context("failed to prepare session metadata")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .context("failed to read session metadata")?
        .collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to read session metadata")?;
    let mut matches = Vec::new();
    for (provider, native, canonical) in rows {
        if native == session_id.as_str()
            || canonical == session_id.as_str()
            || crate::record::global_session_id(
                crate::agents::AgentProvider::parse(&provider).as_ref(),
                &native,
            ) == session_id.as_str()
        {
            matches.push((provider, native));
        }
    }
    let Some((provider, native)) = matches.first() else {
        return Ok(None);
    };
    if matches.get(1).is_some_and(|(other, _)| other != provider) {
        anyhow::bail!(
            "session id `{session_id}` is ambiguous across providers; load it through its provider"
        );
    }
    load_for(conn, provider, &SessionId::new(native)?)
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
    let meta: Option<(Option<String>, Option<String>, String)> = conn
        .query_row(
            "SELECT cwd, title, source_path FROM sessions
             WHERE provider = ?1 AND (session_id = ?2 OR canonical_id = ?2) LIMIT 1",
            params![provider, session_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .context("failed to read session metadata")?;
    let Some((cwd, title, source_path)) = meta else {
        return Ok(None);
    };
    let events = replay(conn, provider, session_id)?;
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
        let assigned = append(&conn, "terminal", &id, &[first.clone(), second.clone()]).unwrap();
        assert_eq!(assigned, vec![EventSeq::new(1), EventSeq::new(2)]);
        assert_eq!(replay(&conn, "terminal", &id).unwrap(), vec![first, second]);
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
        append(&conn, "terminal", &id, std::slice::from_ref(&terminal)).unwrap();
        append(&conn, "codex", &id, std::slice::from_ref(&codex)).unwrap();
        assert_eq!(replay(&conn, "terminal", &id).unwrap(), vec![terminal]);
        assert_eq!(replay(&conn, "codex", &id).unwrap(), vec![codex]);
    }
}
