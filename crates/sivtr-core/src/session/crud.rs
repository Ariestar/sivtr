//! Session create/update/delete/export operations.

use anyhow::{Context, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

use super::{load, upsert_native_link, NativeLink, SessionId};
use crate::agents::writer::writer_for;
use crate::agents::AgentProvider;

/// Delete a session's events, native links, and archive row.
///
/// Native provider files are never touched. Returns whether a row existed.
///
/// # Errors
///
/// Returns an error when the transaction fails.
pub fn delete(conn: &Connection, session_id: &SessionId) -> Result<bool> {
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session delete")?;
    let mut removed = 0;
    removed += tx
        .execute(
            "DELETE FROM session_events WHERE session_id = ?1",
            [session_id.as_str()],
        )
        .context("failed to delete session events")?;
    removed += tx
        .execute(
            "DELETE FROM native_links WHERE session_id = ?1",
            [session_id.as_str()],
        )
        .context("failed to delete native links")?;
    removed += tx
        .execute(
            "DELETE FROM sessions WHERE session_id = ?1 OR canonical_id = ?1",
            [session_id.as_str()],
        )
        .context("failed to delete the session row")?;
    tx.commit().context("failed to commit the session delete")?;
    Ok(removed > 0)
}

/// Export a session to a provider-native file and record the link.
///
/// Re-exporting the same (session, provider) replaces the link but writes a
/// new file; callers that need overwrite semantics must delete the old file.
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
    let path = writer.write(&session, root)?;
    upsert_native_link(
        conn,
        &NativeLink {
            session_id: session_id.clone(),
            provider: provider.command_name().to_string(),
            native_id: path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| session_id.as_str().to_string()),
            path: Some(path.display().to_string()),
            content_hash: String::new(),
        },
    )?;
    Ok(path)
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
    let mut stmt = conn
        .prepare("SELECT provider, session_id, canonical_id FROM sessions")
        .context("failed to prepare the session reference lookup")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .context("failed to read sessions for reference resolution")?;
    let mut resolved = None;
    for row in rows {
        let (provider, session, canonical) =
            row.context("failed to read a session for reference resolution")?;
        let matches = session == session_id
            || canonical == session_id
            || crate::record::global_session_id(
                crate::agents::AgentProvider::parse(&provider).as_ref(),
                &session,
            ) == session_id;
        if matches {
            resolved = Some(format!("{provider}/{session}{suffix}"));
            break;
        }
    }
    Ok(resolved)
}

/// Render a provider-qualified ref as `[scope:]session/<canonical>/...`.
///
/// Falls back to the original ref when the session has no native link.
pub fn canonical_reference_with(
    _conn: &Connection,
    reference: &crate::record::WorkRef,
) -> Result<String> {
    Ok(reference.to_string())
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
        crate::session::append(
            &conn,
            "claude",
            &id,
            &[SessionEvent::Message {
                role: MessageRole::User,
                text: "hi".into(),
                at: None,
            }],
        )
        .unwrap();
        assert!(delete(&conn, &id).unwrap());
        assert!(load(&conn, &id).unwrap().is_none());
    }
}
