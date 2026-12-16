//! One write path from a decoded session into the archive.

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};

use std::path::PathBuf;

use super::store::{self, SessionUpsert};
use crate::session::{project, NativeLink, Session};

pub use super::session_import::replay_into_agent;
pub use crate::archive::session_crud::{
    delete, delete_session, export_native, export_session, fork_at, resolve_reference,
    DeleteReport, DeleteRequest, DeleteScope, ExportRequest, SessionQuery,
};
pub use crate::archive::session_log::{
    load, load_for, load_session_attachments, load_with_attachments, replace_session_attachments,
    replay, session_attachment_bytes,
};
pub(crate) use crate::archive::session_log::{load_in_snapshot, read_snapshot};
pub use crate::archive::session_native_link::{
    for_session as native_link, session_for_native, upsert as upsert_native_link,
};

/// Persist one complete snapshot of a session.
///
/// This replaces the existing event log; callers must pass the full snapshot,
/// not a delta. Projection can fail before anything is written.
///
/// Returns the canonical id the archive stored. The archive derives it from
/// `(provider, session.id)`; callers must use the returned value rather than
/// assuming their input became the session key.
///
/// # Errors
///
/// Returns an error when projection, the session row, events, or records fail.
pub fn ingest(
    conn: &Connection,
    session: &Session,
    link: Option<&NativeLink>,
    origin: crate::archive::SessionOrigin,
) -> Result<crate::session::SessionId> {
    let source_path = PathBuf::from(session.source_path.clone().unwrap_or_default());
    let workspace_key = match session
        .cwd
        .as_deref()
        .map(std::path::Path::new)
        .and_then(crate::workspace::repo_identity)
    {
        Some(key) => key,
        None => {
            let global =
                crate::record::global_session_id_for(&session.provider, session.id.as_str());
            conn.query_row(
                "SELECT workspace_key FROM sessions
                 WHERE provider = ?1
                   AND (global_id = ?2 OR global_id = ?3
                        OR id IN (SELECT session_row FROM native_links
                                  WHERE provider = ?1 AND native_id = ?3))
                 LIMIT 1",
                rusqlite::params![session.provider.clone(), global, session.id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .context("failed to read the existing session workspace key")?
            .unwrap_or_default()
        }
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
    let (_, row) = store::write_session(
        conn,
        &upsert,
        store::SessionWrite {
            cloud_backed: false,
            clear_cursor: false,
            origin,
            body: Some(&session.body),
            attachments: &session.attachments,
            link,
        },
    )?;
    crate::session::SessionId::new(row.global_id)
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
        let mut session = Session::from_events(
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
        ingest(&conn, &session, None, crate::archive::SessionOrigin::Native).unwrap();

        let title: String = conn
            .query_row(
                "SELECT title FROM sessions_native WHERE provider = 'claude' AND session_id = 's1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(title, "title");
        assert_eq!(
            crate::archive::session_log::load(&conn, &session.id)
                .unwrap()
                .expect("session")
                .body,
            session.body
        );
        ingest(&conn, &session, None, crate::archive::SessionOrigin::Native).unwrap();
        assert_eq!(
            crate::archive::session_log::load(&conn, &session.id)
                .unwrap()
                .expect("session")
                .body,
            session.body,
            "re-import must be idempotent"
        );
    }
}
