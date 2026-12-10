//! Append-only persistence for [`SessionEvent`]s.

use anyhow::{Context, Result};
use rusqlite::{params, Connection};

use super::{EventSeq, SessionEvent, SessionId};

/// Append events to one session timeline and return their assigned positions.
///
/// # Errors
///
/// Returns an error when the transaction or encoding fails.
pub fn append(
    conn: &Connection,
    session_id: &SessionId,
    events: &[SessionEvent],
) -> Result<Vec<EventSeq>> {
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session event append")?;
    let mut seq: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM session_events WHERE session_id = ?1",
            [session_id.as_str()],
            |row| row.get(0),
        )
        .context("failed to read the session head")?;
    let mut assigned = Vec::with_capacity(events.len());
    for event in events {
        seq += 1;
        let payload = serde_json::to_vec(event).context("failed to encode a session event")?;
        tx.execute(
            "INSERT INTO session_events (session_id, seq, payload) VALUES (?1, ?2, ?3)",
            params![session_id.as_str(), seq, payload],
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
pub fn replay(conn: &Connection, session_id: &SessionId) -> Result<Vec<SessionEvent>> {
    let mut stmt = conn
        .prepare("SELECT payload FROM session_events WHERE session_id = ?1 ORDER BY seq ASC")
        .context("failed to prepare the session replay")?;
    let rows = stmt
        .query_map([session_id.as_str()], |row| row.get::<_, Vec<u8>>(0))
        .context("failed to read the session replay")?;
    rows.map(|row| {
        let payload = row.context("failed to read a session event")?;
        serde_json::from_slice(&payload).context("failed to decode a session event")
    })
    .collect()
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
        let assigned = append(&conn, &id, &[first.clone(), second.clone()]).unwrap();
        assert_eq!(assigned, vec![EventSeq::new(1), EventSeq::new(2)]);
        assert_eq!(replay(&conn, &id).unwrap(), vec![first, second]);
    }
}
