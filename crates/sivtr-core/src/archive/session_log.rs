//! Persistence for one session body: native events or captured records.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::record::WorkRecord;
use crate::session::{SessionBody, SessionId};

type SessionMetaRow = (
    i64,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
);

/// Replay one session body.
///
/// # Errors
///
/// Returns an error when a stored event or record cannot be decoded.
pub fn replay(conn: &Connection, session_row: i64) -> Result<SessionBody> {
    const EVENT_VERSION: i64 = 1;
    // The body kind and the rows must come from one snapshot: a writer
    // replacing the body between the two reads would mix a kind with the
    // other table's rows.
    static SAVEPOINT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let savepoint = format!(
        "sivtr_session_body_{}",
        SAVEPOINT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    conn.execute_batch(&format!("SAVEPOINT {savepoint}"))
        .context("failed to open the session body snapshot")?;
    let body = (|| {
        let kind: Option<String> = conn
            .query_row(
                "SELECT body_kind FROM sessions_native WHERE id = ?1",
                [session_row],
                |row| row.get(0),
            )
            .optional()
            .context("failed to read the session body kind")?;
        if kind.as_deref() == Some("captured") {
            return read_captured(conn, session_row).map(SessionBody::captured);
        }
        let mut stmt = conn
            .prepare(
                "SELECT payload, event_version FROM session_events
                 WHERE session_row = ?1 ORDER BY seq ASC",
            )
            .context("failed to prepare the session replay")?;
        let rows = stmt
            .query_map([session_row], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?))
            })
            .context("failed to read the session replay")?;
        let events = rows
            .map(|row| {
                let (payload, version) = row.context("failed to read a session event")?;
                if version != EVENT_VERSION {
                    anyhow::bail!("unsupported session event version {version}");
                }
                serde_json::from_slice(&payload).context("failed to decode a session event")
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(SessionBody::events(events))
    })();
    conn.execute_batch(&format!("RELEASE {savepoint}"))
        .context("failed to close the session body snapshot")?;
    body
}

fn read_captured(conn: &Connection, session_row: i64) -> Result<Vec<WorkRecord>> {
    let mut stmt = conn
        .prepare(
            "SELECT payload FROM session_captured_records
             WHERE session_row = ?1 ORDER BY seq ASC",
        )
        .context("failed to prepare the captured record replay")?;
    let rows = stmt
        .query_map([session_row], |row| row.get::<_, Vec<u8>>(0))
        .context("failed to read the captured records")?;
    rows.map(|payload| {
        let payload = payload.context("failed to read a captured record")?;
        serde_json::from_slice(&payload).context("failed to decode a captured record")
    })
    .collect()
}

/// One attachment payload linked to an archived session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAttachment {
    pub hash: String,
    pub media_type: String,
    pub name: Option<String>,
    pub at: Option<String>,
    pub data: Vec<u8>,
}

/// Load one session's attachment payloads in link order.
pub fn load_session_attachments(
    conn: &Connection,
    session_row: i64,
) -> Result<Vec<StoredAttachment>> {
    let mut stmt = conn
        .prepare(
            "SELECT a.hash, b.media_type, a.name, a.at, b.data
             FROM session_attachments a JOIN attachment_blobs b ON b.hash = a.hash
             WHERE a.session_row = ?1 ORDER BY a.seq",
        )
        .context("failed to prepare the session attachment load")?;
    let rows = stmt
        .query_map([session_row], |row| {
            Ok(StoredAttachment {
                hash: row.get(0)?,
                media_type: row.get(1)?,
                name: row.get(2)?,
                at: row.get(3)?,
                data: row.get(4)?,
            })
        })
        .context("failed to read the session attachments")?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to read a session attachment")
}

/// Total attachment bytes linked to one session.
pub fn session_attachment_bytes(conn: &Connection, session_row: i64) -> Result<u64> {
    let bytes: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(b.bytes), 0)
             FROM session_attachments a JOIN attachment_blobs b ON b.hash = a.hash
             WHERE a.session_row = ?1",
            [session_row],
            |row| row.get(0),
        )
        .context("failed to measure the session attachments")?;
    Ok(u64::try_from(bytes).unwrap_or_default())
}

/// True when one session references any attachment, including a zero-byte
/// payload or a dangling link whose blob is missing.
pub fn session_has_attachments(conn: &Connection, session_row: i64) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_attachments WHERE session_row = ?1)",
        [session_row],
        |row| row.get(0),
    )
    .context("failed to check the session attachments")
}

/// True when every referenced attachment has a stored blob. A zero-byte blob
/// is complete; a dangling session reference is not.
pub fn session_attachments_complete(conn: &Connection, session_row: i64) -> Result<bool> {
    let missing: bool = conn
        .query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM session_attachments a
                 LEFT JOIN attachment_blobs b ON b.hash = a.hash
                 WHERE a.session_row = ?1 AND b.hash IS NULL
             )",
            [session_row],
            |row| row.get(0),
        )
        .context("failed to check the session attachment payloads")?;
    Ok(!missing)
}

/// Replace one session's attachment links and store any new blobs.
///
/// The session body is untouched; callers use this after restoring a shared
/// or cloud session whose records do not carry attachment payloads.
pub fn replace_session_attachments(
    conn: &Connection,
    session_row: i64,
    attachments: &[StoredAttachment],
) -> Result<()> {
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the attachment replacement")?;
    tx.execute(
        "DELETE FROM session_attachments WHERE session_row = ?1",
        [session_row],
    )
    .context("failed to clear the session attachments")?;
    for (index, attachment) in attachments.iter().enumerate() {
        tx.execute(
            "INSERT INTO attachment_blobs (hash, media_type, bytes, data)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(hash) DO NOTHING",
            params![
                attachment.hash,
                attachment.media_type,
                attachment.data.len() as i64,
                attachment.data
            ],
        )
        .context("failed to store an attachment blob")?;
        tx.execute(
            "INSERT INTO session_attachments (session_row, hash, seq, name, at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT DO NOTHING",
            params![
                session_row,
                attachment.hash,
                index as i64 + 1,
                attachment.name,
                attachment.at
            ],
        )
        .context("failed to link a session attachment")?;
    }
    tx.commit()
        .context("failed to commit the attachment replacement")?;
    Ok(())
}

/// Replace a session body inside an existing transaction.
///
/// Writes exactly one table and records the body kind; the other table is
/// cleared so a session can never be readable as both.
///
/// # Errors
///
/// Returns an error when the delete or insert fails.
pub fn replace_body(
    tx: &Transaction<'_>,
    session_row: i64,
    body: &SessionBody,
    attachments: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    tx.execute(
        "DELETE FROM session_events WHERE session_row = ?1",
        [session_row],
    )
    .context("failed to clear the session events")?;
    tx.execute(
        "DELETE FROM session_captured_records WHERE session_row = ?1",
        [session_row],
    )
    .context("failed to clear the captured records")?;
    tx.execute(
        "DELETE FROM session_attachments WHERE session_row = ?1",
        [session_row],
    )
    .context("failed to clear the session attachments")?;
    let kind = match body {
        SessionBody::Events { events } => {
            let mut insert = tx
                .prepare(
                    "INSERT INTO session_events (session_row, seq, event_version, payload)
                     VALUES (?1, ?2, 1, ?3)",
                )
                .context("failed to prepare the session event insert")?;
            for (index, event) in events.iter().enumerate() {
                if let crate::session::SessionEvent::Attachment {
                    media_type,
                    name,
                    at,
                    hash,
                    bytes,
                    ..
                } = event
                {
                    match attachments.get(hash) {
                        Some(data) => {
                            tx.execute(
                                "INSERT INTO attachment_blobs (hash, media_type, bytes, data)
                                 VALUES (?1, ?2, ?3, ?4)
                                 ON CONFLICT(hash) DO NOTHING",
                                params![hash, media_type, *bytes as i64, data],
                            )
                            .context("failed to store an attachment blob")?;
                        }
                        None => {
                            let exists: bool = tx
                                .query_row(
                                    "SELECT EXISTS(SELECT 1 FROM attachment_blobs WHERE hash = ?1)",
                                    [hash],
                                    |row| row.get(0),
                                )
                                .context("failed to check the attachment blob")?;
                            anyhow::ensure!(
                                exists,
                                "attachment {hash} has no payload and no stored blob"
                            );
                        }
                    }
                    tx.execute(
                        "INSERT INTO session_attachments (session_row, hash, seq, name, at)
                         VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT DO NOTHING",
                        params![session_row, hash, index as i64 + 1, name, at],
                    )
                    .context("failed to link a session attachment")?;
                }
                let payload =
                    serde_json::to_vec(event).context("failed to encode a session event")?;
                insert
                    .execute(params![session_row, index as i64 + 1, payload])
                    .context("failed to replace a session event")?;
            }
            "events"
        }
        SessionBody::Captured { records } => {
            let mut insert = tx
                .prepare(
                    "INSERT INTO session_captured_records (session_row, seq, payload)
                     VALUES (?1, ?2, ?3)",
                )
                .context("failed to prepare the captured record insert")?;
            for (index, record) in records.iter().enumerate() {
                let payload =
                    serde_json::to_vec(record).context("failed to encode a captured record")?;
                insert
                    .execute(params![session_row, index as i64 + 1, payload])
                    .context("failed to replace a captured record")?;
            }
            "captured"
        }
    };
    tx.execute(
        "UPDATE sessions SET body_kind = ?2 WHERE id = ?1",
        params![session_row, kind],
    )
    .context("failed to persist the session body kind")?;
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
                row.get(6)?,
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
                row.get(6)?,
            ))
        })
        .context("failed to read session metadata")?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to read session metadata")
}

fn session_from_row(conn: &Connection, row: SessionMetaRow) -> Result<crate::session::Session> {
    let (row, provider, _native, global, cwd, title, source_path) = row;
    let body = replay(conn, row)?;
    // The canonical id is the session's public identity; the provider-native
    // id is only an alternate lookup key.
    let mut session = crate::session::Session::new(SessionId::new(global)?, &provider, body);
    session.cwd = cwd;
    session.title = title;
    session.source_path = Some(source_path);
    Ok(session)
}

/// Run `f` inside one archive read snapshot.
///
/// A savepoint joins an enclosing transaction instead of opening a nested
/// one, so callers can combine several archive reads on one snapshot.
pub(crate) fn read_snapshot<T>(conn: &Connection, f: impl FnOnce() -> Result<T>) -> Result<T> {
    static SNAPSHOT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let savepoint = format!(
        "sivtr_read_snapshot_{}",
        SNAPSHOT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    conn.execute_batch(&format!("SAVEPOINT {savepoint}"))
        .context("failed to open the archive read snapshot")?;
    let result = f();
    conn.execute_batch(&format!("RELEASE {savepoint}"))
        .context("failed to close the archive read snapshot")?;
    result
}

/// Load one archived session inside a caller-owned read snapshot.
///
/// Unlike [`load`], this does not open its own transaction. Callers that need
/// related rows from the same snapshot open one with [`read_snapshot`] first.
pub(crate) fn load_in_snapshot(
    conn: &Connection,
    session_id: &SessionId,
) -> Result<Option<crate::session::Session>> {
    load_inner(conn, session_id)
}

pub fn load(conn: &Connection, session_id: &SessionId) -> Result<Option<crate::session::Session>> {
    read_snapshot(conn, || load_in_snapshot(conn, session_id))
}

fn load_inner(
    conn: &Connection,
    session_id: &SessionId,
) -> Result<Option<crate::session::Session>> {
    let columns =
        "id, provider, session_id, global_id, cwd, title, source_path FROM sessions_native";
    // Public identity is the canonical global id; the provider id is a
    // compatibility fallback only.
    let mut rows = read_meta_rows(
        conn,
        &format!("SELECT {columns} WHERE global_id = ?1 LIMIT 2"),
        session_id.as_str(),
    )?;
    if rows.is_empty() {
        rows = read_meta_rows(
            conn,
            &format!("SELECT {columns} WHERE session_id = ?1 LIMIT 2"),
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

/// Delete attachment blobs no session references anymore.
pub fn prune_orphan_attachments(conn: &Connection) -> Result<usize> {
    conn.execute(
        "DELETE FROM attachment_blobs
         WHERE hash NOT IN (SELECT hash FROM session_attachments)",
        [],
    )
    .context("failed to prune orphan attachments")
}

/// Load one session and the attachment bytes it references.
///
/// Record/search loads stay lazy; only native export needs the payloads.
pub fn load_with_attachments(
    conn: &Connection,
    session_id: &SessionId,
) -> Result<Option<crate::session::Session>> {
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session load snapshot")?;
    let mut session = load_inner(&tx, session_id)?;
    if let Some(session) = &mut session {
        hydrate_attachments(&tx, session)?;
    }
    tx.commit()
        .context("failed to close the session load snapshot")?;
    Ok(session)
}

/// Fill `session.attachments` from the content-addressed blob table.
pub fn hydrate_attachments(conn: &Connection, session: &mut crate::session::Session) -> Result<()> {
    let row: Option<i64> = conn
        .query_row(
            "SELECT id FROM sessions_native WHERE global_id = ?1 LIMIT 1",
            [session.id.as_str()],
            |row| row.get(0),
        )
        .optional()
        .context("failed to resolve the session attachment row")?;
    let Some(row) = row else {
        return Ok(());
    };
    let mut stmt = conn
        .prepare(
            "SELECT a.hash, b.data FROM session_attachments a
             JOIN attachment_blobs b ON b.hash = a.hash
             WHERE a.session_row = ?1",
        )
        .context("failed to prepare the session attachment load")?;
    let rows = stmt
        .query_map([row], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .context("failed to read the session attachments")?;
    for row in rows {
        let (hash, data) = row.context("failed to read a session attachment")?;
        session.attachments.insert(hash, data);
    }
    Ok(())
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
) -> Result<Option<crate::session::Session>> {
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
) -> Result<Option<crate::session::Session>> {
    let columns =
        "id, provider, session_id, global_id, cwd, title, source_path FROM sessions_native";
    let rows = read_provider_rows(
        conn,
        &format!("SELECT {columns} WHERE provider = ?2 AND session_id = ?1 LIMIT 2"),
        session_id.as_str(),
        provider,
    )?;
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
    use crate::session::SessionEvent;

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
        let body = SessionBody::events(vec![first, second]);
        let tx = conn.unchecked_transaction().unwrap();
        replace_body(&tx, row, &body, &std::collections::BTreeMap::new()).unwrap();
        tx.commit().unwrap();
        assert_eq!(replay(&conn, row).unwrap(), body);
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
        replace_body(
            &tx,
            terminal_row,
            &SessionBody::events(vec![terminal.clone()]),
            &std::collections::BTreeMap::new(),
        )
        .unwrap();
        replace_body(
            &tx,
            codex_row,
            &SessionBody::events(vec![codex.clone()]),
            &std::collections::BTreeMap::new(),
        )
        .unwrap();
        tx.commit().unwrap();
        assert_eq!(
            replay(&conn, terminal_row).unwrap(),
            SessionBody::events(vec![terminal])
        );
        assert_eq!(
            replay(&conn, codex_row).unwrap(),
            SessionBody::events(vec![codex])
        );
    }

    #[test]
    fn load_prefers_the_canonical_id_over_a_colliding_native_id() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let canonical = SessionId::new("0190f000-0000-7000-8000-0000000000aa").unwrap();
        // A claude session whose canonical id is the value we look up.
        conn.execute(
            "INSERT INTO sessions (provider, global_id, source_path)
             VALUES ('claude', ?1, '<a>')",
            [canonical.as_str()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO native_links (session_row, provider, native_id, path)
             VALUES (?1, 'claude', 'native-a', '<a>')",
            [conn.last_insert_rowid()],
        )
        .unwrap();
        // A codex session whose provider id happens to equal that canonical id.
        seed_session(&conn, "codex", &canonical);
        let session = load(&conn, &canonical).unwrap().expect("canonical session");
        assert_eq!(session.provider, "claude");
    }

    fn seed_session(conn: &Connection, provider: &str, id: &SessionId) -> i64 {
        conn.execute(
            "INSERT INTO sessions (provider, global_id, source_path)
             VALUES (?1, ?2, ?3)",
            params![
                provider,
                crate::record::global_session_id(
                    crate::agents::AgentProvider::parse(provider).as_ref(),
                    id.as_str()
                ),
                format!("<{}>", id.as_str()),
            ],
        )
        .unwrap();
        let row = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO native_links (session_row, provider, native_id, path)
             VALUES (?1, ?2, ?3, ?4)",
            params![row, provider, id.as_str(), format!("<{}>", id.as_str())],
        )
        .unwrap();
        row
    }
}
