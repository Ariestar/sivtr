//! Archive reads and writes: session upserts and record-blob loads.
//!
//! Records are stored as MessagePack [`WorkRecord`] blobs — the same layout
//! the per-file parse cache used before the archive — so refs, part text,
//! and tool payloads round-trip byte-identically. Upserts resolve an existing
//! row by session id *or* source path first, keeping one row per file even
//! when the derived session id changes between parses.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;

use crate::record::{record_identity, WorkOutcome, WorkRecord};

/// Virtual source-path prefix for one-shot terminal captures. These rows live
/// in the terminal namespace but are not owned by the terminal log sync.
pub const CAPTURE_SOURCE_PREFIX: &str = "capture://";

/// Which blob column a load materializes: full part text or the stripped
/// metadata view (mirrors [`crate::query::LoadMode`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlobMode {
    Full,
    Light,
}

/// `(mtime secs, mtime nanos, size)` freshness stamp of a source file —
/// the same fingerprint the parse cache used.
pub type Stamp = (u64, u32, u64);

/// One archived session row, as the sync engine and query layer see it.
#[derive(Debug, Clone)]
pub struct ArchiveSession {
    pub row_id: i64,
    pub provider: String,
    pub session_id: String,
    pub source_path: String,
    pub stamp: Stamp,
}

/// Everything needed to store one session's records.
pub struct SessionUpsert<'a> {
    pub provider: &'a str,
    pub session_id: &'a str,
    pub source_path: &'a Path,
    pub cwd: Option<&'a str>,
    pub workspace_key: &'a str,
    pub title: Option<&'a str>,
    pub stamp: Stamp,
    pub fingerprint: u64,
    pub records: &'a [WorkRecord],
    pub usage_events: &'a [crate::usage::UsageEvent],
}

/// Insert or replace one session and its records. Returns `true` when a new
/// row was created, `false` when an existing row (matched by session id or
/// source path) was updated in place. The session, records, findings, and
/// usage events commit together so a failed write never stamps partial data.
pub fn upsert_session(conn: &Connection, up: &SessionUpsert) -> Result<bool> {
    write_session(
        conn,
        up,
        SessionWrite {
            cloud_backed: false,
            clear_cursor: false,
            origin: crate::archive::SessionOrigin::Native,
            body: None,
            attachments: &std::collections::BTreeMap::new(),
            link: None,
        },
    )
    .map(|(inserted, _)| inserted)
}

/// Last consumed source position for one session. The decoder version guards
/// against a format change reusing a stale offset.
pub fn get_session_cursor(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<(i64, i64)>> {
    let row = conn
        .query_row(
            "SELECT cursor, decoder_version FROM session_cursors
             WHERE provider = ?1 AND session_id = ?2",
            params![provider, session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(row)
}

pub fn set_session_cursor(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    cursor: i64,
    decoder_version: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO session_cursors (provider, session_id, cursor, decoder_version, updated_at)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(provider, session_id) DO UPDATE SET
           cursor = excluded.cursor,
           decoder_version = excluded.decoder_version,
           updated_at = excluded.updated_at",
        params![provider, session_id, cursor, decoder_version],
    )?;
    Ok(())
}

/// Import commits the replacement records and drops the source cursor in one
/// transaction: an imported prefix must not be combined with the native
/// source offset that produced the previous, longer record set.
pub fn upsert_imported(conn: &Connection, up: &SessionUpsert) -> Result<bool> {
    Ok(write_session(
        conn,
        up,
        SessionWrite {
            cloud_backed: false,
            clear_cursor: true,
            origin: crate::archive::SessionOrigin::Import,
            body: None,
            attachments: &std::collections::BTreeMap::new(),
            link: None,
        },
    )?
    .0)
}

/// Cloud materialization commits the session and its cloud-backed marker in
/// one transaction so a failed marker write cannot expose a row to source
/// reconciliation.
pub fn upsert_cloud_backed(conn: &Connection, up: &SessionUpsert) -> Result<(bool, SessionRow)> {
    write_session(
        conn,
        up,
        SessionWrite {
            cloud_backed: true,
            clear_cursor: false,
            origin: crate::archive::SessionOrigin::Native,
            body: None,
            attachments: &std::collections::BTreeMap::new(),
            link: None,
        },
    )
}

/// Policy knobs for one transactional session write.
pub struct SessionWrite<'a> {
    pub cloud_backed: bool,
    pub clear_cursor: bool,
    pub origin: crate::archive::SessionOrigin,
    pub body: Option<&'a crate::session::SessionBody>,
    pub attachments: &'a std::collections::BTreeMap<String, Vec<u8>>,
    pub link: Option<&'a crate::session::NativeLink>,
}

/// The single transactional session write entry.
///
/// `body` replaces the event log when present; `link` is written in the same
/// transaction. `cloud_backed` and `clear_cursor` are write policies, not
/// separate write paths.
pub fn write_session(
    conn: &Connection,
    up: &SessionUpsert,
    write: SessionWrite<'_>,
) -> Result<(bool, SessionRow)> {
    let SessionWrite {
        cloud_backed,
        clear_cursor,
        origin,
        body,
        attachments,
        link,
    } = write;
    let (started_at, ended_at) = session_time_bounds(up.records);
    let cwd_norm = up
        .cwd
        .map(|cwd| crate::agents::normalize_path_for_match(Path::new(cwd)))
        .unwrap_or_default();
    let project = project_from_cwd(up.cwd);
    let computed_id = crate::record::global_session_id_for(up.provider, up.session_id);

    let tx = conn
        .unchecked_transaction()
        .context("Failed to begin the archive upsert transaction")?;
    let id_row: Option<(i64, i64, i64, i64, String)> = tx
        .query_row(
            "SELECT id, content_revision, starred, cloud_backed, global_id
             FROM sessions
             WHERE global_id = ?1 OR global_id = ?2
               OR id IN (SELECT session_row FROM native_links
                         WHERE provider = ?3 AND native_id = ?2)
             LIMIT 2",
            params![computed_id, up.session_id, up.provider],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()
        .context("Failed to look up archived session by id")?;
    // Only a native source has a path identity; managed rows store an empty
    // path and are matched by canonical id alone.
    let path_row: Option<(i64, Option<String>, i64, i64, i64, String)> =
        if origin.is_native() && !up.source_path.as_os_str().is_empty() {
            tx.query_row(
                "SELECT s.id,
                        (SELECT n.native_id FROM native_links n
                          WHERE n.session_row = s.id AND n.provider = s.provider),
                        s.content_revision, s.starred, s.cloud_backed, s.global_id
                 FROM sessions_native s
                 WHERE s.provider = ?1 AND s.source_path = ?2 AND s.origin = 'native'",
                params![up.provider, up.source_path.to_string_lossy()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()
            .context("Failed to look up archived session by path")?
        } else {
            None
        };

    // The same file re-parsed under a changed id keeps its row (path match,
    // id adopted); a genuine new session inserts. A session id that now
    // belongs to a different file loses that claim: the current file wins
    // the id, keeping one row per source file.
    let adopted_by_path = path_row.as_ref().is_some_and(|(path, _, _, _, _, _)| {
        id_row.as_ref().is_none_or(|(id, _, _, _, _)| *id != *path)
    });
    let existing_row = match (id_row, path_row) {
        (
            Some((id, _, _, id_backed, _id_global)),
            Some((path, path_native, revision, starred, path_backed, path_global)),
        ) if id != path => {
            tx.execute("DELETE FROM sessions WHERE id = ?1", [id])
                .context("Failed to release a session id claimed by another file")?;
            let backed = id_backed != 0
                || (path_native.as_deref() == Some(up.session_id) && path_backed != 0);
            Some((path, revision, starred, backed, path_global))
        }
        (Some((row, revision, starred, backed, global)), _) => {
            Some((row, revision, starred, backed != 0, global))
        }
        (_, Some((row, native_id, revision, starred, backed, global))) => Some((
            row,
            revision,
            starred,
            native_id.as_deref() == Some(up.session_id) && backed != 0,
            global,
        )),
        (None, None) => None,
    };
    let canonical_id = existing_row
        .as_ref()
        .map(|(_, _, _, _, global)| global.clone())
        .unwrap_or_else(|| computed_id.clone());
    // The canonical id is the only session identity in the archive. Rebind
    // every record to it now, so stored records, search postings, and refs
    // all agree even when projection ran before the row existed. Projection
    // usually already hashed the right id, so the common path borrows.
    let needs_rebind = |records: &[WorkRecord]| {
        records
            .iter()
            .any(|record| record.work_ref.path.session() != canonical_id)
    };
    let rebind = needs_rebind(up.records);
    let records = if rebind {
        std::borrow::Cow::Owned(rebind_records(up.records, &canonical_id))
    } else {
        std::borrow::Cow::Borrowed(up.records)
    };
    let captured_body = match body {
        Some(crate::session::SessionBody::Captured { records: captured })
            if needs_rebind(captured) =>
        {
            Some(crate::session::SessionBody::captured(rebind_records(
                captured,
                &canonical_id,
            )))
        }
        _ => None,
    };
    let body = captured_body.as_ref().or(body);
    let (session_row, content_revision, starred, persisted_cloud_backed) = match existing_row {
        Some((row, revision, starred, persisted_cloud_backed, _)) => {
            let next_revision = revision.saturating_add(1);
            tx.execute(
                "UPDATE sessions SET source_path = ?2,
                 cwd = ?3, cwd_norm = ?4, workspace_key = ?5, title = ?6, started_at = ?7,
                 ended_at = ?8, record_count = ?9, project = ?10, mtime_secs = ?11,
                 mtime_nanos = ?12, size = ?13, files_fingerprint = ?14,
                 content_revision = ?15, origin = ?16,
                 synced_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE id = ?1",
                params![
                    row,
                    up.source_path.to_string_lossy(),
                    up.cwd,
                    cwd_norm,
                    up.workspace_key,
                    up.title,
                    started_at,
                    ended_at,
                    up.records.len() as i64,
                    project,
                    up.stamp.0 as i64,
                    up.stamp.1 as i64,
                    up.stamp.2 as i64,
                    up.fingerprint as i64,
                    next_revision,
                    origin.as_str(),
                ],
            )
            .with_context(|| format!("Failed to update archived session {}", up.session_id))?;
            (row, next_revision, starred != 0, persisted_cloud_backed)
        }
        None => {
            tx.execute(
                "INSERT INTO sessions (provider, global_id, source_path, cwd,
                 cwd_norm, workspace_key, title, started_at, ended_at, record_count, project,
                 mtime_secs, mtime_nanos, size, files_fingerprint, content_revision,
                 origin, synced_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?,
                 strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
                params![
                    up.provider,
                    canonical_id,
                    up.source_path.to_string_lossy(),
                    up.cwd,
                    cwd_norm,
                    up.workspace_key,
                    up.title,
                    started_at,
                    ended_at,
                    up.records.len() as i64,
                    project,
                    up.stamp.0 as i64,
                    up.stamp.1 as i64,
                    up.stamp.2 as i64,
                    up.fingerprint as i64,
                    origin.as_str(),
                ],
            )
            .with_context(|| format!("Failed to insert archived session {}", up.session_id))?;
            (tx.last_insert_rowid(), 1, false, false)
        }
    };
    let cloud_backed = cloud_backed || persisted_cloud_backed;
    let inserted = existing_row.is_none();

    replace_secret_findings(&tx, session_row, &records)?;
    replace_usage_events(&tx, session_row, up.usage_events)?;
    tx.execute(
        "DELETE FROM cloud_session_cache WHERE session_row = ?1",
        [session_row],
    )
    .context("Failed to invalidate cached cloud hash")?;
    tx.execute(
        "UPDATE sessions SET cloud_backed = ?2 WHERE id = ?1",
        params![session_row, cloud_backed as i64],
    )
    .context("Failed to persist the cloud-backed marker")?;
    if clear_cursor {
        tx.execute(
            "DELETE FROM session_cursors WHERE provider = ?1 AND session_id = ?2",
            params![up.provider, up.session_id],
        )
        .context("Failed to invalidate the imported session cursor")?;
    }
    let prior_unreadable = projected_session_records(&tx, session_row).is_err();
    replace_records(&tx, session_row, &records, prior_unreadable)?;
    if let Some(body) = body {
        super::session_log::replace_body(&tx, session_row, body, attachments)?;
    } else {
        // Callers that upsert records without a body (legacy capture paths)
        // still get their records stored as the captured truth; a native event
        // log is never rewritten from records, because that would change the
        // body kind.
        let kind: Option<String> = tx
            .query_row(
                "SELECT body_kind FROM sessions_native WHERE id = ?1",
                [session_row],
                |row| row.get(0),
            )
            .optional()
            .context("Failed to read the session body kind")?;
        let has_body: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM session_events WHERE session_row = ?1)
                     OR EXISTS(SELECT 1 FROM session_captured_records WHERE session_row = ?1)",
                [session_row],
                |row| row.get(0),
            )
            .context("Failed to check the stored session body")?;
        let captured = kind.as_deref() == Some("captured");
        if !captured && prior_unreadable {
            let cause = projected_session_records(&tx, session_row)
                .err()
                .map(|error| format!("{error:#}"))
                .unwrap_or_default();
            anyhow::bail!(
                "archived session `{}` has an unreadable body ({cause}); rebuild or re-import it instead of reporting success",
                up.session_id
            );
        }
        if captured || (!has_body && !records.is_empty()) {
            super::session_log::replace_body(
                &tx,
                session_row,
                &crate::session::SessionBody::captured(records.to_vec()),
                attachments,
            )?;
        }
    }
    match link {
        Some(link) => super::session_native_link::upsert_in_tx(&tx, session_row, link)?,
        None => {
            // Every session keeps a native link row: it is the only place the
            // provider's own id is stored.
            let native = crate::session::NativeLink {
                session_id: crate::session::SessionId::new(up.session_id)?,
                provider: up.provider.to_string(),
                native_id: up.session_id.to_string(),
                path: (!up.source_path.as_os_str().is_empty())
                    .then(|| up.source_path.to_string_lossy().into_owned()),
            };
            if adopted_by_path && origin.is_native() {
                super::session_native_link::upsert_in_tx(&tx, session_row, &native)?;
            } else {
                super::session_native_link::insert_ignore_in_tx(&tx, session_row, &native)?;
            }
        }
    }
    let (parent_session_id, relation): (Option<String>, Option<String>) = tx
        .query_row(
            "SELECT parent_global_id, relation FROM sessions WHERE id = ?1",
            [session_row],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .context("Failed to read the session lineage")?;
    tx.commit().context("Failed to commit archived session")?;

    Ok((
        inserted,
        SessionRow {
            row_id: session_row,
            provider: up.provider.to_string(),
            session_id: up.session_id.to_string(),
            source_path: up.source_path.to_string_lossy().into_owned(),
            cwd: up.cwd.map(str::to_string),
            workspace_key: up.workspace_key.to_string(),
            title: up.title.map(str::to_string),
            project,
            starred,
            started_at,
            ended_at,
            record_count: records.len() as i64,
            mtime_secs: up.stamp.0 as i64,
            mtime_nanos: up.stamp.1 as i64,
            size: up.stamp.2 as i64,
            files_fingerprint: up.fingerprint as i64,
            content_revision,
            cloud_backed,
            global_id: canonical_id,
            parent_session_id,
            relation,
        },
    ))
}

/// Rebind records to the archive's canonical session id.
///
/// Projection can run before the session row exists, so the refs it produced
/// carry whatever id the caller had. The archive owns the canonical id; this
/// is the one place that makes every stored ref agree with it.
fn rebind_records(records: &[WorkRecord], canonical: &str) -> Vec<WorkRecord> {
    records
        .iter()
        .map(|record| {
            let mut record = record.clone();
            record.work_ref.path.session = canonical.to_string();
            record
        })
        .collect()
}

/// Store output from `sivtr run` or `sivtr pipe` in the terminal archive.
pub fn insert_terminal_capture(
    command: Option<&str>,
    output: &str,
    cwd: &Path,
    exit_code: Option<i32>,
) -> Result<String> {
    if output.trim().is_empty() {
        anyhow::bail!("cannot archive empty terminal capture");
    }

    let session_id = format!("capture-{}", uuid::Uuid::new_v4());
    let source_path = PathBuf::from(format!("{CAPTURE_SOURCE_PREFIX}{session_id}.jsonl"));
    let cwd_text = cwd.to_string_lossy().into_owned();
    let workspace_key = crate::workspace::repo_identity(cwd).unwrap_or_default();
    let entry = crate::session::SessionEntry::new("", command.unwrap_or_default(), output)
        .with_metadata(
            Some(cwd_text.clone()),
            Some(chrono::Utc::now().to_rfc3339()),
            None,
            exit_code,
        );
    let record = WorkRecord::terminal(&entry, &source_path, 0)
        .ok_or_else(|| anyhow::anyhow!("terminal capture produced no record"))?;
    let stamp = capture_stamp(output.len())?;
    let conn = super::schema::open()?;
    let usage_events = [];
    write_session(
        &conn,
        &SessionUpsert {
            provider: super::sync::TERMINAL_NAMESPACE,
            session_id: &session_id,
            source_path: &source_path,
            cwd: Some(&cwd_text),
            workspace_key: &workspace_key,
            title: command.filter(|command| !command.trim().is_empty()),
            stamp,
            fingerprint: 0,
            records: std::slice::from_ref(&record),
            usage_events: &usage_events,
        },
        SessionWrite {
            cloud_backed: false,
            clear_cursor: false,
            origin: crate::archive::SessionOrigin::Capture,
            body: None,
            attachments: &std::collections::BTreeMap::new(),
            link: None,
        },
    )?;
    Ok(session_id)
}

fn capture_stamp(size: usize) -> Result<Stamp> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before the Unix epoch")?;
    Ok((
        elapsed.as_secs(),
        elapsed.subsec_nanos(),
        u64::try_from(size).context("terminal capture is too large")?,
    ))
}

/// Rebuild one record's postings. A new row has none; an updated row replaces
/// its old postings.
fn index_record_postings(tx: &Transaction<'_>, record_id: i64, record: &WorkRecord) -> Result<()> {
    tx.execute("DELETE FROM postings WHERE record_id = ?1", [record_id])
        .context("Failed to clear record postings")?;
    let passages = crate::search::bm25::record_passages(record);
    let mut insert = tx
        .prepare_cached(
            "INSERT INTO postings (term, record_id, passage_id, kind, tf, len)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .context("Failed to prepare record postings")?;
    for (passage_id, passage) in passages.iter().enumerate() {
        for (term, tf) in &passage.tf {
            insert
                .execute(params![
                    term,
                    record_id,
                    passage_id as i64,
                    passage.kind as i64,
                    i64::from(*tf),
                    i64::from(passage.len),
                ])
                .context("Failed to insert record postings")?;
        }
    }
    Ok(())
}

/// Passage count and token total per indexed passage slot for one record.
/// Passages are keyed by their per-record id (the same key the SQLite ranker
/// aggregates), so the rolled-up averages stay identical.
fn kind_stats(record: &WorkRecord) -> HashMap<usize, (i64, i64)> {
    let mut stats: HashMap<usize, (i64, i64)> = HashMap::new();
    for (passage_id, passage) in crate::search::bm25::record_passages(record)
        .iter()
        .enumerate()
    {
        let entry = stats.entry(passage_id).or_default();
        entry.0 += 1;
        entry.1 += i64::from(passage.len);
    }
    stats
}

/// Add or subtract one record's contribution from the session rollup.
fn apply_kind_delta(
    conn: &Connection,
    session_row: i64,
    stats: &HashMap<usize, (i64, i64)>,
    direction: i64,
) -> Result<()> {
    for (kind, (passages, tokens)) in stats {
        conn.execute(
            "INSERT INTO session_kind_stats (session_row, kind, passages, tokens)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(session_row, kind) DO UPDATE SET
                 passages = passages + excluded.passages,
                 tokens = tokens + excluded.tokens",
            params![
                session_row,
                *kind as i64,
                passages * direction,
                tokens * direction
            ],
        )
        .context("Failed to update session kind stats")?;
    }
    conn.execute(
        "DELETE FROM session_kind_stats WHERE session_row = ?1 AND passages <= 0 AND tokens <= 0",
        [session_row],
    )
    .context("Failed to clear empty session kind stats")?;
    Ok(())
}

/// Project one record's part text for regex filters. `role`/`target` carry
/// the part-kind discriminators so kind bounds stay exact.
/// Percent-free text compression for the part-text projection.
pub(crate) fn compress_text(text: &str) -> Result<Vec<u8>> {
    zstd::bulk::compress(text.as_bytes(), 3).context("Failed to compress part text")
}

/// Inverse of [`compress_text`].
pub(crate) fn decompress_text(blob: &[u8]) -> Result<String> {
    let bytes = zstd::decode_all(blob).context("Failed to decompress part text")?;
    String::from_utf8(bytes).context("Part text is not valid UTF-8")
}

pub(crate) fn index_part_text(
    conn: &Connection,
    record_id: i64,
    session_row: i64,
    record: &WorkRecord,
) -> Result<()> {
    conn.execute("DELETE FROM part_text WHERE record_id = ?1", [record_id])
        .context("Failed to clear record part text")?;
    let mut insert = conn
        .prepare_cached(
            "INSERT INTO part_text (record_id, part_seq, session_row, role, target, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .context("Failed to prepare record part text")?;
    for part in &record.parts {
        let role = crate::search::role_label(part);
        let target = crate::search::target_label(part);
        insert
            .execute(params![
                record_id,
                part.seq as i64,
                session_row,
                role,
                target,
                compress_text(&part.text())?
            ])
            .context("Failed to insert record part text")?;
    }
    Ok(())
}

/// Index columns derived from a record, shared by insert and update paths.
fn record_columns(record: &WorkRecord) -> (Option<&'static str>, Option<i32>, i64) {
    let (outcome, exit_code) = record
        .status
        .as_ref()
        .map(|status| (Some(status.outcome), status.exit_code))
        .unwrap_or((None, None));
    let duration = record
        .time
        .duration_ms
        .map(|value| i64::try_from(value).unwrap_or(i64::MAX))
        .unwrap_or(0);
    (outcome.map(outcome_label), exit_code, duration)
}

/// Upsert one session's record rows: unchanged records keep their row id and
/// postings; only appended or edited records are re-encoded and re-indexed.
/// Rows whose index disappeared from the session are deleted.
fn replace_records(
    tx: &Transaction<'_>,
    session_row: i64,
    records: &[WorkRecord],
    rebuild: bool,
) -> Result<()> {
    let (ids, existing): (HashMap<i64, i64>, HashMap<i64, WorkRecord>) = if rebuild {
        tx.execute(
            "DELETE FROM record_embeddings WHERE record_id IN
                 (SELECT id FROM records WHERE session_row = ?1)",
            [session_row],
        )
        .context("Failed to clear archived embeddings")?;
        tx.execute(
            "DELETE FROM postings WHERE record_id IN
                 (SELECT id FROM records WHERE session_row = ?1)",
            [session_row],
        )
        .context("Failed to clear archived postings")?;
        tx.execute(
            "DELETE FROM part_text WHERE session_row = ?1",
            [session_row],
        )
        .context("Failed to clear archived part text")?;
        tx.execute("DELETE FROM records WHERE session_row = ?1", [session_row])
            .context("Failed to clear archived records")?;
        tx.execute(
            "DELETE FROM session_kind_stats WHERE session_row = ?1",
            [session_row],
        )
        .context("Failed to clear archived kind stats")?;
        (HashMap::new(), HashMap::new())
    } else {
        let ids: HashMap<i64, i64> = {
            let mut stmt = tx
                .prepare("SELECT idx, id FROM records WHERE session_row = ?1")
                .context("Failed to prepare archived record lookup")?;
            let rows = stmt
                .query_map([session_row], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })
                .context("Failed to read archived records")?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .context("Failed to read archived records")?
                .into_iter()
                .collect()
        };
        let existing: HashMap<i64, WorkRecord> = if ids.is_empty() {
            HashMap::new()
        } else {
            projected_session_records(tx, session_row)?
                .into_iter()
                .map(|record| (record.work_ref.index() as i64, record))
                .collect()
        };
        (ids, existing)
    };
    let mut kept = HashSet::new();
    for record in records {
        let idx = record.work_ref.index() as i64;
        kept.insert(idx);
        let (outcome, exit_code, duration) = record_columns(record);
        match ids.get(&idx) {
            Some(_) if existing.get(&idx) == Some(record) => continue,
            Some(id) => {
                if let Some(old) = existing.get(&idx) {
                    apply_kind_delta(tx, session_row, &kind_stats(old), -1)?;
                }
                tx.execute(
                    "UPDATE records SET title = ?2, started_at = ?3, ended_at = ?4,
                     outcome = ?5, exit_code = ?6, duration_ms = ?7
                     WHERE id = ?1",
                    params![
                        id,
                        record.title,
                        record.time.started_at,
                        record.time.ended_at,
                        outcome,
                        exit_code,
                        duration,
                    ],
                )
                .context("Failed to update archived record")?;
                index_record_postings(tx, *id, record)?;
                index_part_text(tx, *id, session_row, record)?;
                apply_kind_delta(tx, session_row, &kind_stats(record), 1)?;
            }
            None => {
                tx.execute(
                    "INSERT INTO records (session_row, idx, title, started_at, ended_at,
                     outcome, exit_code, duration_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        session_row,
                        idx,
                        record.title,
                        record.time.started_at,
                        record.time.ended_at,
                        outcome,
                        exit_code,
                        duration,
                    ],
                )
                .context("Failed to insert archived record")?;
                let id = tx.last_insert_rowid();
                index_record_postings(tx, id, record)?;
                index_part_text(tx, id, session_row, record)?;
                apply_kind_delta(tx, session_row, &kind_stats(record), 1)?;
            }
        }
    }
    for (idx, id) in ids {
        if !kept.contains(&idx) {
            if let Some(old) = existing.get(&idx) {
                apply_kind_delta(tx, session_row, &kind_stats(old), -1)?;
            }
            tx.execute("DELETE FROM records WHERE id = ?1", [id])
                .context("Failed to delete archived record")?;
        }
    }
    bump_search_revision(tx, session_row)?;
    Ok(())
}

/// Archive-meta key of the ranked-query cache revision for one scope. Queries
/// scoped to a repository only invalidate when that repository's archive
/// changes; unscoped queries use the global key.
pub(crate) fn search_revision_key(cwd: Option<&Path>) -> String {
    match cwd.and_then(crate::workspace::repo_identity) {
        Some(key) if !key.is_empty() => format!("search_revision:{key}"),
        _ => "search_revision".to_string(),
    }
}

fn bump_revision_key(conn: &Connection, key: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO archive_meta (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE
         SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
        [key],
    )
    .with_context(|| format!("Failed to bump the search revision {key}"))?;
    Ok(())
}

/// Drop ranked-cache rows whose revision no longer exists (removed workspace,
/// format change). Keeps the cache bounded across renamed/deleted scopes.
pub fn prune_search_cache(conn: &Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM search_cache
         WHERE revision NOT IN (
             SELECT value FROM archive_meta
             WHERE key = 'search_revision' OR key LIKE 'search_revision:%'
         )",
        [],
    )
    .context("Failed to prune the ranked query cache")?;
    Ok(())
}

/// Bump the global revision and the workspace-scoped one that cached queries
/// key on, so an ingest in one workspace does not invalidate every other.
pub(crate) fn bump_search_revision(conn: &Connection, session_row: i64) -> Result<()> {
    let workspace_key: String = conn
        .query_row(
            "SELECT workspace_key FROM sessions_native WHERE id = ?1",
            [session_row],
            |row| row.get(0),
        )
        .optional()
        .context("Failed to read the session workspace key")?
        .unwrap_or_default();
    bump_revision_key(conn, "search_revision")?;
    if !workspace_key.is_empty() {
        bump_revision_key(conn, &format!("search_revision:{workspace_key}"))?;
    }
    Ok(())
}

/// Invalidate ranked-query caches after a session's library visibility
/// changes. The overlay is not part of the postings revision, so without this
/// a cached ranking would keep serving a session the browse default now hides.
pub(crate) fn bump_search_revision_for_global_id(conn: &Connection, global_id: &str) -> Result<()> {
    let ids: Vec<i64> = {
        let mut stmt = conn
            .prepare("SELECT id FROM sessions_native WHERE global_id = ?1")
            .context("failed to prepare the library revision lookup")?;
        let rows = stmt
            .query_map([global_id], |row| row.get::<_, i64>(0))
            .context("failed to read the library revision lookup")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("failed to read a library revision row")?
    };
    if ids.is_empty() {
        bump_revision_key(conn, "search_revision")?;
    }
    for id in ids {
        bump_search_revision(conn, id)?;
    }
    Ok(())
}

fn outcome_label(outcome: WorkOutcome) -> &'static str {
    match outcome {
        WorkOutcome::Success => "success",
        WorkOutcome::Failure => "failure",
        WorkOutcome::Unknown => "unknown",
    }
}

/// Content hash of an encoded payload, used to detect unchanged records
/// without decoding them.
/// Metadata view of a record: light fields only, part text emptied.
pub fn without_parts(record: &WorkRecord) -> WorkRecord {
    let mut meta = record.clone();
    meta.parts.clear();
    meta
}

/// Apply the load mode to a decoded record. Light loads decode the full blob
/// and strip parts in memory.
fn strip_record(record: WorkRecord, mode: BlobMode) -> WorkRecord {
    if mode == BlobMode::Light {
        without_parts(&record)
    } else {
        record
    }
}

/// Earliest start and latest end across a session's records.
fn session_time_bounds(records: &[WorkRecord]) -> (Option<String>, Option<String>) {
    let mut started: Option<String> = None;
    let mut ended: Option<String> = None;
    for record in records {
        if let Some(at) = &record.time.started_at {
            let newer_start = started.as_ref().is_none_or(|current| at < current);
            if newer_start {
                started = Some(at.clone());
            }
        }
        if let Some(at) = record.time.primary_at() {
            let newer_end = ended.as_ref().is_none_or(|current| at > current.as_str());
            if newer_end {
                ended = Some(at.to_string());
            }
        }
    }
    (started, ended)
}

fn project_from_cwd(cwd: Option<&str>) -> String {
    cwd.and_then(|cwd| cwd.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next())
        .filter(|name| !name.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Look up one archived session by its source file and verify the stamp.
/// `Ok(None)` means the file is missing or stale and must be re-synced.
pub fn fresh_session_row(
    conn: &Connection,
    provider: &str,
    source_path: &Path,
    stamp: Stamp,
) -> Result<Option<ArchiveSession>> {
    let row = conn
        .query_row(
            "SELECT id, provider, session_id, source_path, mtime_secs, mtime_nanos, size
             FROM sessions_native WHERE provider = ?1 AND source_path = ?2",
            params![provider, source_path.to_string_lossy()],
            |row| {
                Ok(ArchiveSession {
                    row_id: row.get(0)?,
                    provider: row.get(1)?,
                    session_id: row.get(2)?,
                    source_path: row.get(3)?,
                    stamp: (
                        row.get::<_, i64>(4)? as u64,
                        row.get::<_, i64>(5)? as u32,
                        row.get::<_, i64>(6)? as u64,
                    ),
                })
            },
        )
        .optional()
        .context("Failed to query archived session by path")?;
    Ok(row.filter(|session| session.stamp == stamp))
}

/// Load one session's records by source file, requiring the stored stamp to
/// match the file's current stamp. `Ok(None)` when absent or stale.
pub fn load_records_by_path(
    conn: &Connection,
    provider: &str,
    source_path: &Path,
    mode: BlobMode,
) -> Result<Option<Vec<WorkRecord>>> {
    let stamp = match crate::cache::file_stamp(source_path) {
        Some(stamp) => stamp,
        // The source file is gone; the archived copy remains the authoritative
        // retained record for this deleted source.
        None => return load_records_for_deleted_source(conn, provider, source_path, mode),
    };
    let Some(session) = fresh_session_row(conn, provider, source_path, stamp)? else {
        return Ok(None);
    };
    load_records_by_row(conn, session.row_id, mode).map(Some)
}

/// Serve retained records for a source that was deleted after ingestion.
fn load_records_for_deleted_source(
    conn: &Connection,
    provider: &str,
    source_path: &Path,
    mode: BlobMode,
) -> Result<Option<Vec<WorkRecord>>> {
    let row: Option<i64> = conn
        .query_row(
            "SELECT id FROM sessions_native WHERE provider = ?1 AND source_path = ?2",
            params![provider, source_path.to_string_lossy()],
            |row| row.get(0),
        )
        .optional()
        .context("Failed to query archived session by path")?;
    match row {
        Some(row) => load_records_by_row(conn, row, mode).map(Some),
        None => Ok(None),
    }
}

/// Per-session record groups plus the rows that failed to decode.
pub type BatchedRecords = (Vec<(i64, Vec<WorkRecord>)>, Vec<i64>);

/// Load many sessions' records in one pass. Returns the records and the rows
/// whose blobs failed to decode, so callers can skip whole sessions without
/// issuing one query (and one statement prepare) per session.
pub fn load_records_batch(
    conn: &Connection,
    session_rows: &[i64],
    mode: BlobMode,
) -> Result<BatchedRecords> {
    let mut per_row: HashMap<i64, Vec<WorkRecord>> = HashMap::new();
    let mut failed = Vec::new();
    for session_row in session_rows {
        match events_records(conn, *session_row) {
            Ok(records) => {
                per_row.insert(
                    *session_row,
                    records
                        .into_iter()
                        .map(|record| strip_record(record, mode))
                        .collect(),
                );
            }
            Err(_) => failed.push(*session_row),
        }
    }
    Ok((per_row.into_iter().collect(), failed))
}

type ProjectionMeta = (
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    String,
);

fn projected_session_records(conn: &Connection, session_row: i64) -> Result<Vec<WorkRecord>> {
    let meta: Option<ProjectionMeta> = conn
        .query_row(
            "SELECT provider, session_id, global_id, cwd, title, source_path
             FROM sessions_native WHERE id = ?1",
            [session_row],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()
        .context("Failed to read session identity for the event load")?;
    let Some((provider, native_id, global_id, cwd, title, source_path)) = meta else {
        anyhow::bail!("archived session row {session_row} has no identity");
    };
    let body = super::session_log::replay(conn, session_row)?;
    let mut records = match body {
        // Capture truth is already the projection; hand it over instead of
        // cloning every record.
        crate::session::SessionBody::Captured { records } => records,
        body => {
            let mut document = crate::session::Session::new(
                crate::session::SessionId::new(global_id.clone())?,
                &provider,
                body,
            );
            document.cwd = cwd;
            document.title = title;
            document.source_path = Some(source_path);
            let mut projected = crate::session::project(&document)?;
            // Selectors accept the provider's own id, so event-projected
            // records keep it on the session metadata.
            for record in &mut projected {
                record.session.canonical_id = native_id.clone();
            }
            projected
        }
    };
    // The row's canonical id is authoritative, not whatever id projection
    // happened to hash. Older archives stored refs under a truncated id, so
    // rebinding here keeps reads consistent without a migration.
    for record in &mut records {
        record.work_ref.path.session = global_id.clone();
    }
    Ok(records)
}
/// Load one session's records by archive row.
fn events_records(conn: &Connection, session_row: i64) -> Result<Vec<WorkRecord>> {
    let projected = projected_session_records(conn, session_row)?;
    let expected: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM records WHERE session_row = ?1",
            [session_row],
            |row| row.get(0),
        )
        .context("Failed to count the session records")?;
    if i64::try_from(projected.len()).unwrap_or(i64::MAX) != expected {
        anyhow::bail!(
            "session row {session_row} projection produced {} records but the archive holds {expected}; run `sivtr sync` to rebuild it",
            projected.len()
        );
    }
    Ok(projected)
}

pub fn load_records_by_row(
    conn: &Connection,
    session_row: i64,
    mode: BlobMode,
) -> Result<Vec<WorkRecord>> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the record load snapshot")?;
    let records = load_records_by_row_inner(&tx, session_row, mode);
    tx.commit()
        .context("Failed to close the record load snapshot")?;
    records
}

fn load_records_by_row_inner(
    conn: &Connection,
    session_row: i64,
    mode: BlobMode,
) -> Result<Vec<WorkRecord>> {
    Ok(events_records(conn, session_row)?
        .into_iter()
        .map(|record| strip_record(record, mode))
        .collect())
}

/// Load one page of a captured session without decoding the rest.
///
/// Event bodies have no stored turn boundaries, so paging them still replays
/// the whole event log; captured bodies are stored record-by-record and can
/// answer a page from SQL. Returns `None` when the session is not captured.
pub fn load_captured_records_page(
    conn: &Connection,
    session_row: i64,
    offset: usize,
    limit: usize,
    mode: BlobMode,
) -> Result<Option<Vec<WorkRecord>>> {
    // One snapshot for the kind, identity, and page reads: a concurrent body
    // replacement must not turn a captured page into an empty result.
    static SAVEPOINT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let savepoint = format!(
        "sivtr_captured_page_{}",
        SAVEPOINT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    conn.execute_batch(&format!("SAVEPOINT {savepoint}"))
        .context("failed to open the captured page snapshot")?;
    let result = (|| {
        let kind: Option<String> = conn
            .query_row(
                "SELECT body_kind FROM sessions_native WHERE id = ?1",
                [session_row],
                |row| row.get(0),
            )
            .optional()
            .context("failed to read the session body kind")?;
        if kind.as_deref() != Some("captured") {
            return Ok(None);
        }
        let global: String = conn
            .query_row(
                "SELECT global_id FROM sessions_native WHERE id = ?1",
                [session_row],
                |row| row.get(0),
            )
            .context("failed to read the session identity")?;
        let offset = i64::try_from(offset).context("record offset exceeds SQLite range")?;
        let limit = i64::try_from(limit).context("record limit exceeds SQLite range")?;
        let mut stmt = conn
            .prepare(
                "SELECT payload FROM session_captured_records
             WHERE session_row = ?1 ORDER BY seq ASC LIMIT ?2 OFFSET ?3",
            )
            .context("failed to prepare the captured record page")?;
        let rows = stmt
            .query_map(params![session_row, limit, offset], |row| {
                row.get::<_, Vec<u8>>(0)
            })
            .context("failed to read the captured record page")?;
        let mut records = Vec::new();
        for payload in rows {
            let payload = payload.context("failed to read a captured record")?;
            let mut record: WorkRecord =
                serde_json::from_slice(&payload).context("failed to decode a captured record")?;
            record.work_ref.path.session = global.clone();
            records.push(strip_record(record, mode));
        }
        Ok(Some(records))
    })();
    conn.execute_batch(&format!("RELEASE {savepoint}"))
        .context("failed to close the captured page snapshot")?;
    result
}

/// A session row listed for query loading: identity plus its records loaded
/// on demand.
#[derive(Debug, Clone)]
pub struct ListedSession {
    pub row_id: i64,
    pub provider: String,
    pub source_path: String,
}

/// List archived sessions for the given namespaces, workspace-filtered.
///
/// The filter mirrors the shared [`crate::agents::filter_sessions_by_workspace`]
/// policy: scoped listings require an exact cwd match or a matching repository.
/// Unbound sessions appear only in unfiltered listings. A session inside a git
/// checkout matches any browsing directory of the same repository (workspace key
/// from the shared git dir, precomputed at sync time so the query stays an index scan).
///
/// `recent_per_namespace` truncates each namespace to its most recently
/// modified sessions, matching the live listing order.
pub fn list_workspace_sessions(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    recent_per_namespace: Option<usize>,
) -> Result<Vec<ListedSession>> {
    list_workspace_sessions_with_visibility(
        conn,
        namespaces,
        cwd,
        recent_per_namespace,
        LibraryVisibility::Active,
    )
}

/// [`list_workspace_sessions`] with an explicit library visibility. Exact-ref
/// resolution passes [`LibraryVisibility::All`] so an archived or trashed
/// session stays addressable by its ref.
pub(crate) fn list_workspace_sessions_with_visibility(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    recent_per_namespace: Option<usize>,
    visibility: LibraryVisibility,
) -> Result<Vec<ListedSession>> {
    let browsing_key = cwd
        .and_then(crate::workspace::repo_identity)
        .unwrap_or_default();
    let cwd_norm = cwd
        .map(crate::agents::normalize_path_for_match)
        .unwrap_or_default();

    let mut listed = Vec::new();
    let visibility = library_visibility_sql(conn, "sessions_native", visibility)?;
    for namespace in namespaces {
        let limit = recent_per_namespace.map(|limit| limit as i64).unwrap_or(-1);
        let no_filter = cwd.is_none() as i64;
        let mut stmt = conn.prepare(&format!(
            "SELECT id, source_path FROM sessions_native
             WHERE provider = ?1
               AND (?4 = 1
                    OR cwd_norm = ?2
                    OR (?3 != '' AND workspace_key = ?3))
               {visibility}
             ORDER BY mtime_secs DESC, mtime_nanos DESC, id DESC
             LIMIT ?5",
        ))?;
        let rows: Vec<(i64, String)> = stmt
            .query_map(
                params![namespace, cwd_norm, browsing_key, no_filter, limit],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )?
            .collect::<std::result::Result<_, _>>()?;
        listed.extend(rows.into_iter().map(|(row_id, source_path)| ListedSession {
            row_id,
            provider: (*namespace).to_string(),
            source_path,
        }));
    }
    Ok(listed)
}

/// Newest records across namespaces, limited in SQL before bodies are
/// decoded. Used by browse/`--latest` queries that need only the head of the
/// recency order. Metadata bounds are applied here so they narrow the window
/// instead of filtering a fully decoded corpus afterwards.
pub fn list_recent_records(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    window: &crate::search::RecordWindow,
    mode: BlobMode,
) -> Result<(Vec<WorkRecord>, Vec<i64>)> {
    list_recent_records_with_visibility(
        conn,
        namespaces,
        cwd,
        window,
        mode,
        LibraryVisibility::Active,
    )
}

/// [`list_recent_records`] with an explicit library visibility. Exact-ref
/// resolution passes [`LibraryVisibility::All`] so the newest window still
/// reaches an archived target.
pub(crate) fn list_recent_records_with_visibility(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    window: &crate::search::RecordWindow,
    mode: BlobMode,
    visibility: LibraryVisibility,
) -> Result<(Vec<WorkRecord>, Vec<i64>)> {
    // One snapshot: metadata pages and their blobs cannot come from different
    // commits while a sync writer runs in WAL mode.
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the newest record window")?;
    let result = list_recent_records_snapshot(&tx, namespaces, cwd, window, mode, visibility)?;
    tx.commit()
        .context("Failed to finish the newest record window")?;
    Ok(result)
}

fn list_recent_records_snapshot(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    window: &crate::search::RecordWindow,
    mode: BlobMode,
    visibility: LibraryVisibility,
) -> Result<(Vec<WorkRecord>, Vec<i64>)> {
    if namespaces.is_empty() || window.limit == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let placeholders = (0..namespaces.len())
        .map(|offset| format!("?{}", offset + 4))
        .collect::<Vec<_>>()
        .join(",");
    let status_param = namespaces.len() + 4;
    let exit_param = status_param + 1;
    let min_param = status_param + 2;
    let max_param = status_param + 3;
    let limit_param = status_param + 4;
    let offset_param = status_param + 5;
    let browsing_key = cwd
        .and_then(crate::workspace::repo_identity)
        .unwrap_or_default();
    let cwd_norm = cwd
        .map(crate::agents::normalize_path_for_match)
        .unwrap_or_default();
    // Order by the record's own timestamp, exactly like WorkTime::primary_at.
    // Ties use the canonical id (or archive key when none) and the
    // textual index, matching ref-string order; the row id keeps paging
    // deterministic.
    let metadata_statement = format!(
        "SELECT r.session_row, r.idx FROM records r JOIN sessions_native s ON s.id = r.session_row
         WHERE s.provider IN ({placeholders})
           AND (?1 = 1 OR s.cwd_norm = ?2 OR (?3 != '' AND s.workspace_key = ?3))
           AND (?{status_param} IS NULL OR r.outcome = ?{status_param})
           AND (?{exit_param} IS NULL OR r.exit_code = ?{exit_param})
           AND (?{min_param} IS NULL OR r.duration_ms >= ?{min_param})
           AND (?{max_param} IS NULL OR r.duration_ms <= ?{max_param})
           {}
         ORDER BY COALESCE(r.ended_at, r.started_at) DESC,
                  s.provider ASC,
                  s.session_id ASC,
                  CAST(r.idx AS TEXT) ASC,
                  r.id ASC
         LIMIT ?{limit_param} OFFSET ?{offset_param}",
        library_visibility_sql(conn, "s", visibility)?
    );
    let mut metadata = conn
        .prepare(&metadata_statement)
        .with_context(|| "Failed to prepare the newest record window")?;
    let mut page_values: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(cwd.is_none() as i64),
        rusqlite::types::Value::Text(cwd_norm),
        rusqlite::types::Value::Text(browsing_key),
    ];
    page_values.extend(
        namespaces
            .iter()
            .map(|namespace| rusqlite::types::Value::Text((*namespace).to_string())),
    );
    page_values.push(match window.status {
        Some(status) => rusqlite::types::Value::Text(outcome_label(status).to_string()),
        None => rusqlite::types::Value::Null,
    });
    page_values.push(
        window
            .exit_code
            .map_or(rusqlite::types::Value::Null, |code| {
                rusqlite::types::Value::Integer(code.into())
            }),
    );
    page_values.push(
        window
            .min_duration_ms
            .map_or(rusqlite::types::Value::Null, |value| {
                rusqlite::types::Value::Integer(i64::try_from(value).unwrap_or(i64::MAX))
            }),
    );
    page_values.push(
        window
            .max_duration_ms
            .map_or(rusqlite::types::Value::Null, |value| {
                rusqlite::types::Value::Integer(i64::try_from(value).unwrap_or(i64::MAX))
            }),
    );

    const PAGE: usize = 256;
    let mut records: Vec<(i64, String, WorkRecord)> = Vec::new();
    let mut failed = HashSet::new();
    let mut offset = 0_i64;
    loop {
        let mut values = page_values.clone();
        values.push(rusqlite::types::Value::Integer(PAGE as i64));
        values.push(rusqlite::types::Value::Integer(offset));
        let candidates: Vec<(i64, i64)> = metadata
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .context("Failed to read the newest record window")?
            .collect::<std::result::Result<_, _>>()
            .context("Failed to read the newest record window")?;
        if candidates.is_empty() {
            break;
        }
        offset += candidates.len() as i64;

        let mut projected: HashMap<i64, HashMap<i64, WorkRecord>> = HashMap::new();
        for (session_row, _) in &candidates {
            if projected.contains_key(session_row) || failed.contains(session_row) {
                continue;
            }
            match events_records(conn, *session_row) {
                Ok(records) => {
                    projected.insert(
                        *session_row,
                        records
                            .into_iter()
                            .map(|record| (record.work_ref.index() as i64, record))
                            .collect(),
                    );
                }
                Err(_) => {
                    failed.insert(*session_row);
                }
            }
        }

        for (session_row, idx) in &candidates {
            if failed.contains(session_row) {
                continue;
            }
            let Some(record) = projected
                .get(session_row)
                .and_then(|records| records.get(idx))
                .cloned()
            else {
                failed.insert(*session_row);
                records.retain(|(row, _, _)| row != session_row);
                continue;
            };
            let record = strip_record(record, mode);
            let identity = record_identity(&record);
            if let Some(position) = records
                .iter()
                .position(|(_, existing, _)| *existing == identity)
            {
                // Several copies of one logical record can exist; keep the
                // richest one, like dedup_records does after a full load.
                if record_is_richer(&record, &records[position].2) {
                    records[position] = (*session_row, identity, record);
                }
                continue;
            }
            records.push((*session_row, identity, record));
            if records.len() >= window.limit {
                return Ok((
                    records.into_iter().map(|(_, _, record)| record).collect(),
                    failed.into_iter().collect(),
                ));
            }
        }
        if candidates.len() < PAGE {
            break;
        }
    }
    Ok((
        records.into_iter().map(|(_, _, record)| record).collect(),
        failed.into_iter().collect(),
    ))
}

/// Compare two copies of one logical record: more parts, then more text.
fn record_is_richer(candidate: &WorkRecord, existing: &WorkRecord) -> bool {
    candidate
        .parts
        .len()
        .cmp(&existing.parts.len())
        .then_with(|| {
            candidate
                .combined_text()
                .len()
                .cmp(&existing.combined_text().len())
        })
        .is_gt()
}

/// Session ids that match an exact id or canonical id, then a unique-prefix
/// lookup. Unlike [`resolve_session_id`] this never treats a prefix collision
/// as fatal: callers can fall back to the full selector path.
pub fn session_ids_matching(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Vec<String>> {
    session_ids_matching_in_workspace(conn, provider, session_id, None)
}

/// [`session_ids_matching`] restricted to one workspace, so duplicate
/// canonical ids across workspaces resolve to the local session.
pub fn session_ids_matching_in_workspace(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    cwd: Option<&Path>,
) -> Result<Vec<String>> {
    let (browsing_key, cwd_norm) = match cwd {
        Some(cwd) => (
            crate::workspace::repo_identity(cwd).unwrap_or_default(),
            crate::agents::normalize_path_for_match(cwd),
        ),
        None => (String::new(), String::new()),
    };
    let mut stmt = conn
        .prepare(
            "SELECT session_id FROM sessions_native
             WHERE provider = ?1
               AND session_id = ?2
               AND (?3 = 1 OR cwd_norm = ?4 OR (?5 != '' AND workspace_key = ?5))
             ORDER BY session_id LIMIT 64",
        )
        .context("Failed to prepare the exact session lookup")?;
    let exact: Vec<String> = stmt
        .query_map(
            params![
                provider,
                session_id,
                cwd.is_none() as i64,
                cwd_norm,
                browsing_key
            ],
            |row| row.get(0),
        )
        .context("Failed to read the exact session lookup")?
        .collect::<std::result::Result<_, _>>()
        .context("Failed to read the exact session lookup")?;
    if !exact.is_empty() {
        return Ok(exact);
    }
    let mut stmt = conn
        .prepare(
            "SELECT session_id FROM sessions_native
             WHERE provider = ?1
               AND session_id LIKE ?2 || '%'
               AND (?3 = 1 OR cwd_norm = ?4 OR (?5 != '' AND workspace_key = ?5))
             ORDER BY session_id LIMIT 64",
        )
        .context("Failed to prepare the session prefix lookup")?;
    let rows = stmt
        .query_map(
            params![
                provider,
                session_id,
                cwd.is_none() as i64,
                cwd_norm,
                browsing_key
            ],
            |row| row.get(0),
        )
        .context("Failed to read the session prefix lookup")?
        .collect::<std::result::Result<_, _>>()
        .context("Failed to read the session prefix lookup")?;
    Ok(rows)
}

/// Resolve display refs to archive record ids in one pass (sessions + records
/// maps), so embedding writes can carry the foreign key.
pub fn record_ids_for_refs(conn: &Connection, refs: &[String]) -> Result<HashMap<String, i64>> {
    let mut by_global = HashMap::new();
    {
        // The stored canonical id is authoritative: re-deriving it from the
        // provider's (mutable) id breaks after an export re-points the link.
        let mut stmt = conn
            .prepare("SELECT id, global_id FROM sessions_native")
            .context("Failed to read sessions for ref resolution")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .context("Failed to read sessions for ref resolution")?;
        for row in rows {
            let (id, global) = row.context("Failed to read sessions for ref resolution")?;
            by_global.insert(global, id);
        }
    }
    let records: HashMap<(i64, i64), i64> = {
        let mut stmt = conn
            .prepare("SELECT id, session_row, idx FROM records")
            .context("Failed to read records for ref resolution")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .context("Failed to read records for ref resolution")?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("Failed to read records for ref resolution")?
            .into_iter()
            .map(|(id, session_row, idx)| ((session_row, idx), id))
            .collect()
    };
    let mut ids = HashMap::new();
    for reference in refs {
        let Ok(parsed) = reference.parse::<crate::record::WorkRef>() else {
            continue;
        };
        let session = parsed.path.session().to_string();
        let idx = parsed.path.index() as i64;
        let session_row = by_global.get(&session);
        let Some(session_row) = session_row else {
            continue;
        };
        if let Some(record_id) = records.get(&(*session_row, idx)) {
            ids.insert(reference.clone(), *record_id);
        }
    }
    Ok(ids)
}

/// Provider/source identity for skipped rows in a bounded window.
pub fn session_identity_for_rows(
    conn: &Connection,
    rows: &[i64],
) -> Result<Vec<(i64, String, String)>> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = (0..rows.len())
        .map(|offset| format!("?{}", offset + 1))
        .collect::<Vec<_>>()
        .join(",");
    let statement = format!(
        "SELECT id, provider, source_path FROM sessions_native WHERE id IN ({placeholders})"
    );
    let mut stmt = conn
        .prepare(&statement)
        .context("Failed to prepare the skipped session lookup")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(rows.iter()), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .context("Failed to read the skipped session lookup")?
        .collect::<std::result::Result<_, _>>()
        .context("Failed to read the skipped session lookup")?;
    Ok(rows)
}

/// Every archived session of one provider, as the sync engine sees it:
/// source path plus the stamp recorded at last sync.
pub fn provider_stamps(
    conn: &Connection,
    provider: &str,
) -> Result<std::collections::HashMap<String, Stamp>> {
    let mut stmt = conn.prepare(
        "SELECT source_path, mtime_secs, mtime_nanos, size FROM sessions_native WHERE provider = ?1",
    )?;
    let rows = stmt
        .query_map([provider], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (
                    row.get::<_, i64>(1)? as u64,
                    row.get::<_, i64>(2)? as u32,
                    row.get::<_, i64>(3)? as u64,
                ),
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().collect())
}

/// Archived file-set fingerprints of one provider, keyed by source path.
pub fn provider_fingerprints(
    conn: &Connection,
    provider: &str,
) -> Result<std::collections::HashMap<String, u64>> {
    let mut stmt = conn.prepare(
        "SELECT source_path, files_fingerprint FROM sessions_native WHERE provider = ?1",
    )?;
    let rows = stmt
        .query_map([provider], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as u64))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().collect())
}

/// Session metadata for listings and API responses.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionMeta {
    pub provider: String,
    pub session_id: String,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub record_count: i64,
    pub project: String,
    pub starred: bool,
}

/// Per-provider archive totals.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ProviderCount {
    pub provider: String,
    pub sessions: i64,
    pub records: i64,
}

#[derive(Debug, Clone)]
pub struct SessionRow {
    pub row_id: i64,
    pub provider: String,
    pub session_id: String,
    pub global_id: String,
    pub source_path: String,
    pub cwd: Option<String>,
    pub workspace_key: String,
    pub title: Option<String>,
    pub project: String,
    pub starred: bool,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub record_count: i64,
    pub mtime_secs: i64,
    pub mtime_nanos: i64,
    pub size: i64,
    pub files_fingerprint: i64,
    pub content_revision: i64,
    pub cloud_backed: bool,
    pub parent_session_id: Option<String>,
    pub relation: Option<String>,
}

const SESSION_ROW_COLUMNS: &str =
    "id, provider, session_id, global_id, source_path, cwd, workspace_key,
    title, project, starred, started_at, ended_at, record_count, mtime_secs, mtime_nanos,
    size, files_fingerprint, content_revision, cloud_backed, parent_global_id, relation";

fn session_row_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRow> {
    Ok(SessionRow {
        row_id: row.get(0)?,
        provider: row.get(1)?,
        session_id: row.get(2)?,
        global_id: row.get(3)?,
        source_path: row.get(4)?,
        cwd: row.get(5)?,
        workspace_key: row.get(6)?,
        title: row.get(7)?,
        project: row.get(8)?,
        starred: row.get::<_, i64>(9)? != 0,
        started_at: row.get(10)?,
        ended_at: row.get(11)?,
        record_count: row.get(12)?,
        mtime_secs: row.get(13)?,
        mtime_nanos: row.get(14)?,
        size: row.get(15)?,
        files_fingerprint: row.get(16)?,
        content_revision: row.get(17)?,
        cloud_backed: row.get::<_, i64>(18)? != 0,
        parent_session_id: row.get(19)?,
        relation: row.get(20)?,
    })
}

pub fn list_session_rows(
    conn: &Connection,
    provider: Option<&str>,
    session_id: Option<&str>,
    starred: Option<bool>,
) -> Result<Vec<SessionRow>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {SESSION_ROW_COLUMNS}
             FROM sessions_native
             WHERE (?1 IS NULL OR provider = ?1)
               AND (?2 IS NULL OR session_id = ?2)
               AND (?3 IS NULL OR starred = ?3)
             ORDER BY COALESCE(ended_at, started_at, synced_at) DESC, id DESC"
        ))
        .context("Failed to prepare archived session listing")?;
    let rows = stmt
        .query_map(
            params![provider, session_id, starred.map(i64::from)],
            session_row_from,
        )
        .context("Failed to query archived sessions")?
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Failed to read archived session row")?;
    Ok(rows)
}

/// Library overlay state for one session. `Active` is the absence of an
/// overlay row; only archived/trashed sessions are stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryState {
    #[default]
    Active,
    Archived,
    Trashed,
}

impl LibraryState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
            Self::Trashed => "trashed",
        }
    }
}

/// Which library states a listing returns. `Active` mirrors the default
/// browse view; `All` includes archived and trashed rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryVisibility {
    #[default]
    Active,
    Archived,
    Trashed,
    All,
}

impl LibraryVisibility {
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "active" => Ok(Self::Active),
            "archived" => Ok(Self::Archived),
            "trashed" => Ok(Self::Trashed),
            "all" => Ok(Self::All),
            other => anyhow::bail!(
                "unknown library state `{other}`; use active, archived, trashed, or all"
            ),
        }
    }
}

/// Table owned by the studio library module. Archive queries only read it;
/// the module creates it on demand.
const LIBRARY_STATE_TABLE: &str = "studio_library_state";

fn table_exists(conn: &Connection, name: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1
         )",
        [name],
        |row| row.get(0),
    )
    .with_context(|| format!("Failed to inspect the `{name}` table"))
}

/// SQL fragment restricting a session query to the requested library
/// visibility. `alias` names the `sessions_native` reference in the query.
/// The library state table is created lazily, so an archive that never used
/// the studio has no overlay and every row is active.
pub fn library_visibility_sql(
    conn: &Connection,
    alias: &str,
    visibility: LibraryVisibility,
) -> Result<String> {
    anyhow::ensure!(
        !alias.is_empty()
            && alias
                .chars()
                .all(|value| value.is_ascii_alphanumeric() || value == '_'),
        "invalid session table alias"
    );
    if !table_exists(conn, LIBRARY_STATE_TABLE)? {
        return Ok(match visibility {
            LibraryVisibility::Active | LibraryVisibility::All => String::new(),
            LibraryVisibility::Archived | LibraryVisibility::Trashed => " AND 1 = 0".to_string(),
        });
    }
    Ok(match visibility {
        LibraryVisibility::Active => format!(
            " AND NOT EXISTS (SELECT 1 FROM {LIBRARY_STATE_TABLE} l
                              WHERE l.session_id = {alias}.global_id)"
        ),
        LibraryVisibility::Archived => format!(
            " AND EXISTS (SELECT 1 FROM {LIBRARY_STATE_TABLE} l
                          WHERE l.session_id = {alias}.global_id AND l.state = 'archived')"
        ),
        LibraryVisibility::Trashed => format!(
            " AND EXISTS (SELECT 1 FROM {LIBRARY_STATE_TABLE} l
                          WHERE l.session_id = {alias}.global_id AND l.state = 'trashed')"
        ),
        LibraryVisibility::All => String::new(),
    })
}

/// Canonical ids of sessions the library hides from the default browse view.
/// Retention callers use this so an archived or trashed session is not
/// silently pruned as if it were active.
pub fn library_hidden_ids(conn: &Connection) -> Result<HashSet<String>> {
    if !table_exists(conn, LIBRARY_STATE_TABLE)? {
        return Ok(HashSet::new());
    }
    let mut stmt = conn
        .prepare(&format!(
            "SELECT session_id FROM {LIBRARY_STATE_TABLE} WHERE state IN ('archived', 'trashed')"
        ))
        .context("failed to prepare the hidden library session lookup")?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .context("failed to read hidden library sessions")?;
    rows.collect::<std::result::Result<HashSet<_>, _>>()
        .context("failed to read a hidden library session")
}

fn session_list_where(conn: &Connection, filter: &SessionListQuery<'_>) -> Result<String> {
    let visibility = library_visibility_sql(conn, "sessions_native", filter.visibility)?;
    Ok(format!(
        "WHERE (?1 IS NULL OR sivtr_lower(provider) = sivtr_lower(?1))
           AND (?2 IS NULL OR workspace_key = ?2
                OR (?3 IS NOT NULL AND cwd = ?3))
           AND (?4 IS NULL OR sivtr_lower(project) = sivtr_lower(?4))
           AND (?5 IS NULL
                OR instr(sivtr_lower(provider), ?5) > 0
                OR instr(sivtr_lower(session_id), ?5) > 0
                OR instr(sivtr_lower(IFNULL(title, '')), ?5) > 0
                OR instr(sivtr_lower(project), ?5) > 0
                OR instr(sivtr_lower(IFNULL(cwd, '')), ?5) > 0)
           AND (?6 IS NULL OR starred = ?6)
           AND (?7 IS NULL
                OR EXISTS (SELECT 1 FROM session_tags t
                           WHERE t.provider = sessions_native.provider
                             AND t.session_id = sessions_native.session_id
                             AND sivtr_lower(t.tag) = sivtr_lower(?7)))
           AND (?8 IS NULL
                OR julianday(COALESCE(ended_at, started_at)) >= julianday(?8))
           {visibility}"
    ))
}

/// Filters applied inside SQLite so a bounded session listing does not load
/// every row into the caller first.
#[derive(Debug, Clone, Default)]
pub struct SessionListQuery<'a> {
    pub provider: Option<&'a str>,
    pub workspace_key: Option<&'a str>,
    pub workspace_path: Option<&'a str>,
    pub project: Option<&'a str>,
    /// Already lowercased; matched with `instr()` so `%` and `_` are literal.
    pub query: Option<&'a str>,
    pub starred: Option<bool>,
    /// Tag filter, matched case-insensitively.
    pub tag: Option<&'a str>,
    /// UTC `YYYY-MM-DD HH:MM:SS.mmm`, compared against the normalized row time.
    pub since: Option<&'a str>,
    /// Defaults to active sessions; archived/trashed rows need an explicit
    /// library view.
    pub visibility: LibraryVisibility,
    pub limit: usize,
}

pub fn list_session_rows_matching(
    conn: &Connection,
    filter: &SessionListQuery<'_>,
) -> Result<Vec<SessionRow>> {
    let limit = i64::try_from(filter.limit).context("session list limit is too large")?;
    let where_sql = session_list_where(conn, filter)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {SESSION_ROW_COLUMNS}
             FROM sessions_native
             {where_sql}
             ORDER BY COALESCE(ended_at, started_at, synced_at) DESC, id DESC
             LIMIT ?9"
        ))
        .context("Failed to prepare filtered session listing")?;
    let rows = stmt
        .query_map(
            params![
                filter.provider,
                filter.workspace_key,
                filter.workspace_path,
                filter.project,
                filter.query,
                filter.starred.map(i64::from),
                filter.tag,
                filter.since,
                limit,
            ],
            session_row_from,
        )
        .context("Failed to query filtered sessions")?
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Failed to read filtered session row")?;
    Ok(rows)
}

/// Count sessions matching the same filters as [`list_session_rows_matching`]
/// without materializing them.
pub fn count_session_rows_matching(
    conn: &Connection,
    filter: &SessionListQuery<'_>,
) -> Result<usize> {
    let where_sql = session_list_where(conn, filter)?;
    let total: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM sessions_native {where_sql}"),
            params![
                filter.provider,
                filter.workspace_key,
                filter.workspace_path,
                filter.project,
                filter.query,
                filter.starred.map(i64::from),
                filter.tag,
                filter.since,
            ],
            |row| row.get(0),
        )
        .context("Failed to count filtered sessions")?;
    usize::try_from(total).context("filtered session count is out of range")
}

pub fn session_row_by_key(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<SessionRow>> {
    conn.query_row(
        &format!(
            "SELECT {SESSION_ROW_COLUMNS} FROM sessions_native WHERE provider = ?1 AND session_id = ?2"
        ),
        params![provider, session_id],
        session_row_from,
    )
    .optional()
    .context("Failed to read archived session row")
}

/// One session row by its canonical (archive-owned) id.
pub fn session_row_by_global_id(conn: &Connection, global_id: &str) -> Result<Option<SessionRow>> {
    conn.query_row(
        &format!("SELECT {SESSION_ROW_COLUMNS} FROM sessions_native WHERE global_id = ?1"),
        [global_id],
        session_row_from,
    )
    .optional()
    .context("Failed to read archived session row by canonical id")
}

/// One archive row removed locally while its encrypted cloud copy stays in
/// the catalog. Native source files are never touched.
#[derive(Debug, Clone, serde::Serialize)]
pub struct OffloadedSession {
    pub provider: String,
    pub session_id: String,
    pub source_path: String,
    pub title: Option<String>,
    pub size_bytes: i64,
    pub offloaded_at: String,
}

const OFFLOADED_COLUMNS: &str =
    "provider, session_id, source_path, title, size_bytes, offloaded_at";

fn offloaded_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<OffloadedSession> {
    Ok(OffloadedSession {
        provider: row.get(0)?,
        session_id: row.get(1)?,
        source_path: row.get(2)?,
        title: row.get(3)?,
        size_bytes: row.get(4)?,
        offloaded_at: row.get(5)?,
    })
}

pub fn list_offloaded(conn: &Connection) -> Result<Vec<OffloadedSession>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {OFFLOADED_COLUMNS} FROM offloaded_sessions ORDER BY offloaded_at DESC"
        ))
        .context("Failed to prepare offloaded session listing")?;
    let rows = stmt
        .query_map([], offloaded_from)
        .context("Failed to query offloaded sessions")?
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Failed to read offloaded session row")?;
    Ok(rows)
}

pub fn offloaded_keys(
    conn: &Connection,
    provider: Option<&str>,
) -> Result<HashSet<(String, String)>> {
    let mut stmt = conn
        .prepare(
            "SELECT provider, session_id FROM offloaded_sessions
             WHERE (?1 IS NULL OR provider = ?1)",
        )
        .context("Failed to prepare offloaded session keys")?;
    let rows = stmt
        .query_map(params![provider], |row| Ok((row.get(0)?, row.get(1)?)))
        .context("Failed to query offloaded session keys")?
        .collect::<std::result::Result<HashSet<_>, _>>()
        .context("Failed to read offloaded session key")?;
    Ok(rows)
}

pub fn offloaded_source_paths(
    conn: &Connection,
    provider: Option<&str>,
) -> Result<HashSet<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT source_path FROM offloaded_sessions
             WHERE (?1 IS NULL OR provider = ?1) AND source_path != ''",
        )
        .context("Failed to prepare offloaded source paths")?;
    let rows = stmt
        .query_map(params![provider], |row| row.get(0))
        .context("Failed to query offloaded source paths")?
        .collect::<std::result::Result<HashSet<_>, _>>()
        .context("Failed to read offloaded source path")?;
    Ok(rows)
}

pub fn is_offloaded(conn: &Connection, provider: &str, session_id: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM offloaded_sessions WHERE provider = ?1 AND session_id = ?2
         )",
        params![provider, session_id],
        |row| row.get(0),
    )
    .context("Failed to check offloaded session")
}

pub fn offloaded_session(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<OffloadedSession>> {
    conn.query_row(
        &format!(
            "SELECT {OFFLOADED_COLUMNS} FROM offloaded_sessions
             WHERE provider = ?1 AND session_id = ?2"
        ),
        params![provider, session_id],
        offloaded_from,
    )
    .optional()
    .context("Failed to read the offloaded session tombstone")
}

/// Remove one archive row and remember why it must not be re-imported.
/// The row must already be marked cloud-backed; the native source file stays
/// in place and is excluded by the tombstone on later scans. Repeating an
/// offload that already committed returns the existing tombstone.
pub fn offload_session(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<OffloadedSession> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to begin the offload transaction")?;
    let Some(row) = session_row_by_key(&tx, provider, session_id)? else {
        if let Some(existing) = offloaded_session(&tx, provider, session_id)? {
            return Ok(existing);
        }
        anyhow::bail!("session {provider}/{session_id} is not in the local archive");
    };
    anyhow::ensure!(
        row.cloud_backed,
        "session {provider}/{session_id} has no verified cloud copy; run `sivtr sync now` first"
    );
    tx.execute(
        "INSERT OR REPLACE INTO offloaded_sessions
         (provider, session_id, source_path, title, size_bytes)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            row.provider,
            row.session_id,
            row.source_path,
            row.title,
            row.size,
        ],
    )
    .context("Failed to record the offloaded session tombstone")?;
    remove_session_embeddings(&tx, row.row_id)?;
    bump_search_revision(&tx, row.row_id)?;
    tx.execute("DELETE FROM sessions WHERE id = ?1", [row.row_id])
        .context("Failed to remove the local archive session")?;
    tx.commit()
        .context("Failed to commit the session offload")?;
    offloaded_session(conn, provider, session_id)?
        .context("Failed to read the offloaded session tombstone")
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ArchiveHealth {
    pub sessions: usize,
    pub zero_record_sessions: usize,
    pub record_count_mismatches: usize,
    pub stale_cursors: usize,
    pub orphan_embeddings: usize,
    pub ignored_sessions: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ArchiveRepair {
    pub stale_cursors_removed: usize,
    pub orphan_embeddings_removed: usize,
    pub record_counts_fixed: usize,
}

fn count(conn: &Connection, sql: &str) -> Result<usize> {
    let value: i64 = conn
        .query_row(sql, [], |row| row.get(0))
        .with_context(|| format!("Failed to run archive health query: {sql}"))?;
    usize::try_from(value).context("archive health count is out of range")
}

pub fn archive_health(conn: &Connection) -> Result<ArchiveHealth> {
    Ok(ArchiveHealth {
        sessions: count(conn, "SELECT COUNT(*) FROM sessions_native")?,
        zero_record_sessions: count(
            conn,
            "SELECT COUNT(*) FROM sessions_native s
             WHERE NOT EXISTS (SELECT 1 FROM records r WHERE r.session_row = s.id)",
        )?,
        record_count_mismatches: count(
            conn,
            "SELECT COUNT(*) FROM sessions_native s
             WHERE s.record_count != (SELECT COUNT(*) FROM records r WHERE r.session_row = s.id)",
        )?,
        stale_cursors: count(
            conn,
            "SELECT COUNT(*) FROM session_cursors c
             WHERE NOT EXISTS (SELECT 1 FROM sessions_native s
                               WHERE s.provider = c.provider AND s.session_id = c.session_id)
               AND NOT EXISTS (SELECT 1 FROM offloaded_sessions o
                               WHERE o.provider = c.provider AND o.session_id = c.session_id)",
        )?,
        orphan_embeddings: count(
            conn,
            "SELECT COUNT(*) FROM embedding_refs r
             WHERE (length(r.session_ref) < 8
                    AND NOT EXISTS (SELECT 1 FROM sessions_native s
                                    WHERE s.provider = r.provider
                                      AND s.session_id = r.session_ref))
                OR (length(r.session_ref) >= 8
                    AND NOT EXISTS (SELECT 1 FROM sessions_native s
                                    WHERE s.provider = r.provider
                                      AND substr(s.session_id, 1, 8) = substr(r.session_ref, 1, 8)
                                      AND substr(s.session_id, 1, length(r.session_ref)) = r.session_ref))",
        )?,
        ignored_sessions: count(conn, "SELECT COUNT(*) FROM ignored_sessions")?,
    })
}

/// Repair only derived bookkeeping. Session rows, records, and user labels
/// are left alone; zero-record and missing-source sessions stay report-only.
pub fn repair_archive(conn: &Connection) -> Result<ArchiveRepair> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the archive repair transaction")?;
    let stale_cursors_removed = tx
        .execute(
            "DELETE FROM session_cursors
             WHERE NOT EXISTS (SELECT 1 FROM sessions_native s
                               WHERE s.provider = session_cursors.provider
                                 AND s.session_id = session_cursors.session_id)
               AND NOT EXISTS (SELECT 1 FROM offloaded_sessions o
                               WHERE o.provider = session_cursors.provider
                                 AND o.session_id = session_cursors.session_id)",
            [],
        )
        .context("Failed to remove stale session cursors")?;
    let orphan_embeddings_removed = tx
        .execute(
            "DELETE FROM record_embeddings WHERE record_ref IN (
                 SELECT r.record_ref FROM embedding_refs r
                 WHERE (length(r.session_ref) < 8
                        AND NOT EXISTS (SELECT 1 FROM sessions_native s
                                        WHERE s.provider = r.provider
                                          AND s.session_id = r.session_ref))
                    OR (length(r.session_ref) >= 8
                        AND NOT EXISTS (SELECT 1 FROM sessions_native s
                                        WHERE s.provider = r.provider
                                          AND substr(s.session_id, 1, 8) = substr(r.session_ref, 1, 8)
                                          AND substr(s.session_id, 1, length(r.session_ref)) = r.session_ref)))",
            [],
        )
        .context("Failed to remove orphan record embeddings")?;
    let record_counts_fixed = tx
        .execute(
            "UPDATE sessions SET record_count =
                 (SELECT COUNT(*) FROM records r WHERE r.session_row = sessions.id)
             WHERE record_count !=
                 (SELECT COUNT(*) FROM records r WHERE r.session_row = sessions.id)",
            [],
        )
        .context("Failed to recompute session record counts")?;
    tx.commit().context("Failed to commit archive repair")?;
    if let Err(error) = crate::archive::session_log::prune_orphan_attachments(conn) {
        crate::diagnostics::warn(format!("failed to prune orphan attachments: {error:#}"));
    }
    Ok(ArchiveRepair {
        stale_cursors_removed,
        orphan_embeddings_removed,
        record_counts_fixed,
    })
}

pub fn clear_offloaded(conn: &Connection, provider: &str, session_id: &str) -> Result<bool> {
    let changed = conn
        .execute(
            "DELETE FROM offloaded_sessions WHERE provider = ?1 AND session_id = ?2",
            params![provider, session_id],
        )
        .context("Failed to clear the offloaded session tombstone")?;
    Ok(changed > 0)
}

#[derive(Debug, Clone)]
pub struct CachedCloudHash {
    pub mtime_secs: i64,
    pub mtime_nanos: i64,
    pub size: i64,
    pub files_fingerprint: i64,
    pub record_count: i64,
    pub content_revision: i64,
    pub content_hash: String,
    /// Attachment mode the hash was computed with; `None` marks a cache row
    /// written before the mode was tracked and must be recomputed.
    pub include_attachments: Option<bool>,
}

pub type CloudHashMap = HashMap<i64, CachedCloudHash>;

pub fn cloud_hash_map(conn: &Connection) -> Result<CloudHashMap> {
    let mut stmt = conn
        .prepare(
            "SELECT session_row, mtime_secs, mtime_nanos, size, files_fingerprint,
                    record_count, content_revision, content_hash, include_attachments
             FROM cloud_session_cache",
        )
        .context("Failed to prepare cloud hash cache listing")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                CachedCloudHash {
                    mtime_secs: row.get(1)?,
                    mtime_nanos: row.get(2)?,
                    size: row.get(3)?,
                    files_fingerprint: row.get(4)?,
                    record_count: row.get(5)?,
                    content_revision: row.get(6)?,
                    content_hash: row.get(7)?,
                    include_attachments: row.get::<_, Option<i64>>(8)?.map(|value| value != 0),
                },
            ))
        })
        .context("Failed to query cloud hash cache")?;
    let mut cache = CloudHashMap::new();
    for row in rows {
        let (session_row, hash) = row.context("Failed to read cloud hash cache row")?;
        cache.insert(session_row, hash);
    }
    Ok(cache)
}

pub fn cached_cloud_hash<'a>(
    cache: &'a CloudHashMap,
    row: &SessionRow,
    include_attachments: bool,
) -> Option<&'a str> {
    let cached = cache.get(&row.row_id)?;
    (cached.mtime_secs == row.mtime_secs
        && cached.mtime_nanos == row.mtime_nanos
        && cached.size == row.size
        && cached.files_fingerprint == row.files_fingerprint
        && cached.record_count == row.record_count
        && cached.content_revision == row.content_revision
        && cached.include_attachments == Some(include_attachments))
    .then_some(cached.content_hash.as_str())
}

pub fn store_cloud_hashes(conn: &Connection, entries: &[(SessionRow, String, bool)]) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    let transaction = conn
        .unchecked_transaction()
        .context("Failed to begin the cloud hash cache transaction")?;
    {
        let mut statement = transaction
            .prepare(
                "INSERT INTO cloud_session_cache (
                     session_row, mtime_secs, mtime_nanos, size, files_fingerprint,
                     record_count, content_revision, content_hash, include_attachments
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(session_row) DO UPDATE SET
                     mtime_secs = excluded.mtime_secs,
                     mtime_nanos = excluded.mtime_nanos,
                     size = excluded.size,
                     files_fingerprint = excluded.files_fingerprint,
                     record_count = excluded.record_count,
                     content_revision = excluded.content_revision,
                     content_hash = excluded.content_hash,
                     include_attachments = excluded.include_attachments",
            )
            .context("Failed to prepare cloud hash cache writes")?;
        for (row, content_hash, include_attachments) in entries {
            let revision: Option<i64> = transaction
                .query_row(
                    "SELECT content_revision FROM sessions_native WHERE id = ?1",
                    [row.row_id],
                    |result| result.get(0),
                )
                .optional()
                .context("Failed to validate cloud hash cache revision")?;
            if revision != Some(row.content_revision) {
                continue;
            }
            statement
                .execute(params![
                    row.row_id,
                    row.mtime_secs,
                    row.mtime_nanos,
                    row.size,
                    row.files_fingerprint,
                    row.record_count,
                    row.content_revision,
                    content_hash,
                    i64::from(*include_attachments),
                ])
                .context("Failed to cache cloud content hash")?;
        }
    }
    transaction
        .commit()
        .context("Failed to commit cloud hash cache")?;
    Ok(())
}

fn set_cloud_backed(
    transaction: &rusqlite::Transaction<'_>,
    keys: &[(String, String, i64)],
) -> Result<usize> {
    let mut updated = 0usize;
    let mut statement = transaction
        .prepare(
            "UPDATE sessions SET cloud_backed = 1
             WHERE id IN (SELECT id FROM sessions_native
                          WHERE provider = ?1 AND session_id = ?2)
               AND content_revision = ?3 AND cloud_backed = 0",
        )
        .context("Failed to prepare cloud-backed marker updates")?;
    for (provider, session_id, content_revision) in keys {
        updated += statement
            .execute(params![provider, session_id, content_revision])
            .context("Failed to mark session as cloud backed")?;
    }
    Ok(updated)
}

pub fn mark_cloud_backed(conn: &Connection, keys: &[(String, String, i64)]) -> Result<usize> {
    if keys.is_empty() {
        return Ok(0);
    }
    let transaction = conn
        .unchecked_transaction()
        .context("Failed to begin cloud-backed marker transaction")?;
    let updated = set_cloud_backed(&transaction, keys)?;
    transaction
        .commit()
        .context("Failed to commit cloud-backed markers")?;
    Ok(updated)
}

/// Replace every local cloud-backed marker with the verified current keys.
/// Rows whose local content no longer matches a verified remote copy are
/// demoted so retention never treats them as an identical cloud replica.
pub fn replace_cloud_backed(conn: &Connection, keys: &[(String, String, i64)]) -> Result<usize> {
    let transaction = conn
        .unchecked_transaction()
        .context("Failed to begin cloud-backed marker transaction")?;
    transaction
        .execute(
            "UPDATE sessions SET cloud_backed = 0 WHERE cloud_backed != 0",
            [],
        )
        .context("Failed to clear cloud-backed markers")?;
    let updated = set_cloud_backed(&transaction, keys)?;
    transaction
        .commit()
        .context("Failed to commit cloud-backed markers")?;
    Ok(updated)
}

/// Seed one session row plus its native link for tests: v30 has no
/// `sessions.session_id`, and the read view derives it from this link.
#[cfg(test)]
pub(crate) fn seed_session_row(
    conn: &Connection,
    provider: &str,
    native_id: &str,
    source_path: &str,
) -> i64 {
    let global = crate::record::global_session_id(
        crate::agents::AgentProvider::parse(provider).as_ref(),
        native_id,
    );
    conn.execute(
        "INSERT INTO sessions (provider, global_id, source_path) VALUES (?1, ?2, ?3)",
        params![provider, global, source_path],
    )
    .expect("seed session row");
    let row = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO native_links (session_row, provider, native_id, path)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            row,
            provider,
            native_id,
            (!source_path.is_empty()).then_some(source_path)
        ],
    )
    .expect("seed native link");
    row
}

pub fn remove_missing_sessions(
    conn: &Connection,
    provider: &str,
    source_paths: &[String],
) -> Result<usize> {
    if source_paths.is_empty() {
        // An empty scan is ambiguous: the source root may be unmounted or
        // temporarily unreadable. Keep the rows; `sivtr session prune`
        // removes them when the removal is intentional.
        crate::diagnostics::warn(format!(
            "source scan for `{provider}` returned no files; keeping archived sessions"
        ));
        return Ok(0);
    }
    let placeholders = std::iter::repeat_n("?", source_paths.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "DELETE FROM sessions
         WHERE provider = ?1 AND origin = 'native'
           AND source_path NOT IN ({placeholders})
           AND cloud_backed = 0"
    );
    let mut values: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(source_paths.len() + 1);
    values.push(&provider);
    for path in source_paths {
        values.push(path);
    }
    Ok(conn.execute(&sql, rusqlite::params_from_iter(values))?)
}

/// Record a local forget/prune marker for the current source stamp and
/// complete file-set fingerprint.
pub fn ignore_session(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    source_path: &str,
    stamp: Stamp,
    files_fingerprint: u64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO ignored_sessions(provider, session_id, source_path, stamp_secs, stamp_nanos, size, files_fingerprint)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(provider, session_id) DO UPDATE SET
           source_path = excluded.source_path,
           stamp_secs = excluded.stamp_secs,
           stamp_nanos = excluded.stamp_nanos,
           size = excluded.size,
           files_fingerprint = excluded.files_fingerprint",
        params![
            provider,
            session_id,
            source_path,
            stamp.0 as i64,
            stamp.1 as i64,
            stamp.2 as i64,
            files_fingerprint as i64
        ],
    )?;
    Ok(())
}

pub fn ignored_stamp(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<(Stamp, u64)>> {
    conn.query_row(
        "SELECT stamp_secs, stamp_nanos, size, files_fingerprint FROM ignored_sessions
         WHERE provider = ?1 AND session_id = ?2",
        params![provider, session_id],
        |row| {
            Ok((
                (
                    row.get::<_, i64>(0)? as u64,
                    row.get::<_, i64>(1)? as u32,
                    row.get::<_, i64>(2)? as u64,
                ),
                row.get::<_, i64>(3)? as u64,
            ))
        },
    )
    .optional()
    .context("Failed to read ignored session marker")
}

pub fn clear_ignored_session(conn: &Connection, provider: &str, session_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM ignored_sessions WHERE provider = ?1 AND session_id = ?2",
        params![provider, session_id],
    )?;
    Ok(())
}

/// True while the native source still matches the local forget/prune stamp
/// and file-set fingerprint. A changed source clears the marker and is
/// ingested again.
pub fn skip_ignored_session(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    stamp: Stamp,
    files_fingerprint: u64,
) -> Result<bool> {
    match ignored_stamp(conn, provider, session_id)? {
        Some((ignored, ignored_fingerprint))
            if ignored == stamp && ignored_fingerprint == files_fingerprint =>
        {
            Ok(true)
        }
        Some(_) => {
            clear_ignored_session(conn, provider, session_id)?;
            Ok(false)
        }
        None => Ok(false),
    }
}

pub fn ignored_keys(conn: &Connection) -> Result<std::collections::BTreeSet<(String, String)>> {
    let mut stmt = conn.prepare("SELECT provider, session_id FROM ignored_sessions")?;
    let keys = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(keys)
}

fn remove_session_embeddings(conn: &Connection, session_row: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM record_embeddings
         WHERE record_id IN (SELECT id FROM records WHERE session_row = ?1)",
        [session_row],
    )
    .context("Failed to remove session embeddings")?;
    Ok(())
}

/// Delete one session from the local archive only. Native source files and
/// cloud copies are untouched; callers normally record an ignore marker first.
pub fn delete_local_session(conn: &Connection, provider: &str, session_id: &str) -> Result<bool> {
    let tx = conn.unchecked_transaction()?;
    // Cached ranked results must not keep returning a deleted session.
    if let Some(row) = tx
        .query_row(
            "SELECT id FROM sessions_native WHERE provider = ?1 AND session_id = ?2",
            params![provider, session_id],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
    {
        bump_search_revision(&tx, row)?;
    }
    let removed = tx.execute(
        "DELETE FROM sessions WHERE id IN
             (SELECT id FROM sessions_native WHERE provider = ?1 AND session_id = ?2)",
        params![provider, session_id],
    )? > 0;
    tx.execute(
        "DELETE FROM session_cursors WHERE provider = ?1 AND session_id = ?2",
        params![provider, session_id],
    )?;
    tx.commit()?;
    Ok(removed)
}

pub fn set_session_starred(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    starred: bool,
) -> Result<()> {
    let resolved = resolve_session_id(conn, provider, session_id)?.ok_or_else(|| {
        anyhow::anyhow!("archived session `{provider}/{session_id}` was not found")
    })?;
    conn.execute(
        "UPDATE sessions SET starred = ?3 WHERE id IN
             (SELECT id FROM sessions_native WHERE provider = ?1 AND session_id = ?2)",
        params![provider, resolved, i64::from(starred)],
    )?;
    Ok(())
}

fn resolve_tag_session(conn: &Connection, provider: &str, session_id: &str) -> Result<String> {
    resolve_session_id(conn, provider, session_id)?
        .ok_or_else(|| anyhow::anyhow!("archived session `{provider}/{session_id}` was not found"))
}

pub fn add_session_tag(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    tag: &str,
) -> Result<()> {
    let resolved = resolve_tag_session(conn, provider, session_id)?;
    conn.execute(
        "INSERT OR IGNORE INTO session_tags(provider, session_id, tag) VALUES (?1, ?2, ?3)",
        params![provider, resolved, tag],
    )?;
    Ok(())
}

pub fn remove_session_tag(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    tag: &str,
) -> Result<bool> {
    let resolved = resolve_tag_session(conn, provider, session_id)?;
    let removed = conn.execute(
        "DELETE FROM session_tags WHERE provider = ?1 AND session_id = ?2 AND tag = ?3",
        params![provider, resolved, tag],
    )?;
    Ok(removed > 0)
}

/// Tags for many sessions in one query. Listing paths use this instead of one
/// resolve+select per row.
pub fn tags_for_sessions(
    conn: &Connection,
    keys: &[(String, String)],
) -> Result<std::collections::HashMap<(String, String), Vec<String>>> {
    let mut tags = std::collections::HashMap::new();
    // Keep each statement well below SQLite's bound-parameter limit.
    for chunk in keys.chunks(200) {
        let placeholders = (0..chunk.len())
            .map(|offset| format!("(?{}, ?{})", offset * 2 + 1, offset * 2 + 2))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT provider, session_id, tag FROM session_tags
             WHERE (provider, session_id) IN ({placeholders}) ORDER BY tag"
        );
        let mut stmt = conn
            .prepare(&sql)
            .context("failed to prepare the session tag lookup")?;
        let values: Vec<&str> = chunk
            .iter()
            .flat_map(|(provider, session)| [provider.as_str(), session.as_str()])
            .collect();
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .context("failed to read session tags")?;
        for row in rows {
            let (provider, session, tag) = row.context("failed to read a session tag")?;
            tags.entry((provider, session))
                .or_insert_with(Vec::new)
                .push(tag);
        }
    }
    Ok(tags)
}

pub fn session_tags(conn: &Connection, provider: &str, session_id: &str) -> Result<Vec<String>> {
    let resolved = resolve_tag_session(conn, provider, session_id)?;
    let mut stmt = conn.prepare(
        "SELECT tag FROM session_tags WHERE provider = ?1 AND session_id = ?2 ORDER BY tag",
    )?;
    let tags = stmt
        .query_map(params![provider, resolved], |row| row.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(tags)
}

pub fn replace_session_tags(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    tags: &[String],
) -> Result<()> {
    conn.execute(
        "DELETE FROM session_tags WHERE provider = ?1 AND session_id = ?2",
        params![provider, session_id],
    )?;
    for tag in tags {
        conn.execute(
            "INSERT OR IGNORE INTO session_tags(provider, session_id, tag) VALUES (?1, ?2, ?3)",
            params![provider, session_id, tag],
        )?;
    }
    Ok(())
}

/// Resolve a user-typed session address to its archived key. A full id wins;
/// a unique prefix is accepted so compact ids from listings work.
pub fn resolve_session_id(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<String>> {
    let exact: Option<String> = conn
        .query_row(
            "SELECT session_id FROM sessions_native
             WHERE provider = ?1 AND session_id = ?2
             LIMIT 1",
            params![provider, session_id],
            |row| row.get(0),
        )
        .optional()?;
    if exact.is_some() {
        return Ok(exact);
    }
    let mut stmt = conn.prepare(
        "SELECT session_id FROM sessions_native
         WHERE provider = ?1 AND session_id LIKE ?2 || '%'
         ORDER BY 1 LIMIT 2",
    )?;
    let mut rows = stmt
        .query_map(params![provider, session_id], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    match rows.len() {
        0 => Ok(None),
        1 => Ok(rows.pop()),
        _ => anyhow::bail!("session `{provider}/{session_id}` is ambiguous; use the full id"),
    }
}

fn replace_secret_findings(
    tx: &Transaction<'_>,
    session_row: i64,
    records: &[WorkRecord],
) -> Result<()> {
    let mut counts = std::collections::BTreeMap::<String, i64>::new();
    for record in records {
        let (_, report) = crate::privacy::redact_text_with_report(&record.combined_text())?;
        for kind in report
            .warnings
            .into_iter()
            .filter(|kind| !crate::privacy::is_manual_warning(kind))
        {
            *counts.entry(kind).or_default() += 1;
        }
    }
    tx.execute(
        "DELETE FROM secret_findings WHERE session_row = ?1",
        [session_row],
    )?;
    for (kind, occurrences) in counts {
        tx.execute(
            "INSERT INTO secret_findings (session_row, kind, occurrences) VALUES (?1, ?2, ?3)",
            params![session_row, kind, occurrences],
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct SecretFinding {
    pub provider: String,
    pub session_id: String,
    pub project: String,
    pub kind: String,
    pub occurrences: i64,
}

pub fn list_secret_findings(conn: &Connection) -> Result<Vec<SecretFinding>> {
    let mut stmt = conn.prepare(
        "SELECT s.provider, s.session_id, s.project, f.kind, f.occurrences
         FROM secret_findings f JOIN sessions_native s ON s.id = f.session_row
         ORDER BY s.provider, s.session_id, f.kind",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SecretFinding {
                provider: row.get(0)?,
                session_id: row.get(1)?,
                project: row.get(2)?,
                kind: row.get(3)?,
                occurrences: row.get(4)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Session and record totals per provider, alphabetical by provider name.
pub fn provider_counts(conn: &Connection) -> Result<Vec<ProviderCount>> {
    let mut stmt = conn.prepare(
        "SELECT s.provider, COUNT(DISTINCT s.id), COALESCE(SUM(s.record_count), 0)
         FROM sessions_native s GROUP BY s.provider ORDER BY s.provider ASC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ProviderCount {
                provider: row.get(0)?,
                sessions: row.get(1)?,
                records: row.get(2)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// One session's metadata by its archive key.
/// Native source path and last synced file stamp for one archive key.
pub fn session_source_state(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<(String, Stamp)>> {
    conn.query_row(
        "SELECT source_path, mtime_secs, mtime_nanos, size FROM sessions_native
         WHERE provider = ?1 AND session_id = ?2",
        params![provider, session_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                (
                    row.get::<_, i64>(1)? as u64,
                    row.get::<_, i64>(2)? as u32,
                    row.get::<_, i64>(3)? as u64,
                ),
            ))
        },
    )
    .optional()
    .context("Failed to read archived session source state")
}

/// Build the postings projection for an archive that predates it. Runs once;
/// the marker makes later opens cheap.
pub(crate) fn rebuild_postings(conn: &Connection) -> Result<()> {
    const KEY: &str = "postings_version";
    const VERSION: i64 = 1;
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM archive_meta WHERE key = ?1",
            params![KEY],
            |row| row.get(0),
        )
        .optional()
        .context("Failed to read the postings version")?;
    if stored
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .is_some_and(|version| version >= VERSION)
    {
        return Ok(());
    }
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the postings rebuild")?;
    tx.execute("DELETE FROM postings", [])
        .context("Failed to clear postings for rebuild")?;
    tx.execute("DELETE FROM session_kind_stats", [])
        .context("Failed to clear kind stats for rebuild")?;
    tx.execute("DELETE FROM part_text", [])
        .context("Failed to clear part text for rebuild")?;
    let ids: HashMap<(i64, i64), i64> = {
        let mut stmt = tx
            .prepare("SELECT session_row, idx, id FROM records")
            .context("Failed to prepare the postings rebuild")?;
        let rows = stmt
            .query_map([], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)))
            .context("Failed to read records for the postings rebuild")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read records for the postings rebuild")?
    };
    let sessions: Vec<i64> = {
        let mut stmt = tx
            .prepare("SELECT id FROM sessions_native")
            .context("Failed to prepare the postings rebuild sessions")?;
        let rows = stmt
            .query_map([], |row| row.get(0))
            .context("Failed to read sessions for the postings rebuild")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read sessions for the postings rebuild")?
    };
    for session_row in sessions {
        let records = match events_records(&tx, session_row) {
            Ok(records) => records,
            Err(error) => {
                crate::diagnostics::warn(format!(
                    "skipped session {session_row} during the postings rebuild: {error}"
                ));
                continue;
            }
        };
        for record in records {
            let Some(id) = ids.get(&(session_row, record.work_ref.index() as i64)) else {
                continue;
            };
            index_record_postings(&tx, *id, &record)?;
            index_part_text(&tx, *id, session_row, &record)?;
            apply_kind_delta(&tx, session_row, &kind_stats(&record), 1)?;
        }
    }
    tx.execute(
        "INSERT INTO archive_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, VERSION],
    )
    .context("Failed to stamp the postings version")?;
    tx.commit()
        .context("Failed to commit the postings rebuild")?;
    Ok(())
}

/// Record ids in one scope, ordered by their ref string, excluding ids the
/// caller already ranked. Used to fill a relevance window with zero-score
/// records exactly as the corpus path does.
pub fn list_scope_record_ids(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    limit: usize,
    excluded: &HashSet<i64>,
) -> Result<Vec<i64>> {
    if limit == 0 || namespaces.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = (0..namespaces.len())
        .map(|offset| format!("?{}", offset + 4))
        .collect::<Vec<_>>()
        .join(",");
    let browsing_key = cwd
        .and_then(crate::workspace::repo_identity)
        .unwrap_or_default();
    let cwd_norm = cwd
        .map(crate::agents::normalize_path_for_match)
        .unwrap_or_default();
    let sql = format!(
        "SELECT r.id FROM records r JOIN sessions_native s ON s.id = r.session_row
         WHERE s.provider IN ({placeholders})
           AND (?1 = 1 OR s.cwd_norm = ?2 OR (?3 != '' AND s.workspace_key = ?3))
           {}
         ORDER BY s.provider ASC,
                  s.session_id ASC,
                  CAST(r.idx AS TEXT) ASC
         LIMIT ?{}",
        library_visibility_sql(conn, "s", LibraryVisibility::Active)?,
        namespaces.len() + 4
    );
    let mut values = vec![
        rusqlite::types::Value::Integer(cwd.is_none() as i64),
        rusqlite::types::Value::Text(cwd_norm),
        rusqlite::types::Value::Text(browsing_key),
    ];
    values.extend(
        namespaces
            .iter()
            .map(|namespace| rusqlite::types::Value::Text((*namespace).to_string())),
    );
    values.push(rusqlite::types::Value::Integer(
        i64::try_from(limit + excluded.len()).unwrap_or(i64::MAX),
    ));
    let mut stmt = conn
        .prepare(&sql)
        .context("Failed to prepare the relevance filler")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(values.iter()), |row| {
            row.get::<_, i64>(0)
        })
        .context("Failed to read the relevance filler")?;
    let mut ids = Vec::new();
    for row in rows {
        let id = row.context("Failed to read the relevance filler")?;
        if !excluded.contains(&id) {
            ids.push(id);
            if ids.len() >= limit {
                break;
            }
        }
    }
    Ok(ids)
}

/// Load records by their archive row ids. Used by indexed ranking, which
/// only hydrates the top-k hits.
pub fn load_records_by_ids(
    conn: &Connection,
    ids: &[i64],
    mode: BlobMode,
) -> Result<HashMap<i64, WorkRecord>> {
    let mut records = HashMap::new();
    for chunk in ids.chunks(500) {
        let placeholders = (0..chunk.len())
            .map(|offset| format!("?{}", offset + 1))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT r.id, r.session_row, r.idx FROM records r WHERE r.id IN ({placeholders})"
        );
        let mut stmt = conn
            .prepare(&sql)
            .context("Failed to prepare the ranked record load")?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .context("Failed to read ranked records")?;
        let mut by_session: HashMap<i64, Vec<(i64, usize)>> = HashMap::new();
        for row in rows {
            let (id, session_row, idx) = row.context("Failed to read ranked records")?;
            by_session
                .entry(session_row)
                .or_default()
                .push((id, usize::try_from(idx).unwrap_or(usize::MAX)));
        }
        for (session_row, wanted) in by_session {
            let projected = events_records(conn, session_row)?;
            for (id, idx) in wanted {
                if let Some(record) = projected
                    .iter()
                    .find(|record| record.work_ref.index() == idx)
                {
                    records.insert(id, strip_record(record.clone(), mode));
                }
            }
        }
    }
    Ok(records)
}

pub fn session_meta_by_key(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<Option<SessionMeta>> {
    conn.query_row(
        "SELECT provider, session_id, title, cwd, started_at, ended_at, record_count, project, starred
         FROM sessions_native WHERE provider = ?1 AND session_id = ?2",
        params![provider, session_id],
        |row| {
            Ok(SessionMeta {
                provider: row.get(0)?,
                session_id: row.get(1)?,
                title: row.get(2)?,
                cwd: row.get(3)?,
            started_at: row.get(4)?,
            ended_at: row.get(5)?,
            record_count: row.get(6)?,
            project: row.get(7)?,
            starred: row.get::<_, i64>(8)? != 0,
            })
        },
    )
    .optional()
    .context("Failed to read archived session metadata")
}

/// Load one session's records by its archive key (provider + session id).
pub fn load_records_by_key(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    mode: BlobMode,
) -> Result<Option<Vec<WorkRecord>>> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the key lookup snapshot")?;
    let result = (|| {
        let row: Option<i64> = tx
            .query_row(
                "SELECT id FROM sessions_native WHERE provider = ?1 AND session_id = ?2",
                params![provider, session_id],
                |row| row.get(0),
            )
            .optional()
            .context("Failed to look up archived session")?;
        match row {
            Some(row) => load_records_by_row_inner(&tx, row, mode).map(Some),
            None => Ok(None),
        }
    })();
    tx.commit()
        .context("Failed to close the key lookup snapshot")?;
    result
}

/// One raw usage event joined with its archive identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredUsageEvent {
    pub provider: String,
    pub session_id: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub occurred_at: Option<String>,
    pub dedup_key: String,
}

/// Replace one session's usage events, deduplicating on `dedup_key` so a
/// re-sync of the same transcript never doubles-bills.
fn replace_usage_events(
    tx: &Transaction<'_>,
    session_row: i64,
    events: &[crate::usage::UsageEvent],
) -> Result<()> {
    tx.execute(
        "DELETE FROM usage_events WHERE session_row = ?1",
        [session_row],
    )
    .context("Failed to clear archived usage events")?;
    let mut seen = std::collections::HashSet::new();
    for event in events {
        if !event.dedup_key.is_empty() && !seen.insert(event.dedup_key.as_str()) {
            continue;
        }
        let input_tokens = i64::try_from(event.input_tokens)
            .context("input token count exceeds archive integer range")?;
        let output_tokens = i64::try_from(event.output_tokens)
            .context("output token count exceeds archive integer range")?;
        let cache_read_tokens = i64::try_from(event.cache_read_tokens)
            .context("cache-read token count exceeds archive integer range")?;
        let cache_creation_tokens = i64::try_from(event.cache_creation_tokens)
            .context("cache-creation token count exceeds archive integer range")?;
        tx.execute(
            "INSERT INTO usage_events (session_row, model, input_tokens, output_tokens,
             cache_read_tokens, cache_creation_tokens, occurred_at, dedup_key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                session_row,
                event.model,
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_creation_tokens,
                event
                    .occurred_at
                    .as_deref()
                    .and_then(crate::time::normalize_timestamp),
                event.dedup_key,
            ],
        )
        .context("Failed to insert archived usage event")?;
    }
    Ok(())
}

/// Read raw usage events over optional provider/session and inclusive day
/// bounds (`YYYY-MM-DD`). Ordering is stable for deterministic reports.
pub fn load_usage_events(
    conn: &Connection,
    provider: Option<&str>,
    session_id: Option<&str>,
    since: Option<&str>,
    until: Option<&str>,
) -> Result<Vec<StoredUsageEvent>> {
    let mut stmt = conn.prepare(
        "SELECT s.provider, s.session_id, u.model, u.input_tokens, u.output_tokens,
                u.cache_read_tokens, u.cache_creation_tokens, u.occurred_at, u.dedup_key
         FROM usage_events u JOIN sessions_native s ON s.id = u.session_row
         WHERE (?1 IS NULL OR s.provider = ?1)
           AND (?2 IS NULL OR s.session_id = ?2)
           AND (?3 IS NULL OR date(u.occurred_at) >= date(?3))
           AND (?4 IS NULL OR date(u.occurred_at) <= date(?4))
         ORDER BY COALESCE(u.occurred_at, '') ASC, s.provider ASC,
                  s.session_id ASC, u.id ASC",
    )?;
    let rows = stmt
        .query_map(params![provider, session_id, since, until], |row| {
            Ok(StoredUsageEvent {
                provider: row.get(0)?,
                session_id: row.get(1)?,
                model: row.get(2)?,
                input_tokens: row.get::<_, i64>(3)? as u64,
                output_tokens: row.get::<_, i64>(4)? as u64,
                cache_read_tokens: row.get::<_, i64>(5)? as u64,
                cache_creation_tokens: row.get::<_, i64>(6)? as u64,
                occurred_at: row.get(7)?,
                dedup_key: row.get(8)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Read/write the archive_meta key/value table (sync bookkeeping).
/// Per-source freshness state: last success, next attempt, failure count, and
/// the persisted error shown while a source is in backoff.
#[derive(Debug, Clone)]
pub struct SourceSyncState {
    pub synced_at: String,
    pub next_sync_at: String,
    pub failures: i64,
    pub last_error: Option<String>,
}

pub fn source_sync_state(conn: &Connection, source: &str) -> Result<Option<SourceSyncState>> {
    conn.query_row(
        "SELECT synced_at, next_sync_at, failures, last_error FROM source_sync WHERE source = ?1",
        params![source],
        |row| {
            Ok(SourceSyncState {
                synced_at: row.get(0)?,
                next_sync_at: row.get(1)?,
                failures: row.get(2)?,
                last_error: row.get(3)?,
            })
        },
    )
    .optional()
    .context("Failed to read source sync state")
}

pub fn source_sync_last_error(conn: &Connection, source: &str) -> Result<Option<String>> {
    Ok(source_sync_state(conn, source)?.and_then(|state| state.last_error))
}

/// When one source may be scanned again, from its per-source freshness row.
pub fn source_sync_next(conn: &Connection, source: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT next_sync_at FROM source_sync WHERE source = ?1",
        params![source],
        |row| row.get(0),
    )
    .optional()
    .context("Failed to read source sync state")
}

/// Record one source scan: success advances by the configured max age, failure
/// backs off exponentially so a broken file cannot tax every command.
pub fn record_source_sync(
    conn: &Connection,
    source: &str,
    max_age_secs: u64,
    error: Option<&str>,
) -> Result<()> {
    let previous: i64 = conn
        .query_row(
            "SELECT failures FROM source_sync WHERE source = ?1",
            params![source],
            |row| row.get(0),
        )
        .optional()
        .context("Failed to read source sync failures")?
        .unwrap_or(0);
    let (failures, delay) = match error {
        None => (0, i64::try_from(max_age_secs.max(1)).unwrap_or(i64::MAX)),
        Some(_) => {
            let failures = previous.saturating_add(1);
            let exponent = u32::try_from(failures.min(6)).unwrap_or(6);
            let delay = 30_i64.saturating_mul(1_i64 << exponent).min(3600);
            (failures, delay)
        }
    };
    let now = Utc::now();
    let next = now + chrono::Duration::seconds(delay);
    conn.execute(
        "INSERT INTO source_sync (source, synced_at, next_sync_at, failures, last_error)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(source) DO UPDATE SET
             synced_at = excluded.synced_at,
             next_sync_at = excluded.next_sync_at,
             failures = excluded.failures,
             last_error = excluded.last_error",
        params![
            source,
            now.to_rfc3339_opts(SecondsFormat::Millis, true),
            next.to_rfc3339_opts(SecondsFormat::Millis, true),
            failures,
            error,
        ],
    )
    .context("Failed to record source sync state")?;
    Ok(())
}

/// Mark every known source fresh for `fresh_for_secs`. Used by fixtures and
/// by tools that already ran an explicit full pass.
pub fn mark_all_sources_synced(conn: &Connection, fresh_for_secs: u64) -> Result<()> {
    let next =
        Utc::now() + chrono::Duration::seconds(i64::try_from(fresh_for_secs).unwrap_or(i64::MAX));
    let next = next.to_rfc3339_opts(SecondsFormat::Millis, true);
    conn.execute(
        "INSERT INTO source_sync (source, synced_at, next_sync_at, failures, last_error)
         VALUES (?1, ?2, ?2, 0, NULL)
         ON CONFLICT(source) DO UPDATE SET
             synced_at = excluded.synced_at,
             next_sync_at = excluded.next_sync_at,
             failures = 0,
             last_error = NULL",
        params![crate::archive::sync::TERMINAL_NAMESPACE, next],
    )?;
    for spec in crate::agents::AgentProvider::all() {
        if !spec.provider.has_native_source() {
            continue;
        }
        conn.execute(
            "INSERT INTO source_sync (source, synced_at, next_sync_at, failures, last_error)
             VALUES (?1, ?2, ?2, 0, NULL)
             ON CONFLICT(source) DO UPDATE SET
                 synced_at = excluded.synced_at,
                 next_sync_at = excluded.next_sync_at,
                 failures = 0,
                 last_error = NULL",
            params![spec.provider.command_name(), next],
        )?;
    }
    Ok(())
}

pub fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM archive_meta WHERE key = ?1",
        [key],
        |row| row.get(0),
    )
    .optional()
    .context("Failed to read archive meta")
}

pub fn meta_delete(conn: &Connection, key: &str) -> Result<()> {
    conn.execute("DELETE FROM archive_meta WHERE key = ?1", [key])
        .with_context(|| format!("Failed to delete archive metadata {key}"))?;
    Ok(())
}

pub fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO archive_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .context("Failed to write archive meta")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::SessionOrigin;
    use crate::record::{WorkSessionRef, WorkStatus, WorkTime, RECORD_SCHEMA_VERSION};
    use crate::test_fixtures::shell_part;

    fn terminal_record(session: &str, index: usize, content: &str) -> WorkRecord {
        WorkRecord {
            schema_version: RECORD_SCHEMA_VERSION,
            work_ref: format!("terminal/{session}/{index}")
                .parse()
                .expect("parse terminal work ref"),
            session: WorkSessionRef {
                canonical_id: Some(session.to_string()),
                path: None,
                provider: None,
            },
            cwd: Some("/repo".to_string()),
            time: WorkTime {
                started_at: None,
                ended_at: Some("2026-01-01T00:00:00Z".into()),
                duration_ms: None,
            },
            status: None,
            title: format!("record {index}"),
            // A terminal record carries one shell action whose output holds
            // the content, so the round trip exercises action serialization
            // and command projection — not a message part.
            parts: vec![shell_part(1, Some("echo run"), Some(content))],
        }
    }

    fn sample_upsert<'a>(records: &'a [WorkRecord]) -> SessionUpsert<'a> {
        SessionUpsert {
            provider: "terminal",
            session_id: "session_1",
            source_path: Path::new("/repo/terminals/session_1.jsonl"),
            cwd: Some("/repo"),
            workspace_key: "repo-key",
            title: None,
            stamp: (100, 0, 42),
            fingerprint: 0,
            records,
            usage_events: &[],
        }
    }

    fn named_upsert<'a>(
        session_id: &'a str,
        source_path: &'a Path,
        records: &'a [WorkRecord],
    ) -> SessionUpsert<'a> {
        SessionUpsert {
            provider: "terminal",
            session_id,
            source_path,
            cwd: Some("/repo"),
            workspace_key: "repo-key",
            title: None,
            stamp: (100, 0, 42),
            fingerprint: 0,
            records,
            usage_events: &[],
        }
    }

    #[test]
    fn upsert_then_load_round_trips_records() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let records = vec![
            terminal_record("session_1", 1, "first"),
            terminal_record("session_1", 2, "second"),
        ];
        assert!(upsert_session(&conn, &sample_upsert(&records)).unwrap());

        let loaded = load_records_by_path(
            &conn,
            "terminal",
            Path::new("/repo/terminals/session_1.jsonl"),
            BlobMode::Full,
        )
        .unwrap()
        .expect("fresh row loads");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[1].parts[0].text(), "second");

        let session_row = fresh_session_row(
            &conn,
            "terminal",
            Path::new("/repo/terminals/session_1.jsonl"),
            (100, 0, 42),
        )
        .unwrap()
        .expect("row present")
        .row_id;
        let light = load_records_by_row(&conn, session_row, BlobMode::Light).unwrap();
        assert!(light[0].parts.is_empty());
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn reupsert_keeps_unchanged_record_ids_and_reindexes_edits() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let first = vec![
            terminal_record("session_1", 1, "alpha marker"),
            terminal_record("session_1", 2, "obsolete token"),
        ];
        assert!(upsert_session(&conn, &sample_upsert(&first)).unwrap());

        let stored = |conn: &Connection| -> Vec<(i64, i64)> {
            let mut stmt = conn
                .prepare(
                    "SELECT r.idx, r.id FROM records r
                     JOIN sessions_native s ON s.id = r.session_row
                     WHERE s.provider = 'terminal' AND s.session_id = 'session_1'
                     ORDER BY r.idx",
                )
                .unwrap();
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap()
        };
        let before = stored(&conn);
        conn.execute(
            "INSERT INTO record_embeddings (record_id, record_ref, content_hash, vector)
             VALUES (?1, 'terminal/session_1/1', 'hash', X'00')",
            [before[0].1],
        )
        .unwrap();

        let mut edited = first.clone();
        edited[1] = terminal_record("session_1", 2, "beta changed");
        edited.push(terminal_record("session_1", 3, "gamma marker"));
        assert!(!upsert_session(&conn, &sample_upsert(&edited)).unwrap());
        let after = stored(&conn);
        assert_eq!(after[0], before[0], "unchanged record keeps its row id");
        assert_eq!(after[1].0, 2);
        assert_eq!(after[1].1, before[1].1, "edited record keeps its row id");
        assert_eq!(after[2].0, 3);
        let changed: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM postings WHERE record_id = ?1 AND term = 'changed'",
                [after[1].1],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(changed, 1, "edited record is re-indexed");
        let embeddings: i64 = conn
            .query_row("SELECT COUNT(*) FROM record_embeddings", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(embeddings, 1, "re-upsert preserves embeddings");
        let stale: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM postings WHERE record_id = ?1 AND term = 'obsolete'",
                [after[1].1],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stale, 0, "old postings for the edited record are gone");

        let mut truncated = edited.clone();
        truncated.pop();
        upsert_session(&conn, &sample_upsert(&truncated)).unwrap();
        assert_eq!(stored(&conn).len(), 2, "removed tail record is deleted");
        // The session rollup tracks the delta: two records, each contributes
        // title + command + output passages.
        let passages: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(k.passages), 0) FROM session_kind_stats k
                 JOIN sessions_native s ON s.id = k.session_row
                 WHERE s.session_id = 'session_1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(passages, 6, "removed and edited records update the rollup");
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn ingest_bumps_global_and_workspace_revisions() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let records = vec![terminal_record("session_1", 1, "one")];
        upsert_session(&conn, &sample_upsert(&records)).unwrap();
        let revision = |key: &str| -> Option<String> {
            conn.query_row(
                "SELECT value FROM archive_meta WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()
            .unwrap()
        };
        assert!(revision("search_revision").is_some());
        assert!(revision("search_revision:repo-key").is_some());
        assert!(
            revision("search_revision:other-key").is_none(),
            "other workspaces keep their caches"
        );
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn upsert_adopts_new_session_id_and_handles_path_moves() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let records = vec![terminal_record("session_1", 1, "one")];

        let mut up = sample_upsert(&records);
        assert!(upsert_session(&conn, &up).unwrap(), "first insert");
        add_session_tag(&conn, "terminal", "session_1", "review").unwrap();
        // Same path, different derived id: updates in place and adopts the id.
        up.session_id = "renamed";
        assert!(!upsert_session(&conn, &up).unwrap(), "path match updates");
        let saved: String = conn
            .query_row(
                "SELECT session_id FROM sessions_native WHERE source_path = ?1",
                [up.source_path.to_string_lossy()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(saved, "renamed");
        assert_eq!(
            session_tags(&conn, "terminal", "renamed").unwrap(),
            vec!["review".to_string()],
            "tag ownership follows an adopted session id"
        );
        // Same id, different path: updates in place (row found by the id).
        let moved = Path::new("/repo/terminals/session_1_moved.jsonl");
        up.source_path = moved;
        // Different record content proves the UPDATE branch rewrites the
        // records of the matched row — not of a rowid left over from the
        // last insert.
        let renamed_records = vec![terminal_record("renamed", 1, "renamed payload")];
        up.records = &renamed_records;
        assert!(!upsert_session(&conn, &up).unwrap(), "id match updates");
        let reloaded = load_records_by_path(&conn, "terminal", moved, BlobMode::Full)
            .unwrap()
            .expect("updated session stays readable");
        assert_eq!(
            reloaded.len(),
            1,
            "updated session keeps exactly one record"
        );
        assert_eq!(reloaded[0].title, "record 1");
        assert_eq!(reloaded[0].parts[0].text(), "renamed payload");

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions_native", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1, "no duplicate rows");
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn cloud_backed_session_survives_source_reconciliation() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let records = vec![terminal_record("cloud-backed", 1, "cloud")];
        let up = sample_upsert(&records);
        upsert_cloud_backed(&conn, &up).unwrap();
        assert_eq!(remove_missing_sessions(&conn, "terminal", &[]).unwrap(), 0);
        assert!(
            load_records_by_key(&conn, "terminal", "session_1", BlobMode::Full)
                .unwrap()
                .is_some()
        );

        // A local source upsert preserves cloud backing; only reclaiming the
        // session from the cloud removes the cache row.
        let (inserted, row) = write_session(
            &conn,
            &up,
            SessionWrite {
                cloud_backed: false,
                clear_cursor: false,
                origin: SessionOrigin::Native,
                body: None,
                attachments: &std::collections::BTreeMap::new(),
                link: None,
            },
        )
        .unwrap();
        assert!(!inserted);
        assert!(row.cloud_backed, "upsert reports the persisted cloud flag");
        assert_eq!(remove_missing_sessions(&conn, "terminal", &[]).unwrap(), 0);
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn cloud_backed_id_collision_keeps_backing() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let backed = vec![terminal_record("session_1", 1, "backed")];
        upsert_cloud_backed(
            &conn,
            &named_upsert("session_1", Path::new("/repo/a.jsonl"), &backed),
        )
        .unwrap();
        let other = vec![terminal_record("session_2", 1, "other")];
        upsert_session(
            &conn,
            &named_upsert("session_2", Path::new("/repo/b.jsonl"), &other),
        )
        .unwrap();

        let incoming = vec![terminal_record("session_1", 1, "incoming")];
        let (_, row) = write_session(
            &conn,
            &named_upsert("session_1", Path::new("/repo/b.jsonl"), &incoming),
            SessionWrite {
                cloud_backed: false,
                clear_cursor: false,
                origin: SessionOrigin::Native,
                body: None,
                attachments: &std::collections::BTreeMap::new(),
                link: None,
            },
        )
        .unwrap();
        assert!(row.cloud_backed);
        let rows = list_session_rows(&conn, Some("terminal"), None, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].session_id, "session_1");
        assert!(rows[0].cloud_backed);
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn cloud_backed_path_reparse_with_new_id_drops_backing() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let backed = vec![terminal_record("session_1", 1, "backed")];
        upsert_cloud_backed(
            &conn,
            &named_upsert("session_1", Path::new("/repo/a.jsonl"), &backed),
        )
        .unwrap();

        let reparsed = vec![terminal_record("session_2", 1, "reparsed")];
        let (_, row) = write_session(
            &conn,
            &named_upsert("session_2", Path::new("/repo/a.jsonl"), &reparsed),
            SessionWrite {
                cloud_backed: false,
                clear_cursor: false,
                origin: SessionOrigin::Native,
                body: None,
                attachments: &std::collections::BTreeMap::new(),
                link: None,
            },
        )
        .unwrap();
        assert!(!row.cloud_backed);
        let rows = list_session_rows(&conn, Some("terminal"), None, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].session_id, "session_2");
        assert!(!rows[0].cloud_backed);
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn terminal_capture_stays_in_archive_across_terminal_sync_cleanup() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let cwd = dir.path().join("repo");
        std::fs::create_dir(&cwd).unwrap();

        let session_id =
            insert_terminal_capture(Some("echo captured"), "captured", &cwd, Some(0)).unwrap();
        let conn = crate::archive::open().unwrap();
        let records = load_records_by_key(&conn, "terminal", &session_id, BlobMode::Full)
            .unwrap()
            .expect("capture is archived");
        assert_eq!(
            records[0].work_ref.path.session(),
            crate::record::global_session_id(None, &session_id)
        );
        // The whole capture is one shell action; its output block holds the
        // captured text.
        assert_eq!(records[0].parts[0].text(), "captured");

        assert_eq!(remove_missing_sessions(&conn, "terminal", &[]).unwrap(), 0);
        assert!(
            load_records_by_key(&conn, "terminal", &session_id, BlobMode::Full)
                .unwrap()
                .is_some()
        );
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn failed_session_upsert_rolls_back_metadata_and_records() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let records = vec![terminal_record("session_1", 1, "original")];
        let up = sample_upsert(&records);
        assert!(upsert_session(&conn, &up).unwrap());

        let events = vec![crate::usage::UsageEvent {
            model: "gpt-5".into(),
            input_tokens: u64::MAX,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            occurred_at: None,
            dedup_key: "overflow".into(),
        }];
        let mut replacement = sample_upsert(&records);
        replacement.stamp = (200, 0, 43);
        replacement.usage_events = &events;
        assert!(upsert_session(&conn, &replacement).is_err());

        assert!(fresh_session_row(
            &conn,
            "terminal",
            Path::new("/repo/terminals/session_1.jsonl"),
            (100, 0, 42),
        )
        .unwrap()
        .is_some());
        let rows = load_records_by_path(
            &conn,
            "terminal",
            Path::new("/repo/terminals/session_1.jsonl"),
            BlobMode::Full,
        )
        .unwrap()
        .unwrap();
        assert_eq!(rows[0].parts[0].text(), "original");
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn list_filters_by_workspace_and_exact_cwd() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let empty: Vec<WorkRecord> = Vec::new();

        // Session bound to repo A.
        // Distinct source paths: the store keys one row per file, and an
        // upsert whose session id *or* path matches updates in place.
        let mut a = sample_upsert(&empty);
        a.session_id = "in-repo";
        a.source_path = Path::new("/repo-a/terminals/session_a.jsonl");
        a.cwd = Some("/repo-a");
        a.workspace_key = "repo-a-key";
        upsert_session(&conn, &a).unwrap();
        // Unbound session (no cwd) — visible only without a workspace filter.
        let mut unbound = sample_upsert(&empty);
        unbound.session_id = "unbound";
        unbound.source_path = Path::new("/elsewhere/terminals/unbound.jsonl");
        unbound.cwd = None;
        unbound.workspace_key = "";
        upsert_session(&conn, &unbound).unwrap();
        // Session at a non-repo path.
        let mut loose = sample_upsert(&empty);
        loose.session_id = "loose";
        loose.source_path = Path::new("/scratch/terminals/loose.jsonl");
        loose.cwd = Some("/scratch");
        loose.workspace_key = "";
        upsert_session(&conn, &loose).unwrap();

        let by = |cwd: Option<&Path>| {
            list_workspace_sessions(&conn, &["terminal"], cwd, None)
                .unwrap()
                .len()
        };
        assert_eq!(by(Some(Path::new("/repo-a"))), 1, "exact cwd match");
        assert_eq!(
            by(Some(Path::new("/repo-b"))),
            0,
            "unrelated and unbound excluded"
        );
        assert_eq!(
            by(Some(Path::new("/scratch"))),
            1,
            "exact non-repo cwd match"
        );
        assert_eq!(by(None), 3, "no cwd filter lists all");

        // A recorded repository identity is sufficient even without cwd, and
        // linked worktrees share that identity rather than their directory name.
        let repo = dir.path().join("repo");
        let worktree = dir.path().join("worktree");
        crate::test_fixtures::make_repo(&repo);
        crate::test_fixtures::make_worktree(&repo, &worktree, "worktree");
        let key = crate::workspace::repo_identity(&repo).unwrap();
        let mut keyed = sample_upsert(&empty);
        keyed.session_id = "keyed";
        keyed.source_path = Path::new("/elsewhere/keyed.jsonl");
        keyed.cwd = None;
        keyed.workspace_key = &key;
        upsert_session(&conn, &keyed).unwrap();
        assert_eq!(by(Some(&repo)), 1, "repository identity proves membership");
        assert_eq!(by(Some(&worktree)), 1, "same repository through a worktree");
        assert_eq!(
            by(Some(Path::new("/repo-b"))),
            0,
            "foreign identity stays excluded"
        );
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn usage_events_round_trip_with_provider_and_session_filters() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let records: Vec<WorkRecord> = Vec::new();
        let mut up = sample_upsert(&records);
        up.provider = "codex";
        up.session_id = "session-1";
        up.source_path = Path::new("/repo/codex/session-1.jsonl");
        let events = vec![
            crate::usage::UsageEvent {
                model: "gpt-5".into(),
                input_tokens: 2,
                output_tokens: 3,
                cache_read_tokens: 4,
                cache_creation_tokens: 5,
                occurred_at: Some("2026-08-30T00:00:00Z".into()),
                dedup_key: "codex:a".into(),
            },
            crate::usage::UsageEvent {
                model: "gpt-5".into(),
                input_tokens: 6,
                output_tokens: 7,
                cache_read_tokens: 8,
                cache_creation_tokens: 9,
                occurred_at: Some("2026-08-31T00:00:00Z".into()),
                dedup_key: "codex:b".into(),
            },
        ];
        up.usage_events = &events;
        upsert_session(&conn, &up).unwrap();

        let loaded =
            load_usage_events(&conn, Some("codex"), Some("session-1"), None, None).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].input_tokens, 2);
        assert_eq!(loaded[1].dedup_key, "codex:b");
        assert_eq!(
            load_usage_events(&conn, Some("claude"), None, None, None)
                .unwrap()
                .len(),
            0
        );
        assert_eq!(
            load_usage_events(&conn, Some("codex"), None, Some("2026-08-31"), None)
                .unwrap()
                .len(),
            1
        );
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn batch_loads_group_sessions_and_report_corrupt_rows() {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let records = vec![terminal_record("session_1", 1, "output")];
        upsert_session(&conn, &sample_upsert(&records)).expect("seed first session");
        let more = vec![terminal_record("session_2", 1, "output")];
        upsert_session(
            &conn,
            &named_upsert(
                "session_2",
                Path::new("/repo/terminals/session_2.jsonl"),
                &more,
            ),
        )
        .expect("seed second session");
        let rows: Vec<i64> = {
            let mut stmt = conn
                .prepare("SELECT id FROM sessions_native ORDER BY id")
                .expect("prepare session rows");
            stmt.query_map([], |row| row.get(0))
                .expect("query session rows")
                .collect::<std::result::Result<_, _>>()
                .expect("collect session rows")
        };
        let (groups, failed) =
            load_records_batch(&conn, &rows, BlobMode::Full).expect("batch load");
        assert_eq!(groups.len(), 2);
        assert!(failed.is_empty());
        assert!(groups.iter().all(|(_, records)| records.len() == 1));

        conn.execute(
            "UPDATE session_captured_records SET payload = X'00' WHERE session_row = ?1",
            [rows[0]],
        )
        .expect("corrupt one session blob");
        let (groups, failed) =
            load_records_batch(&conn, &rows, BlobMode::Full).expect("batch load");
        assert_eq!(failed, vec![rows[0]]);
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn explicit_snapshot_repairs_an_unreadable_event_log() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let records = vec![terminal_record("repair", 1, "repair body")];
        let up = SessionUpsert {
            provider: "terminal",
            session_id: "repair",
            source_path: Path::new("memory://repair"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (0, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        };
        upsert_session(&conn, &up).unwrap();
        let row: i64 = conn
            .query_row(
                "SELECT id FROM sessions_native WHERE provider = 'terminal' AND session_id = 'repair'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        conn.execute(
            "UPDATE session_captured_records SET payload = X'00' WHERE session_row = ?1",
            [row],
        )
        .unwrap();
        assert!(load_records_by_row(&conn, row, BlobMode::Full).is_err());
        let body = crate::session::SessionBody::captured(records.clone());
        write_session(
            &conn,
            &up,
            SessionWrite {
                cloud_backed: false,
                clear_cursor: false,
                origin: crate::archive::SessionOrigin::Capture,
                body: Some(&body),
                attachments: &std::collections::BTreeMap::new(),
                link: None,
            },
        )
        .unwrap();
        assert_eq!(
            load_records_by_row(&conn, row, BlobMode::Full)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn window_applies_metadata_bounds_in_sql() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = crate::archive::open().unwrap();
        let mut records = (1..=3)
            .map(|index| terminal_record("session_1", index, &format!("record {index}")))
            .collect::<Vec<_>>();
        for (index, failure, duration) in
            [(0_usize, false, 100_u64), (1, true, 500), (2, true, 5_000)]
        {
            let record = &mut records[index];
            record.status = Some(WorkStatus {
                outcome: if failure {
                    WorkOutcome::Failure
                } else {
                    WorkOutcome::Success
                },
                exit_code: failure.then_some(1).or(Some(0)),
            });
            record.time.duration_ms = Some(duration);
        }
        upsert_session(&conn, &sample_upsert(&records)).unwrap();

        let window = crate::search::RecordWindow {
            limit: 5,
            status: Some(WorkOutcome::Failure),
            exit_code: Some(1),
            min_duration_ms: Some(1_000),
            max_duration_ms: None,
        };
        let (records, failed) =
            list_recent_records(&conn, &["terminal"], None, &window, BlobMode::Full)
                .expect("filtered window");
        assert!(failed.is_empty());
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].work_ref.index(), 3);
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn newest_record_window_orders_and_limits_in_sql() {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let mut older = terminal_record("session_1", 1, "older");
        older.time.ended_at = Some("2026-01-01T00:00:00Z".into());
        let mut newer = terminal_record("session_2", 1, "newer");
        newer.time.ended_at = Some("2026-02-01T00:00:00Z".into());
        upsert_session(&conn, &sample_upsert(&[older])).expect("seed older session");
        upsert_session(
            &conn,
            &named_upsert(
                "session_2",
                Path::new("/repo/terminals/session_2.jsonl"),
                &[newer],
            ),
        )
        .expect("seed newer session");
        let (records, failed) = list_recent_records(
            &conn,
            &["terminal"],
            None,
            &crate::search::RecordWindow::new(1),
            BlobMode::Full,
        )
        .expect("window");
        assert!(failed.is_empty());
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].title, "record 1");
        assert!(records[0]
            .time
            .primary_at()
            .is_some_and(|time| time.starts_with("2026-02")));
    }

    #[test]
    fn window_rejects_a_session_whose_corruption_is_beyond_the_limit() {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let mut newest = terminal_record("session_1", 2, "newest");
        newest.time.ended_at = Some("2026-03-01T00:00:00Z".into());
        let mut older_same = terminal_record("session_1", 1, "older same session");
        older_same.time.ended_at = Some("2026-02-20T00:00:00Z".into());
        let mut other = terminal_record("session_2", 1, "other");
        other.time.ended_at = Some("2026-01-01T00:00:00Z".into());
        upsert_session(&conn, &sample_upsert(&[older_same, newest])).expect("seed session");
        upsert_session(
            &conn,
            &named_upsert(
                "session_2",
                Path::new("/repo/terminals/session_2.jsonl"),
                &[other],
            ),
        )
        .expect("seed other session");
        conn.execute(
            "UPDATE session_captured_records SET payload = X'00' WHERE session_row = (SELECT id FROM sessions_native WHERE session_id = 'session_1')",
            [],
        )
        .expect("corrupt an older record outside the limit");
        let (records, failed) = list_recent_records(
            &conn,
            &["terminal"],
            None,
            &crate::search::RecordWindow::new(1),
            BlobMode::Full,
        )
        .expect("window");
        assert_eq!(records.len(), 1);
        assert!(records[0]
            .time
            .primary_at()
            .is_some_and(|time| time.starts_with("2026-01")));
        assert_eq!(failed.len(), 1, "the corrupt session is reported");
    }

    #[test]
    fn embedding_refs_resolve_after_an_export() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let dir = tempfile::tempdir().expect("temp dir");
        let source = dir.path().join("original.jsonl");
        std::fs::write(&source, "{}\n").expect("source");
        let id = crate::session::SessionId::new("embedding-export").expect("id");
        let mut session = crate::session::Session::from_events(
            id.clone(),
            "claude",
            vec![crate::session::SessionEvent::Message {
                role: crate::record::MessageRole::User,
                text: "hello".into(),
                at: None,
            }],
        );
        session.cwd = Some("/repo".into());
        let canonical = crate::archive::session_store::ingest(
            &conn,
            &session,
            Some(&crate::session::NativeLink {
                session_id: id.clone(),
                provider: "claude".into(),
                native_id: "embedding-export".into(),
                path: Some(source.display().to_string()),
            }),
            SessionOrigin::Native,
        )
        .expect("ingest");
        crate::archive::session_store::export_session(
            &conn,
            &crate::archive::session_store::ExportRequest {
                query: crate::archive::session_store::SessionQuery::Canonical(canonical.clone()),
                provider: crate::agents::AgentProvider::Claude,
                root: dir.path().join("projects"),
            },
        )
        .expect("export");

        let records = load_records_by_key(&conn, "claude", canonical.as_str(), BlobMode::Full)
            .expect("load records")
            .expect("records");
        let reference = records[0].work_ref.to_string();
        let ids = record_ids_for_refs(&conn, std::slice::from_ref(&reference))
            .expect("resolve embedding refs");
        assert!(
            ids.contains_key(&reference),
            "embedding refs must use the stored global id"
        );
    }

    #[test]
    fn window_counts_the_same_identity_as_dedup() {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let mut first = terminal_record("copy-a", 1, "first");
        first.session.canonical_id = Some("shared".into());
        first.time.ended_at = Some("2026-03-01T00:00:00Z".into());
        let mut second = terminal_record("copy-b", 1, "second");
        second.session.canonical_id = Some("shared".into());
        second.time.ended_at = Some("2026-02-01T00:00:00Z".into());
        let mut distinct = terminal_record("other", 1, "distinct");
        distinct.session.canonical_id = Some("other".into());
        distinct.time.ended_at = Some("2026-01-01T00:00:00Z".into());
        for (session, path, record) in [
            ("copy-a", "/repo/copy-a.jsonl", &first),
            ("copy-b", "/repo/copy-b.jsonl", &second),
            ("other", "/repo/other.jsonl", &distinct),
        ] {
            let records = std::slice::from_ref(record);
            let up = SessionUpsert {
                provider: "terminal",
                session_id: session,
                source_path: Path::new(path),
                cwd: Some("/repo"),
                workspace_key: "repo-key",
                title: None,
                stamp: (1, 0, 0),
                fingerprint: 0,
                records,
                usage_events: &[],
            };
            upsert_session(&conn, &up).expect("seed window copy");
        }
        let (records, failed) = list_recent_records(
            &conn,
            &["terminal"],
            None,
            &crate::search::RecordWindow::new(2),
            BlobMode::Full,
        )
        .expect("window keeps two logical records");
        assert!(failed.is_empty());
        assert_eq!(
            records.len(),
            2,
            "the duplicate copy collapses; the third fills"
        );
        assert!(records
            .iter()
            .any(|record| record.session.canonical_id.as_deref() == Some("other")));
    }

    #[test]
    fn window_skips_corrupt_sessions_and_refills() {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let mut older = terminal_record("session_1", 1, "older");
        older.time.ended_at = Some("2026-01-01T00:00:00Z".into());
        let mut newer = terminal_record("session_2", 1, "newer");
        newer.time.ended_at = Some("2026-02-01T00:00:00Z".into());
        upsert_session(&conn, &sample_upsert(&[older])).expect("seed older session");
        upsert_session(
            &conn,
            &named_upsert(
                "session_2",
                Path::new("/repo/terminals/session_2.jsonl"),
                &[newer],
            ),
        )
        .expect("seed newer session");
        conn.execute(
            "UPDATE session_captured_records SET payload = X'00' WHERE session_row = (SELECT id FROM sessions_native WHERE session_id = 'session_2')",
            [],
        )
        .expect("corrupt newest blob");
        let (records, failed) = list_recent_records(
            &conn,
            &["terminal"],
            None,
            &crate::search::RecordWindow::new(1),
            BlobMode::Full,
        )
        .expect("window");
        assert_eq!(records.len(), 1, "the healthy session refills the window");
        assert!(records[0].title.starts_with("record"));
        assert_eq!(failed.len(), 1);
    }

    #[test]
    fn source_sync_backs_off_failures_and_resets_on_success() {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        record_source_sync(&conn, "codex", 15, Some("bad file")).expect("record failure");
        let first = source_sync_next(&conn, "codex")
            .expect("read sync state")
            .expect("failure stamps a row");
        record_source_sync(&conn, "codex", 15, Some("bad file")).expect("record failure");
        let second = source_sync_next(&conn, "codex")
            .expect("read sync state")
            .expect("failure stamps a row");
        assert!(second > first, "repeated failures grow the backoff window");
        record_source_sync(&conn, "codex", 15, None).expect("record success");
        let reset = source_sync_next(&conn, "codex")
            .expect("read sync state")
            .expect("success stamps a row");
        assert!(reset < second, "success returns to the normal TTL");
    }

    #[test]
    fn health_reports_and_repairs_derived_state() {
        let conn = Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let records = vec![terminal_record("session_1", 1, "output")];
        upsert_session(&conn, &sample_upsert(&records)).expect("seed session");
        let more_records = vec![terminal_record("session_2", 1, "output")];
        upsert_session(
            &conn,
            &named_upsert(
                "session_2",
                Path::new("/repo/terminals/session_2.jsonl"),
                &more_records,
            ),
        )
        .expect("seed drifted session");
        conn.execute(
            "UPDATE sessions SET record_count = 99 WHERE id IN
                 (SELECT id FROM sessions_native WHERE session_id = 'session_1')",
            [],
        )
        .expect("corrupt record count above the stored records");
        conn.execute(
            "UPDATE sessions SET record_count = 0 WHERE id IN
                 (SELECT id FROM sessions_native WHERE session_id = 'session_2')",
            [],
        )
        .expect("corrupt record count below the stored records");
        conn.execute(
            "INSERT INTO session_cursors(provider, session_id, cursor, decoder_version)
             VALUES ('ghost', 'gone', 1, 1)",
            [],
        )
        .expect("seed stale cursor");
        conn.execute_batch("PRAGMA foreign_keys = OFF;")
            .expect("disable fk for the legacy orphan seed");
        conn.execute(
            "INSERT INTO record_embeddings(record_id, record_ref, content_hash, vector)
             VALUES (0, 'ghost/gone/1', 'hash', ?1)",
            params![vec![0_u8]],
        )
        .expect("seed orphan embedding");
        let empty_row = seed_session_row(&conn, "codex", "empty", "/tmp/empty.jsonl");
        conn.execute(
            "UPDATE sessions SET record_count = 5 WHERE id = ?1",
            [empty_row],
        )
        .expect("seed empty session with a nonzero count");
        seed_session_row(
            &conn,
            "codex",
            "019df7fb-1234-5678-9012-123456789abc",
            "/tmp/codex.jsonl",
        );
        conn.execute(
            "INSERT INTO record_embeddings(record_id, record_ref, content_hash, vector)
             VALUES (-1, 'codex/019df7fb/1', 'hash', ?1)",
            params![vec![0_u8]],
        )
        .expect("seed session-id embedding");
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .expect("restore fk after the legacy orphan seed");
        conn.execute(
            "INSERT INTO offloaded_sessions(provider, session_id)
             VALUES ('acp', 'gone')",
            [],
        )
        .expect("seed offload tombstone");
        conn.execute(
            "INSERT INTO session_cursors(provider, session_id, cursor, decoder_version)
             VALUES ('acp', 'gone', 7, 1)",
            [],
        )
        .expect("seed offloaded session cursor");

        let health = archive_health(&conn).expect("read health");
        assert_eq!(health.sessions, 4);
        assert_eq!(health.zero_record_sessions, 2);
        assert_eq!(health.record_count_mismatches, 3);
        assert_eq!(health.stale_cursors, 1);
        assert_eq!(health.orphan_embeddings, 1);

        let repair = repair_archive(&conn).expect("repair archive");
        assert_eq!(repair.stale_cursors_removed, 1);
        assert_eq!(repair.orphan_embeddings_removed, 1);
        assert_eq!(repair.record_counts_fixed, 3);
        let kept_cursor: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM session_cursors
                 WHERE provider = 'acp' AND session_id = 'gone'",
                [],
                |row| row.get(0),
            )
            .expect("count kept cursor");
        assert_eq!(kept_cursor, 1, "offloaded sessions keep their cursor");

        let health = archive_health(&conn).expect("read repaired health");
        assert_eq!(health.sessions, 4);
        assert_eq!(health.zero_record_sessions, 2);
        assert_eq!(health.record_count_mismatches, 0);
        assert_eq!(health.stale_cursors, 0);
        assert_eq!(health.orphan_embeddings, 0);
    }

    fn managed_session(id: &str, provider: &str) -> crate::session::Session {
        crate::session::Session::from_records(
            crate::session::SessionId::new(id).unwrap(),
            provider,
            vec![terminal_record(id, 1, "kept")],
        )
    }

    fn session_exists(conn: &Connection, id: &str) -> bool {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions_native WHERE session_id = ?1)",
            [id],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn source_cleanup_keys_off_origin_not_path() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let native = vec![terminal_record("session_1", 1, "native")];
        upsert_session(&conn, &sample_upsert(&native)).unwrap();
        for (id, origin) in [
            ("capture_1", SessionOrigin::Capture),
            ("fork_1", SessionOrigin::ArchiveFork),
            ("import_1", SessionOrigin::Import),
        ] {
            crate::archive::session_store::ingest(
                &conn,
                &managed_session(id, "terminal"),
                None,
                origin,
            )
            .unwrap();
        }

        // A present source keeps the native row.
        assert_eq!(
            remove_missing_sessions(
                &conn,
                "terminal",
                &[Path::new("/repo/terminals/session_1.jsonl")
                    .to_string_lossy()
                    .into_owned()]
            )
            .unwrap(),
            0
        );
        // An empty scan is ambiguous and keeps everything.
        assert_eq!(remove_missing_sessions(&conn, "terminal", &[]).unwrap(), 0);
        assert!(session_exists(&conn, "session_1"));
        // A scan that lists other files (but not this one) removes only the
        // native row; capture, fork, and import rows survive.
        assert_eq!(
            remove_missing_sessions(&conn, "terminal", &["/repo/other.jsonl".to_string()]).unwrap(),
            1
        );
        assert!(!session_exists(&conn, "session_1"));
        for id in ["capture_1", "fork_1", "import_1"] {
            assert!(session_exists(&conn, id), "{id} must survive cleanup");
        }
    }

    #[test]
    fn managed_sessions_keep_their_records_without_a_source_file() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let forked = managed_session("fork_1", "terminal");
        crate::archive::session_store::ingest(&conn, &forked, None, SessionOrigin::ArchiveFork)
            .unwrap();

        let records = load_records_by_key(&conn, "terminal", "fork_1", BlobMode::Full).unwrap();
        let records = records.expect("forked session records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].title, "record 1");
        let origin: String = conn
            .query_row(
                "SELECT origin FROM sessions_native WHERE session_id = 'fork_1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(origin, "archive_fork");
    }
}
