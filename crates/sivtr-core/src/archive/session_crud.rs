//! Session create/update/delete/export operations.

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};

use crate::agents::writer::writer_for;
use crate::agents::AgentProvider;
use crate::archive::session_log::load;
use crate::archive::session_native_link::{
    for_session as native_link, upsert as upsert_native_link,
};
use crate::record::WorkRef;
use crate::session::{EventSeq, NativeLink, Session, SessionBody, SessionId};

/// Which side of a session deletion to remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteScope {
    Archive,
    ArchiveAndNative,
}

/// Result of one session deletion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeleteReport {
    pub sessions: usize,
    pub native_files: usize,
}

/// Delete a session and, optionally, its provider-native files.
///
/// The archive row owns its events and native links through foreign keys, so
/// deleting the row cascades those tables.
///
/// # Errors
///
/// Returns an error when the transaction fails or a requested native file
/// cannot be removed.
pub fn delete(
    conn: &Connection,
    session_id: &SessionId,
    scope: DeleteScope,
) -> Result<DeleteReport> {
    let rows: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM sessions_native
                 WHERE global_id = ?1 OR session_id = ?1
                 LIMIT 2",
            )
            .context("failed to prepare the session delete lookup")?;
        let rows = stmt
            .query_map([session_id.as_str()], |row| row.get(0))
            .context("failed to read the session delete lookup")?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("failed to read the session delete lookup")?
    };
    if rows.len() > 1 {
        anyhow::bail!(
            "session id `{session_id}` is ambiguous across providers; delete it through its provider"
        );
    }
    let Some(row) = rows.first() else {
        return Ok(DeleteReport::default());
    };
    let native_paths: Vec<PathBuf> = {
        let mut stmt = conn
            .prepare("SELECT path FROM native_links WHERE session_row = ?1")
            .context("failed to prepare native session paths")?;
        let rows = stmt
            .query_map([row], |row| row.get::<_, Option<String>>(0))
            .context("failed to read native session paths")?;
        rows.filter_map(|row| row.ok().flatten())
            .map(PathBuf::from)
            .collect()
    };
    let mut native_files = 0;
    if scope == DeleteScope::ArchiveAndNative {
        for path in &native_paths {
            match std::fs::remove_file(path) {
                Ok(()) => native_files += 1,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("failed to remove native session {}", path.display())
                    });
                }
            }
        }
    }
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session delete")?;
    let removed = tx
        .execute("DELETE FROM sessions WHERE id = ?1", [row])
        .context("failed to delete the session row")?;
    tx.commit().context("failed to commit the session delete")?;

    Ok(DeleteReport {
        sessions: removed,
        native_files,
    })
}

/// Export a session to a provider-native file and record the link.
///
/// Re-exporting the same (session, provider) writes an atomic replacement and
/// removes the previously linked native file, so an export cannot accumulate
/// duplicate provider copies.
///
/// # Errors
///
/// Returns an error when the session is missing, the provider has no writer,
/// or the write fails.
pub fn export_native(
    conn: &Connection,
    session_id: &SessionId,
    provider: AgentProvider,
    root: &Path,
) -> Result<PathBuf> {
    let session = load(conn, session_id)?
        .with_context(|| format!("session `{}` has no event log", session_id.as_str()))?;
    let writer = writer_for(provider.clone())
        .with_context(|| format!("{} has no native writer", provider.command_name()))?;
    let resolved_id = session.id.clone();
    let previous = native_link(conn, &resolved_id, provider.command_name())?
        .and_then(|link| link.path.map(PathBuf::from));
    let path = writer.write(
        &session,
        root,
        crate::agents::writer::ExportMode::Replace {
            allowed: previous.as_deref(),
        },
    )?;
    if previous.as_deref().is_some_and(|old| old != path) {
        if let Some(old) = previous {
            std::fs::remove_file(&old).with_context(|| {
                format!("failed to remove old native session {}", old.display())
            })?;
        }
    }
    upsert_native_link(
        conn,
        &NativeLink {
            session_id: resolved_id,
            provider: provider.command_name().to_string(),
            native_id: path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| session_id.as_str().to_string()),
            path: Some(path.display().to_string()),
        },
    )?;
    Ok(path)
}

/// Fork a session at an event boundary.
///
/// The original timeline is never truncated: the new canonical session owns a
/// copy of the prefix, which is the append-only form of rewind.
///
/// # Errors
///
/// Returns an error when the source session or event position is missing.
pub fn fork_at(conn: &Connection, session_id: &SessionId, at: EventSeq) -> Result<SessionId> {
    let source = load(conn, session_id)?
        .with_context(|| format!("session `{}` has no event log", session_id.as_str()))?;
    let count = at.get() as usize;
    if count == 0 || count > source.body.len() {
        anyhow::bail!(
            "cannot fork `{}` at event {}; the log has {} entries",
            session_id.as_str(),
            at.get(),
            source.body.len()
        );
    }
    let id = SessionId::now_v7();
    let body = match &source.body {
        SessionBody::Events { events } => {
            SessionBody::events(events.iter().take(count).cloned().collect())
        }
        SessionBody::Captured { records } => {
            let provider = AgentProvider::parse(&source.provider);
            let mut forked_records: Vec<_> = records.iter().take(count).cloned().collect();
            for record in &mut forked_records {
                let index = record.work_ref.index();
                let reference = match &provider {
                    Some(provider) => WorkRef::agent(provider.clone(), id.as_str(), index),
                    None => WorkRef::terminal(id.as_str(), index),
                };
                record.work_ref = reference.with_at(record.work_ref.at);
                record.session.canonical_id = Some(id.as_str().to_string());
                record.session.provider = provider.clone();
            }
            SessionBody::captured(forked_records)
        }
    };
    let mut forked = Session::new(id.clone(), &source.provider, body);
    forked.cwd = source.cwd;
    forked.title = source.title;
    crate::archive::session_store::ingest(
        conn,
        &forked,
        None,
        crate::archive::SessionOrigin::ArchiveFork,
    )?;
    Ok(id)
}

/// Resolve a user-facing `session/<id>[...]` reference to the legacy
/// provider-qualified address used by the loaders.
///
/// # Errors
///
/// Returns an error when the archive cannot be read.
pub fn resolve_reference(raw: &str) -> Result<Option<String>> {
    let Some(rest) = raw.strip_prefix("session/") else {
        return Ok(None);
    };
    let mut parts = rest.splitn(2, '/');
    let Some(session_id) = parts.next() else {
        return Ok(None);
    };
    let suffix = parts
        .next()
        .map(|tail| format!("/{tail}"))
        .unwrap_or_default();
    let conn = crate::archive::open()?;
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT provider, session_id FROM sessions_native
             WHERE global_id = ?1
             LIMIT 1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .with_context(|| format!("failed to resolve session reference `{session_id}`"))?;
    let resolved = row.map(|(provider, session)| format!("{provider}/{session}{suffix}"));
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{record::MessageRole, session::SessionEvent};

    #[test]
    fn delete_removes_events_links_and_rows() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("0190f000-0000-7000-8000-000000000010").unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, global_id, source_path)
             VALUES ('claude', ?1, '<test>')",
            rusqlite::params![id.as_str()],
        )
        .unwrap();
        let row = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO native_links (session_row, provider, native_id, path)
             VALUES (?1, 'claude', ?2, '<test>')",
            rusqlite::params![row, id.as_str()],
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        crate::archive::session_log::replace_body(
            &tx,
            row,
            &SessionBody::events(vec![SessionEvent::Message {
                role: MessageRole::User,
                text: "hi".into(),
                at: None,
            }]),
        )
        .unwrap();
        tx.commit().unwrap();
        crate::archive::session_native_link::upsert(
            &conn,
            &NativeLink {
                session_id: id.clone(),
                provider: "claude".into(),
                native_id: "native-1".into(),
                path: Some("/tmp/native-1".into()),
            },
        )
        .unwrap();
        assert_eq!(
            delete(&conn, &id, DeleteScope::Archive).unwrap(),
            DeleteReport {
                sessions: 1,
                native_files: 0
            }
        );
        assert!(load(&conn, &id).unwrap().is_none());
        for table in ["session_events", "session_captured_records", "native_links"] {
            let count: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "{table} must cascade with the session row");
        }
    }

    #[test]
    fn fork_at_rebases_captured_record_identity() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("0190f000-0000-7000-8000-000000000012").unwrap();
        let session = crate::session::Session::from_records(
            id.clone(),
            "terminal",
            vec![crate::test_fixtures::terminal_record(
                "capture", 1, "capture", "body",
            )],
        );
        crate::archive::session_store::ingest(
            &conn,
            &session,
            None,
            crate::archive::SessionOrigin::Capture,
        )
        .unwrap();
        let forked = fork_at(&conn, &id, crate::session::EventSeq::new(1)).unwrap();
        let copy = load(&conn, &forked).unwrap().expect("fork");
        let record = &copy.body.as_records().expect("captured fork")[0];
        assert_eq!(
            record.session.canonical_id.as_deref(),
            Some(forked.as_str())
        );
        assert_eq!(
            record.work_ref.path.session(),
            crate::record::global_session_id(None, forked.as_str())
        );
    }

    #[test]
    fn fork_at_copies_a_prefix_without_truncating_the_source() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("0190f000-0000-7000-8000-000000000011").unwrap();
        let session = crate::session::Session::from_events(
            id.clone(),
            "claude",
            vec![
                SessionEvent::Message {
                    role: MessageRole::User,
                    text: "first".into(),
                    at: None,
                },
                SessionEvent::Message {
                    role: MessageRole::Assistant,
                    text: "second".into(),
                    at: None,
                },
            ],
        );
        crate::archive::session_store::ingest(
            &conn,
            &session,
            None,
            crate::archive::SessionOrigin::Capture,
        )
        .unwrap();
        let forked = fork_at(&conn, &id, crate::session::EventSeq::new(1)).unwrap();
        let original = load(&conn, &id).unwrap().expect("source");
        let copy = load(&conn, &forked).unwrap().expect("fork");
        assert_eq!(original.body.len(), 2);
        assert_eq!(copy.body.len(), 1);
    }
}
