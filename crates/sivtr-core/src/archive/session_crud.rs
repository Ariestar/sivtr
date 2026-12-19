//! Session create/update/delete/export operations.

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};

use crate::agents::writer::writer_for;
use crate::agents::AgentProvider;
use crate::archive::session_log::{
    load, load_for, load_session_attachments, load_with_attachments, replace_session_attachments,
    StoredAttachment,
};
use crate::archive::session_native_link::upsert as upsert_native_link;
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

/// One way to address a session for load, delete, or export.
///
/// Lifecycle callers resolve through this type instead of each interpreting
/// bare ids and provider-qualified ids themselves.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionQuery {
    /// Canonical global id; the public identity.
    Canonical(SessionId),
    /// Provider-qualified provider id, for example `codex/<native-id>`.
    Provider {
        provider: String,
        native_id: SessionId,
    },
}

impl SessionQuery {
    /// Parse a `provider/id` reference or a bare canonical id.
    ///
    /// # Errors
    ///
    /// Returns an error when either part is empty.
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.split_once('/') {
            Some((provider, id)) if !provider.is_empty() && !id.is_empty() => Ok(Self::Provider {
                provider: provider.to_string(),
                native_id: SessionId::new(id)?,
            }),
            // A slash always means provider/id; `provider/` is a typo, not a
            // canonical id.
            Some(_) => {
                anyhow::bail!("session address `{raw}` must be PROVIDER/SESSION or a canonical id")
            }
            None => Ok(Self::Canonical(SessionId::new(raw)?)),
        }
    }

    /// Load the addressed session, or `None` when it is not archived.
    ///
    /// # Errors
    ///
    /// Returns an error when the id is ambiguous or the body cannot be read.
    pub fn load(&self, conn: &Connection) -> Result<Option<Session>> {
        match self {
            Self::Canonical(id) => load(conn, id),
            Self::Provider {
                provider,
                native_id,
            } => load_for(conn, provider, native_id),
        }
    }

    /// Load the session with its attachment payloads for native export.
    pub fn load_with_attachments(&self, conn: &Connection) -> Result<Option<Session>> {
        match self {
            Self::Canonical(id) => load_with_attachments(conn, id),
            Self::Provider {
                provider,
                native_id,
            } => {
                let Some(mut session) = load_for(conn, provider, native_id)? else {
                    return Ok(None);
                };
                crate::archive::session_log::hydrate_attachments(conn, &mut session)?;
                Ok(Some(session))
            }
        }
    }

    /// Resolve the addressed archive row.
    pub(crate) fn resolve_row(&self, conn: &Connection) -> Result<Option<i64>> {
        match self {
            Self::Canonical(id) => {
                // The canonical id is authoritative; the provider id is a
                // compatibility fallback only.
                let mut rows: Vec<i64> = conn
                    .prepare("SELECT id FROM sessions WHERE global_id = ?1 LIMIT 2")
                    .context("failed to prepare the session lookup")?
                    .query_map([id.as_str()], |row| row.get(0))
                    .context("failed to read the session lookup")?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .context("failed to read the session lookup")?;
                if rows.is_empty() {
                    rows = conn
                        .prepare("SELECT id FROM sessions_native WHERE session_id = ?1 LIMIT 2")
                        .context("failed to prepare the provider id lookup")?
                        .query_map([id.as_str()], |row| row.get(0))
                        .context("failed to read the provider id lookup")?
                        .collect::<rusqlite::Result<Vec<_>>>()
                        .context("failed to read the provider id lookup")?;
                }
                if rows.len() > 1 {
                    anyhow::bail!(
                        "session id `{id}` is ambiguous across providers; load it through its provider"
                    );
                }
                Ok(rows.first().copied())
            }
            Self::Provider {
                provider,
                native_id,
            } => conn
                .query_row(
                    "SELECT s.id FROM sessions s
                     JOIN native_links n ON n.session_row = s.id
                     WHERE n.provider = ?1 AND n.native_id = ?2
                     LIMIT 2",
                    rusqlite::params![provider, native_id.as_str()],
                    |row| row.get(0),
                )
                .optional()
                .context("failed to resolve the provider-qualified session"),
        }
    }
}

/// One session deletion request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteRequest {
    pub query: SessionQuery,
    pub scope: DeleteScope,
}

/// One native export request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRequest {
    pub query: SessionQuery,
    pub provider: AgentProvider,
    pub root: PathBuf,
}

/// Delete the addressed session; the single entry for CLI and MCP.
///
/// # Errors
///
/// Returns an error when resolution or the transactional delete fails.
pub fn delete_session(conn: &Connection, request: &DeleteRequest) -> Result<DeleteReport> {
    let Some(row) = request.query.resolve_row(conn)? else {
        return Ok(DeleteReport::default());
    };
    delete_row(conn, row, request.scope)
}

/// Export the addressed session to a provider-native file.
///
/// # Errors
///
/// Returns an error when the session is missing or the write fails.
pub fn export_session(conn: &Connection, request: &ExportRequest) -> Result<PathBuf> {
    let session = request
        .query
        .load_with_attachments(conn)?
        .context("session has no archived body")?;
    export_native_loaded(conn, &session, request.provider.clone(), &request.root)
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
    delete_session(
        conn,
        &DeleteRequest {
            query: SessionQuery::Canonical(session_id.clone()),
            scope,
        },
    )
}

/// Remove one resolved archive row and, optionally, its native files.
fn delete_row(conn: &Connection, row: i64, scope: DeleteScope) -> Result<DeleteReport> {
    let native_paths: Vec<PathBuf> = {
        let mut stmt = conn
            .prepare(
                "SELECT path FROM native_links WHERE session_row = ?1
                 UNION
                 SELECT path FROM session_exports WHERE session_row = ?1",
            )
            .context("failed to prepare native session paths")?;
        let rows = stmt
            .query_map([row], |row| row.get::<_, Option<String>>(0))
            .context("failed to read native session paths")?;
        rows.filter_map(|row| row.ok().flatten())
            .map(PathBuf::from)
            .collect()
    };
    let tx = conn
        .unchecked_transaction()
        .context("failed to start the session delete")?;
    let removed = tx
        .execute("DELETE FROM sessions WHERE id = ?1", [row])
        .context("failed to delete the session row")?;
    tx.commit().context("failed to commit the session delete")?;

    // Files go last: a failed row delete must not leave the archive pointing
    // at a transcript that is already gone. A failed unlink after the commit
    // leaves an orphan file, which is recoverable; the row is not.
    let mut native_files = 0;
    if scope == DeleteScope::ArchiveAndNative {
        for path in &native_paths {
            match std::fs::remove_file(path) {
                Ok(()) => native_files += 1,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "deleted the archived session but failed to remove native file {}",
                            path.display()
                        )
                    });
                }
            }
        }
    }

    if let Err(error) = crate::archive::session_log::prune_orphan_attachments(conn) {
        crate::diagnostics::warn(format!("failed to prune orphan attachments: {error:#}"));
    }

    Ok(DeleteReport {
        sessions: removed,
        native_files,
    })
}

/// Export a session to a provider-native file and record the link.
///
/// Re-exporting the same (session, provider) replaces the file this archive
/// previously wrote for it. The provider's own source transcript is never
/// removed: it is the source of truth for a synced session.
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
    let session = load_with_attachments(conn, session_id)?
        .with_context(|| format!("session `{}` has no event log", session_id.as_str()))?;
    export_native_loaded(conn, &session, provider, root)
}

fn export_native_loaded(
    conn: &Connection,
    session: &Session,
    provider: AgentProvider,
    root: &Path,
) -> Result<PathBuf> {
    let writer = writer_for(provider.clone())
        .with_context(|| format!("{} has no native writer", provider.command_name()))?;
    let resolved_id = session.id.clone();
    let provider_name = provider.command_name();
    // Export ownership is tracked separately from the native link: sync can
    // re-point the link at a provider source, while only a file this archive
    // wrote may be deleted on re-export.
    let previous: Option<String> = conn
        .query_row(
            "SELECT e.path FROM session_exports e JOIN sessions s ON s.id = e.session_row
             WHERE s.global_id = ?1 AND e.provider = ?2",
            rusqlite::params![resolved_id.as_str(), provider_name],
            |row| row.get(0),
        )
        .optional()
        .context("failed to read the previous export")?;
    let written = writer.write(
        session,
        root,
        crate::agents::writer::ExportMode::Replace {
            allowed: previous.as_deref().map(Path::new),
        },
    )?;
    if let Some(old) = previous {
        if !same_file(Path::new(&old), &written.path) {
            match std::fs::remove_file(&old) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    // Do not leave an untracked rollout behind: roll the new
                    // file back before reporting the cleanup failure.
                    let _ = std::fs::remove_file(&written.path);
                    return Err(error)
                        .with_context(|| format!("failed to remove the previous export {}", old));
                }
            }
        }
    }
    conn.execute(
        "INSERT INTO session_exports (session_row, provider, path)
         SELECT id, ?2, ?3 FROM sessions WHERE global_id = ?1
         ON CONFLICT(session_row, provider) DO UPDATE SET path = excluded.path",
        rusqlite::params![
            resolved_id.as_str(),
            provider_name,
            written.path.to_string_lossy()
        ],
    )
    .context("failed to record the export path")?;
    upsert_native_link(
        conn,
        &NativeLink {
            session_id: resolved_id,
            provider: provider_name.to_string(),
            native_id: written.native_id,
            path: Some(written.path.display().to_string()),
        },
    )?;
    Ok(written.path)
}

/// Whether two paths name the same file, following symlinked directories.
fn same_file(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Record archive-owned lineage for a child session.
///
/// Only relations this archive creates are stored; provider subagent links
/// wait for a provider that exposes a parent id.
pub(crate) fn set_lineage(
    conn: &Connection,
    child: &SessionId,
    parent: &SessionId,
    relation: &str,
) -> Result<()> {
    let updated = conn
        .execute(
            "UPDATE sessions SET parent_global_id = ?2, relation = ?3 WHERE global_id = ?1",
            rusqlite::params![child.as_str(), parent.as_str(), relation],
        )
        .context("failed to record the session lineage")?;
    anyhow::ensure!(updated == 1, "child session was not archived");
    Ok(())
}

/// One local archive branch waiting to be persisted.
///
/// `attachments` carries links to copy after ingest for bodies that do not
/// embed `SessionEvent::Attachment` records (cloud-restored captured rows).
/// `studio_revision` records optional Studio provenance in `studio.branches`.
pub(crate) struct ArchiveBranch<'a> {
    pub session: &'a Session,
    pub parent: Option<&'a SessionId>,
    pub attachments: &'a [StoredAttachment],
    pub studio_revision: Option<&'a str>,
}

/// Drive-policy target for a newly created local branch.
pub(crate) fn local_branch_target(session: &Session) -> crate::studio::drive::policy::Target {
    crate::studio::drive::policy::Target {
        canonical_id: crate::record::global_session_id_for(&session.provider, session.id.as_str()),
        provider: session.provider.clone(),
        session_id: session.id.as_str().to_string(),
        local: true,
        offloaded: false,
    }
}

/// Persist one local archive branch: reserve its local-only policy before the
/// row can be seen by automatic sync, ingest it as `archive_fork`, copy
/// attachment links, record lineage and optional Studio provenance, and roll
/// back the child and reservation if any step fails. It never launches a
/// provider process.
pub(crate) fn create_archive_branch(
    conn: &Connection,
    branch: ArchiveBranch<'_>,
) -> Result<SessionId> {
    let target = local_branch_target(branch.session);
    crate::studio::drive::policy::reserve_local(conn, &target)
        .context("reserve local-only policy for new branch")?;
    let mut child = None;
    let outcome = (|| -> Result<SessionId> {
        let ingested = crate::archive::session_store::ingest(
            conn,
            branch.session,
            None,
            crate::archive::SessionOrigin::ArchiveFork,
        )?;
        child = Some(ingested.clone());
        if !branch.attachments.is_empty() {
            let row = SessionQuery::Canonical(ingested.clone())
                .resolve_row(conn)?
                .context("new branch was not archived")?;
            replace_session_attachments(conn, row, branch.attachments)
                .context("copy branch attachment links")?;
        }
        if let Some(parent) = branch.parent {
            set_lineage(conn, &ingested, parent, "fork")?;
        }
        if let Some(revision) = branch.studio_revision {
            conn.execute(
                "INSERT INTO studio.branches(session,revision) VALUES (?1,?2)",
                rusqlite::params![ingested.as_str(), revision],
            )
            .context("record branch provenance")?;
        }
        Ok(ingested)
    })();
    match outcome {
        Ok(child) => Ok(child),
        Err(error) => match rollback_archive_branch(conn, child.as_ref(), &target) {
            Ok(()) => Err(error),
            Err(cleanup) => Err(error.context(format!("fork rollback failed: {cleanup:#}"))),
        },
    }
}

/// Undo a partially created archive branch: remove its archive row and the
/// local-only reservation made before it could become visible.
pub(crate) fn rollback_archive_branch(
    conn: &Connection,
    child: Option<&SessionId>,
    target: &crate::studio::drive::policy::Target,
) -> Result<()> {
    if let Some(child) = child {
        delete(conn, child, DeleteScope::Archive)
            .context("remove partially created fork session")?;
    }
    crate::studio::drive::policy::release_reserved(conn, target)
        .context("remove fork policy reservation")
}

/// Fork a session at an event boundary.
///
/// The original timeline is never truncated: the new canonical session owns a
/// copy of the prefix, which is the append-only form of rewind. Captured rows
/// keep their attachment links because their records do not carry attachment
/// events; provider and body semantics stay unchanged.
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
    let (body, attachments) = match &source.body {
        SessionBody::Events { events } => (
            SessionBody::events(events.iter().take(count).cloned().collect()),
            Vec::new(),
        ),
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
            let row = SessionQuery::Canonical(source.id.clone())
                .resolve_row(conn)?
                .context("source session row is missing")?;
            let attachments = load_session_attachments(conn, row)
                .context("read source attachment links for fork")?;
            (SessionBody::captured(forked_records), attachments)
        }
    };
    let mut forked = Session::new(id.clone(), &source.provider, body);
    forked.cwd = source.cwd;
    forked.title = source.title;
    create_archive_branch(
        conn,
        ArchiveBranch {
            session: &forked,
            parent: Some(&source.id),
            attachments: &attachments,
            studio_revision: None,
        },
    )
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
    fn session_query_resolves_provider_and_canonical_ids() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("0190f000-0000-7000-8000-0000000000bb").unwrap();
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
            &std::collections::BTreeMap::new(),
        )
        .unwrap();
        tx.commit().unwrap();

        let provider_query = SessionQuery::parse(&format!("claude/{}", id.as_str())).unwrap();
        assert!(provider_query.load(&conn).unwrap().is_some());
        let canonical_query = SessionQuery::parse(id.as_str()).unwrap();
        assert!(canonical_query.load(&conn).unwrap().is_some());

        let report = delete_session(
            &conn,
            &DeleteRequest {
                query: provider_query,
                scope: DeleteScope::Archive,
            },
        )
        .unwrap();
        assert_eq!(report.sessions, 1);
        assert!(load(&conn, &id).unwrap().is_none());
    }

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
            &std::collections::BTreeMap::new(),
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
        assert_eq!(record.work_ref.path.session(), forked.as_str());
        let link = crate::archive::session_native_link::for_session(&conn, &forked, "terminal")
            .unwrap()
            .expect("fork link");
        assert_eq!(
            record.session.canonical_id.as_deref(),
            Some(link.native_id.as_str())
        );
        let source = load(&conn, &id).unwrap().expect("source");
        let (parent, relation): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT parent_global_id, relation FROM sessions WHERE global_id = ?1",
                [forked.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(parent.as_deref(), Some(source.id.as_str()));
        assert_eq!(relation.as_deref(), Some("fork"));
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
        assert_eq!(copy.provider, "claude");
    }

    #[test]
    fn fork_at_copies_captured_attachments_and_reserves_local_policy() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("0190f000-0000-7000-8000-000000000013").unwrap();
        let session = crate::session::Session::from_records(
            id.clone(),
            "terminal",
            vec![crate::test_fixtures::terminal_record(
                "captured", 1, "captured", "body",
            )],
        );
        let canonical = crate::archive::session_store::ingest(
            &conn,
            &session,
            None,
            crate::archive::SessionOrigin::Import,
        )
        .unwrap();
        let source_row = SessionQuery::Canonical(canonical.clone())
            .resolve_row(&conn)
            .unwrap()
            .expect("source row");
        let bytes = b"captured-image";
        let hash = crate::session::attachment_hash(bytes);
        let attachment = StoredAttachment {
            hash: hash.clone(),
            media_type: "image/png".into(),
            name: Some("shot.png".into()),
            at: None,
            data: bytes.to_vec(),
        };
        replace_session_attachments(&conn, source_row, std::slice::from_ref(&attachment)).unwrap();

        let forked = fork_at(&conn, &canonical, EventSeq::new(1)).unwrap();
        let child_row = SessionQuery::Canonical(forked.clone())
            .resolve_row(&conn)
            .unwrap()
            .expect("fork row");
        let copied = load_session_attachments(&conn, child_row).unwrap();
        assert_eq!(copied.len(), 1);
        assert_eq!(copied[0].hash, hash);
        assert_eq!(copied[0].media_type, "image/png");
        assert_eq!(copied[0].name.as_deref(), Some("shot.png"));
        assert_eq!(copied[0].data, bytes);
        assert_eq!(
            load_session_attachments(&conn, source_row).unwrap().len(),
            1,
            "the parent keeps its attachment link"
        );

        let sync: String = conn
            .query_row(
                "SELECT sync_mode FROM studio.studio_drive_policies WHERE canonical_id=?1",
                [forked.as_str()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(sync, "local-only");
        let copy = load(&conn, &forked).unwrap().expect("fork");
        assert_eq!(copy.provider, "terminal");
        assert!(copy.body.as_records().is_some());
    }

    #[test]
    fn fork_at_rolls_back_child_and_policy_when_ingest_fails() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let id = SessionId::new("0190f000-0000-7000-8000-000000000014").unwrap();
        let session = crate::session::Session::from_events(
            id.clone(),
            "claude",
            vec![SessionEvent::Message {
                role: MessageRole::User,
                text: "first".into(),
                at: None,
            }],
        );
        crate::archive::session_store::ingest(
            &conn,
            &session,
            None,
            crate::archive::SessionOrigin::Import,
        )
        .unwrap();
        conn.execute_batch(
            "CREATE TRIGGER block_archive_fork BEFORE INSERT ON sessions
             WHEN NEW.provider='claude'
             BEGIN SELECT RAISE(ABORT,'injected archive fork failure'); END;",
        )
        .unwrap();
        let error = fork_at(&conn, &id, crate::session::EventSeq::new(1))
            .expect_err("ingest failure must surface");
        assert!(
            format!("{error:#}").contains("injected archive fork failure"),
            "{error:#}"
        );
        let sessions: i64 = conn
            .query_row("SELECT count(*) FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(sessions, 1, "failed fork leaves no visible child");
        let policies: i64 = conn
            .query_row(
                "SELECT count(*) FROM studio.studio_drive_policies",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(policies, 0, "failed fork releases its policy reservation");
    }

    #[test]
    fn codex_reexport_removes_only_the_previous_export() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("rollout-source.jsonl");
        std::fs::write(&source, "{}\n").unwrap();
        let id = SessionId::new("codex-export-source").unwrap();
        let mut session = crate::session::Session::from_events(
            id.clone(),
            "codex",
            vec![SessionEvent::Message {
                role: MessageRole::User,
                text: "hi".into(),
                at: None,
            }],
        );
        session.cwd = Some("/repo".into());
        let canonical = crate::archive::session_store::ingest(
            &conn,
            &session,
            Some(&NativeLink {
                session_id: id.clone(),
                provider: "codex".into(),
                native_id: "codex-export-source".into(),
                path: Some(source.display().to_string()),
            }),
            crate::archive::SessionOrigin::Native,
        )
        .unwrap();

        let first = export_session(
            &conn,
            &ExportRequest {
                query: SessionQuery::Canonical(canonical.clone()),
                provider: AgentProvider::Codex,
                root: dir.path().join("out-1"),
            },
        )
        .unwrap();
        let link = crate::archive::session_native_link::for_session(&conn, &canonical, "codex")
            .unwrap()
            .expect("codex link");
        assert!(
            first
                .file_name()
                .is_some_and(|name| name.to_string_lossy().contains(&link.native_id)),
            "the rollout filename carries the payload id"
        );

        let second = export_session(
            &conn,
            &ExportRequest {
                query: SessionQuery::Canonical(canonical),
                provider: AgentProvider::Codex,
                root: dir.path().join("out-2"),
            },
        )
        .unwrap();
        assert!(!first.exists(), "the superseded export is removed");
        assert!(second.exists());
        assert!(source.exists(), "the provider source transcript is kept");
    }

    #[test]
    fn delete_native_scope_removes_the_file_after_the_row() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("native.jsonl");
        std::fs::write(&source, "{}\n").unwrap();
        let id = SessionId::new("0190f000-0000-7000-8000-000000000021").unwrap();
        let session = crate::session::Session::from_events(
            id.clone(),
            "claude",
            vec![SessionEvent::Message {
                role: MessageRole::User,
                text: "hi".into(),
                at: None,
            }],
        );
        let canonical = crate::archive::session_store::ingest(
            &conn,
            &session,
            Some(&NativeLink {
                session_id: id.clone(),
                provider: "claude".into(),
                native_id: "native-1".into(),
                path: Some(source.display().to_string()),
            }),
            crate::archive::SessionOrigin::Native,
        )
        .unwrap();

        let report = delete(&conn, &canonical, DeleteScope::ArchiveAndNative).unwrap();
        assert_eq!(report.sessions, 1);
        assert_eq!(report.native_files, 1);
        assert!(!source.exists(), "the native file is removed");
        assert!(load(&conn, &canonical).unwrap().is_none());
    }

    #[test]
    fn deleting_sessions_prunes_orphan_attachment_blobs() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let bytes = b"shared image";
        let hash = crate::session::attachment_hash(bytes);
        let mut ids = Vec::new();
        for session_id in ["attachment-one", "attachment-two"] {
            let id = SessionId::new(session_id).unwrap();
            let mut session = crate::session::Session::from_events(
                id.clone(),
                "claude",
                vec![SessionEvent::Attachment {
                    media_type: "image/png".into(),
                    name: None,
                    at: None,
                    hash: hash.clone(),
                    bytes: bytes.len() as u64,
                }],
            );
            session.attachments.insert(hash.clone(), bytes.to_vec());
            session.source_path = Some(format!("/tmp/{session_id}.jsonl"));
            ids.push(
                crate::archive::session_store::ingest(
                    &conn,
                    &session,
                    None,
                    crate::archive::SessionOrigin::Native,
                )
                .unwrap(),
            );
        }
        let blobs = |conn: &Connection| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM attachment_blobs", [], |row| {
                row.get(0)
            })
            .unwrap()
        };
        assert_eq!(blobs(&conn), 1, "identical payloads are stored once");

        delete(&conn, &ids[0], DeleteScope::Archive).unwrap();
        assert_eq!(blobs(&conn), 1, "the shared payload survives one delete");
        delete(&conn, &ids[1], DeleteScope::Archive).unwrap();
        assert_eq!(blobs(&conn), 0, "the last reference prunes the blob");
    }

    #[test]
    fn export_hydrates_attachment_payloads() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original.jsonl");
        std::fs::write(&source, "{}\n").unwrap();
        let bytes = b"hello";
        let hash = crate::session::attachment_hash(bytes);
        let id = SessionId::new("attachment-export").unwrap();
        let mut session = crate::session::Session::from_events(
            id.clone(),
            "claude",
            vec![SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: None,
                at: None,
                hash: hash.clone(),
                bytes: bytes.len() as u64,
            }],
        );
        session.cwd = Some("/repo".into());
        session.attachments.insert(hash.clone(), bytes.to_vec());
        let canonical = crate::archive::session_store::ingest(
            &conn,
            &session,
            Some(&NativeLink {
                session_id: id.clone(),
                provider: "claude".into(),
                native_id: "attachment-export".into(),
                path: Some(source.display().to_string()),
            }),
            crate::archive::SessionOrigin::Native,
        )
        .unwrap();

        let path = export_session(
            &conn,
            &ExportRequest {
                query: SessionQuery::Canonical(canonical),
                provider: AgentProvider::Claude,
                root: dir.path().join("projects"),
            },
        )
        .unwrap();
        let read =
            crate::agents::session_reader::read_session(AgentProvider::Claude, &path).unwrap();
        assert_eq!(
            read.attachments.get(&hash).map(Vec::as_slice),
            Some(bytes.as_slice())
        );
        assert!(matches!(
            read.body.as_events().and_then(|events| events.first()),
            Some(SessionEvent::Attachment { hash: stored, .. }) if stored == &hash
        ));
    }

    #[test]
    fn export_never_removes_the_provider_source_file() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original.jsonl");
        std::fs::write(&source, "{}\n").unwrap();
        let id = SessionId::new("claude-export-source").unwrap();
        let mut session = crate::session::Session::from_events(
            id.clone(),
            "claude",
            vec![SessionEvent::Message {
                role: MessageRole::User,
                text: "hi".into(),
                at: None,
            }],
        );
        session.cwd = Some("/repo".into());
        let canonical = crate::archive::session_store::ingest(
            &conn,
            &session,
            Some(&NativeLink {
                session_id: id.clone(),
                provider: "claude".into(),
                native_id: "claude-export-source".into(),
                path: Some(source.display().to_string()),
            }),
            crate::archive::SessionOrigin::Native,
        )
        .unwrap();
        let root = dir.path().join("projects");
        let request = ExportRequest {
            query: SessionQuery::Canonical(canonical),
            provider: AgentProvider::Claude,
            root: root.clone(),
        };
        let first = export_session(&conn, &request).unwrap();
        assert!(first.exists());
        assert!(
            source.exists(),
            "export must not delete the source transcript"
        );
        let second = export_session(&conn, &request).unwrap();
        assert_eq!(first, second, "re-export replaces its own file");
        assert!(source.exists());
    }
}
