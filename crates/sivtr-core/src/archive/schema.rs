//! Archive database location, connection setup, and schema.

use std::path::PathBuf;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use crate::record::WorkRecord;

/// Archive schema version. Bump when a release changes the table layout in a
/// way older rows cannot serve; the store then rebuilds from native sources
/// on the next sync (the archive is derived state, so a rebuild is safe).
pub const SCHEMA_VERSION: i64 = 30;

/// Path of the archive database (`<home>/cache/archive.db`).
pub fn db_path() -> PathBuf {
    crate::workspace::home_dir()
        .join("cache")
        .join("archive.db")
}

/// Open (creating if needed) the archive database with WAL, foreign keys,
/// and a busy timeout — multiple sivtr processes (CLI, MCP server, daemon)
/// share one archive file.
pub fn open() -> Result<Connection> {
    open_at(&db_path())
}

/// Open the archive at an explicit path.
pub fn open_at(path: &std::path::Path) -> Result<Connection> {
    let conn = connect(path)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// Open the archive without a destructive schema upgrade.
///
/// Inspection paths such as `session health` promise not to erase data, so an
/// archive written under an older schema is refused with an explicit error
/// instead of being dropped and rebuilt by [`init_schema`]. A missing database
/// is a fresh install with nothing to lose, and a current-version database
/// still gets the idempotent column migrations.
pub fn open_for_inspection() -> Result<Connection> {
    let path = db_path();
    if !path.exists() {
        return open();
    }
    let conn = connect(&path)?;
    match stored_schema_version(&conn)? {
        Some(version) if version == SCHEMA_VERSION => {
            init_schema(&conn)?;
            Ok(conn)
        }
        Some(version) if version > SCHEMA_VERSION => anyhow::bail!(
            "archive schema v{version} was written by a newer sivtr (this build supports v{SCHEMA_VERSION}); upgrade sivtr or delete {} to rebuild",
            path.display()
        ),
        Some(version) => anyhow::bail!(
            "archive schema v{version} predates this build (v{SCHEMA_VERSION}); run `sivtr sync` to rebuild the derived archive, then retry"
        ),
        None => {
            let tables: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                    [],
                    |row| row.get(0),
                )
                .context("Failed to inspect the archive tables")?;
            if tables > 0 {
                anyhow::bail!(
                    "archive {} has no schema version stamp; run `sivtr sync` to rebuild it, then retry",
                    path.display()
                );
            }
            init_schema(&conn)?;
            Ok(conn)
        }
    }
}

fn connect(path: &std::path::Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create archive directory {}", parent.display()))?;
    }
    let conn = Connection::open(path)
        .with_context(|| format!("Failed to open archive database {}", path.display()))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .context("Failed to enable WAL journaling on the archive")?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .context("Failed to enable foreign keys on the archive")?;
    conn.busy_timeout(std::time::Duration::from_millis(5_000))
        .context("Failed to set archive busy timeout")?;
    // Reuse a bounded WAL file instead of letting it grow with the archive.
    conn.pragma_update(None, "journal_size_limit", 32_i64 * 1024 * 1024)
        .context("Failed to bound the archive WAL size")?;
    Ok(conn)
}

/// Create tables when missing and verify the schema version. A stored version
/// newer than this build means the archive was written by a newer sivtr —
/// fail with an explicit message instead of misreading unknown columns.
pub fn init_schema(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")
        .context("Failed to enable foreign keys on the archive")?;
    // SQLite's built-in lower() is ASCII-only; route metadata search through
    // Rust's Unicode lowercase so `--query École` matches a stored `École`.
    conn.create_scalar_function(
        "sivtr_lower",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |context| {
            let value = context.get::<String>(0)?;
            Ok(value.to_lowercase())
        },
    )
    .context("Failed to register the Unicode lowercase function")?;
    conn.execute_batch(SCHEMA_SQL)
        .context("Failed to initialize archive schema")?;
    ensure_column(conn, "project", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(conn, "starred", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "files_fingerprint", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "content_revision", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_table_column(conn, "records", "duration_ms", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "cloud_backed", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_table_column(
        conn,
        "cloud_session_cache",
        "content_revision",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_table_column(
        conn,
        "ignored_sessions",
        "files_fingerprint",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    migrate_cloud_backed_markers(conn)?;
    ensure_column(conn, "global_id", "TEXT")?;
    ensure_column(conn, "body_kind", "TEXT NOT NULL DEFAULT 'events'")?;
    ensure_column(conn, "origin", "TEXT NOT NULL DEFAULT 'native'")?;
    let stored = stored_schema_version(conn)?;
    match stored {
        None => {
            conn.execute(
                "INSERT INTO archive_meta (key, value) VALUES ('schema_version', ?1)",
                [SCHEMA_VERSION],
            )
            .context("Failed to stamp archive schema version")?;
        }
        Some(version) if version > SCHEMA_VERSION => {
            anyhow::bail!(
                "archive schema v{version} was written by a newer sivtr (this build supports v{SCHEMA_VERSION}); upgrade sivtr or delete {} to rebuild",
                db_path().display()
            );
        }
        Some(version) if version < 18 => {
            // The archive is a derived store of the source session files, so
            // a breaking schema change rebuilds it from scratch: the previous
            // record blobs decode under the old model only. Sessions are
            // re-archived on the next sync — except terminal captures, which
            // have no native source to re-import. Refuse to destroy them
            // silently.
            let captures = capture_session_count(conn)?;
            if captures > 0 && std::env::var_os("SIVTR_ALLOW_CAPTURE_REBUILD").is_none() {
                anyhow::bail!(
                    "archive schema v{version} needs a rebuild, but it holds {captures} terminal capture session(s) that exist only in {}; back that file up, then set SIVTR_ALLOW_CAPTURE_REBUILD=1 to proceed",
                    db_path().display()
                );
            }
            conn.execute_batch(
                "DROP TABLE IF EXISTS record_embeddings;
                 DROP TABLE IF EXISTS embedding_generations;
                 DROP TABLE IF EXISTS embedding_state;
                 DROP TABLE IF EXISTS cloud_restored_sessions;
                 DROP TABLE IF EXISTS cloud_session_cache;
                 DROP TABLE IF EXISTS usage_events;
                 DROP TABLE IF EXISTS secret_findings;
                 DROP TABLE IF EXISTS part_text;
                 DROP TABLE IF EXISTS session_kind_stats;
                 DROP TABLE IF EXISTS record_kind_stats;
                 DROP TABLE IF EXISTS postings;
                 DROP TABLE IF EXISTS record_payloads;
                 DROP TABLE IF EXISTS session_tags;
                 DROP TABLE IF EXISTS records;
                 DROP TABLE IF EXISTS sessions;
                 DROP TABLE IF EXISTS archive_meta;",
            )
            .context("Failed to clear the derived archive for rebuild")?;
            conn.execute_batch(SCHEMA_SQL)
                .context("Failed to recreate the archive schema")?;
            conn.execute(
                "INSERT INTO archive_meta (key, value) VALUES ('schema_version', ?1)",
                [SCHEMA_VERSION],
            )
            .context("Failed to stamp archive schema version")?;
        }
        Some(18) => {
            migrate_v18_to_v19(conn)?;
            migrate_v19_to_v20(conn)?;
            migrate_v20_to_v21(conn)?;
            migrate_v21_to_v22(conn)?;
            migrate_v22_to_v23(conn)?;
            migrate_v23_to_v24(conn)?;
            migrate_v24_to_v25(conn)?;
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(19) => {
            migrate_v19_to_v20(conn)?;
            migrate_v20_to_v21(conn)?;
            migrate_v21_to_v22(conn)?;
            migrate_v22_to_v23(conn)?;
            migrate_v23_to_v24(conn)?;
            migrate_v24_to_v25(conn)?;
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(20) => {
            migrate_v20_to_v21(conn)?;
            migrate_v21_to_v22(conn)?;
            migrate_v22_to_v23(conn)?;
            migrate_v23_to_v24(conn)?;
            migrate_v24_to_v25(conn)?;
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(21) => {
            migrate_v21_to_v22(conn)?;
            migrate_v22_to_v23(conn)?;
            migrate_v23_to_v24(conn)?;
            migrate_v24_to_v25(conn)?;
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(22) => {
            migrate_v22_to_v23(conn)?;
            migrate_v23_to_v24(conn)?;
            migrate_v24_to_v25(conn)?;
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(23) => {
            migrate_v23_to_v24(conn)?;
            migrate_v24_to_v25(conn)?;
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(24) => {
            migrate_v24_to_v25(conn)?;
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(25) => {
            migrate_v25_to_v26(conn)?;
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(26) => {
            migrate_v26_to_v27(conn)?;
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(27) => {
            migrate_v27_to_v28(conn)?;
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(28) => {
            migrate_v28_to_v29(conn)?;
            migrate_v29_to_v30(conn)?;
        }
        Some(29) => migrate_v29_to_v30(conn)?,
        Some(_) => {}
    }
    // Additive migrations run only after a possible rebuild, so they never
    // decode blobs the rebuild is about to discard.
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_global ON sessions(global_id);
         CREATE INDEX IF NOT EXISTS idx_native_links_provider ON native_links(provider, native_id);",
    )
    .context("Failed to index session identity")?;
    // Every record in a v13 archive has been projected (fresh archives and
    // migrations included); the marker lets pattern queries trust the table.
    conn.execute(
        "INSERT INTO archive_meta (key, value) VALUES ('part_text_backfill', '1')
         ON CONFLICT(key) DO NOTHING",
        [],
    )
    .context("Failed to stamp the part text projection")?;
    crate::archive::store::rebuild_postings(conn)?;
    ensure_part_text_session_index(conn)?;
    ensure_session_source_path_index(conn)?;
    Ok(())
}

/// The source-path uniqueness rule applies to native rows only: managed rows
/// carry an empty path, so the old index would collide them. Older archives
/// have the unconditional index until the v29 migration replaces it.
fn ensure_session_source_path_index(conn: &Connection) -> Result<()> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'idx_sessions_source_path'",
            [],
            |row| row.get(0),
        )
        .optional()
        .context("Failed to inspect the session source path index")?;
    if existing
        .as_deref()
        .is_some_and(|sql| sql.contains("WHERE origin"))
    {
        return Ok(());
    }
    conn.execute_batch(
        "DROP INDEX IF EXISTS idx_sessions_source_path;
         CREATE UNIQUE INDEX idx_sessions_source_path
             ON sessions(provider, source_path) WHERE origin = 'native';",
    )
    .context("Failed to index native session source paths")?;
    Ok(())
}

/// v12/v13 archives lack the scope column until their migration runs, so the
/// index is created after migrations rather than in `SCHEMA_SQL`.
fn ensure_part_text_session_index(conn: &Connection) -> Result<()> {
    let has_session_row: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('part_text') WHERE name = 'session_row')",
            [],
            |row| row.get(0),
        )
        .context("Failed to inspect the part text projection")?;
    if has_session_row {
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_part_text_session ON part_text(session_row);",
        )
        .context("Failed to index part text by session")?;
    }
    Ok(())
}

fn migrate_v23_to_v24(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "DROP INDEX IF EXISTS idx_sessions_display;
         DROP INDEX IF EXISTS idx_sessions_provider_display;
         ALTER TABLE sessions DROP COLUMN display_id;",
    )
    .context("Failed to remove the display id column")?;
    conn.execute(
        "INSERT INTO archive_meta (key, value) VALUES ('schema_version', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [24],
    )
    .context("Failed to stamp archive schema version")?;
    Ok(())
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )
    .context("Failed to inspect a schema table")
}

fn table_has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        params![table, column],
        |row| row.get(0),
    )
    .context("Failed to inspect a schema column")
}

fn migrate_v26_to_v27(conn: &Connection) -> Result<()> {
    if table_has_column(conn, "native_links", "content_hash")? {
        conn.execute("ALTER TABLE native_links DROP COLUMN content_hash", [])
            .context("Failed to remove the duplicate native content hash")?;
    }
    conn.execute(
        "UPDATE archive_meta SET value = '27' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v27 schema version")?;
    Ok(())
}

fn migrate_v27_to_v28(conn: &Connection) -> Result<()> {
    if !table_has_column(conn, "sessions", "body_kind")? {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN body_kind TEXT NOT NULL DEFAULT 'events'",
            [],
        )
        .context("Failed to add the session body kind column")?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_captured_records (
             session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
             seq         INTEGER NOT NULL,
             payload     BLOB NOT NULL,
             created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             PRIMARY KEY (session_row, seq)
         ) WITHOUT ROWID;",
    )
    .context("Failed to create the captured record table")?;

    // v27 stored captured records as `SessionEvent::Record` events. Move each
    // such session's records into the dedicated table and mark its body kind;
    // no row is left readable both ways. Reads and writes share one
    // transaction, and only one session's payloads are held in memory at a
    // time, so a large archive and a concurrent writer both stay safe.
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the capture body migration")?;
    let session_rows: Vec<i64> = {
        let mut stmt = tx
            .prepare("SELECT DISTINCT session_row FROM session_events ORDER BY session_row")
            .context("Failed to read legacy session rows")?;
        let rows = stmt
            .query_map([], |row| row.get(0))
            .context("Failed to read legacy session rows")?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("Failed to read legacy session rows")?
    };
    for session_row in session_rows {
        let payloads: Vec<Vec<u8>> = {
            let mut stmt = tx
                .prepare(
                    "SELECT payload FROM session_events
                     WHERE session_row = ?1 ORDER BY seq ASC",
                )
                .context("Failed to read legacy session events")?;
            let rows = stmt
                .query_map([session_row], |row| row.get(0))
                .context("Failed to read legacy session events")?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .context("Failed to read legacy session events")?
        };
        let Some(first) = payloads.first() else {
            continue;
        };
        let mut records: Option<Vec<WorkRecord>> = None;
        match decode_legacy_payload(first) {
            LegacyEventPayload::Record(record) => records = Some(vec![*record]),
            LegacyEventPayload::Other | LegacyEventPayload::Unreadable => {}
        }
        for payload in payloads.iter().skip(1) {
            match decode_legacy_payload(payload) {
                LegacyEventPayload::Record(record) => match &mut records {
                    Some(records) => records.push(*record),
                    None => anyhow::bail!(
                        "session row {session_row} mixes native events with captured records"
                    ),
                },
                LegacyEventPayload::Other | LegacyEventPayload::Unreadable => {
                    if records.is_some() {
                        anyhow::bail!(
                            "session row {session_row} mixes captured records with native events"
                        );
                    }
                }
            }
        }
        let Some(records) = records else {
            // Native (or unreadable) logs stay in the event table. An
            // unreadable log must not block the upgrade; replay reports it
            // when that session is read.
            continue;
        };
        {
            let mut insert = tx
                .prepare(
                    "INSERT OR REPLACE INTO session_captured_records (session_row, seq, payload)
                     VALUES (?1, ?2, ?3)",
                )
                .context("Failed to prepare the captured record insert")?;
            for (index, record) in records.iter().enumerate() {
                let payload =
                    serde_json::to_vec(record).context("Failed to encode a captured record")?;
                insert
                    .execute(params![session_row, index as i64 + 1, payload])
                    .context("Failed to move a captured record")?;
            }
        }
        tx.execute(
            "DELETE FROM session_events WHERE session_row = ?1",
            [session_row],
        )
        .context("Failed to clear migrated session events")?;
        tx.execute(
            "UPDATE sessions SET body_kind = 'captured' WHERE id = ?1",
            [session_row],
        )
        .context("Failed to mark a captured session body")?;
    }
    tx.execute(
        "UPDATE archive_meta SET value = '28' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v28 schema version")?;
    tx.commit()
        .context("Failed to commit the capture body migration")?;
    Ok(())
}

/// One v27 event payload, as far as this migration cares.
enum LegacyEventPayload {
    Record(Box<WorkRecord>),
    Other,
    Unreadable,
}

/// Decode a v27 event payload. `Unreadable` covers bytes that do not parse;
/// those are treated as an opaque native log rather than blocking the upgrade.
fn decode_legacy_payload(payload: &[u8]) -> LegacyEventPayload {
    let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(payload) else {
        return LegacyEventPayload::Unreadable;
    };
    if value.get("kind").and_then(serde_json::Value::as_str) != Some("record") {
        return LegacyEventPayload::Other;
    }
    if let Some(object) = value.as_object_mut() {
        object.remove("kind");
    }
    match serde_json::from_value(value) {
        Ok(record) => LegacyEventPayload::Record(Box::new(record)),
        Err(_) => LegacyEventPayload::Unreadable,
    }
}

fn migrate_v28_to_v29(conn: &Connection) -> Result<()> {
    if !table_has_column(conn, "sessions", "origin")? {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN origin TEXT NOT NULL DEFAULT 'native'",
            [],
        )
        .context("Failed to add the session origin column")?;
    }
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the session origin migration")?;
    // Legacy rows carry their origin in the source path. Classify once, then
    // drop the path itself for managed rows: from here on `origin` is the only
    // source of truth.
    tx.execute_batch(
        "UPDATE sessions SET origin = 'capture' WHERE source_path LIKE 'capture://%';
         UPDATE sessions SET origin = 'archive_fork'
             WHERE source_path LIKE 'archive://%' AND provider <> 'acp';
         UPDATE sessions SET origin = 'import'
             WHERE source_path LIKE 'archive://%' AND provider = 'acp';
         UPDATE sessions SET source_path = '' WHERE origin IN ('archive_fork', 'import');
         DROP INDEX IF EXISTS idx_sessions_source_path;
         CREATE UNIQUE INDEX idx_sessions_source_path
             ON sessions(provider, source_path) WHERE origin = 'native';",
    )
    .context("Failed to classify legacy session origins")?;
    tx.execute(
        "UPDATE archive_meta SET value = '29' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v29 schema version")?;
    tx.commit()
        .context("Failed to commit the session origin migration")?;
    Ok(())
}

/// v30 completes the identity backfill: every session row gets a canonical
/// global id and a native link. The public address is the global id; the
/// provider id is readable only through the link table.
fn migrate_v29_to_v30(conn: &Connection) -> Result<()> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the identity backfill")?;
    let rows: Vec<(i64, String, String, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, provider, session_id, source_path FROM sessions")
            .context("Failed to read legacy session identity")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .context("Failed to read legacy session identity")?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("Failed to read legacy session identity")?
    };
    for (row, provider, native_id, source_path) in rows {
        tx.execute(
            "UPDATE sessions SET global_id = ?2 WHERE id = ?1 AND global_id IS NULL",
            params![
                row,
                crate::record::global_session_id(
                    crate::agents::AgentProvider::parse(&provider).as_ref(),
                    &native_id
                )
            ],
        )
        .context("Failed to backfill a canonical session id")?;
        let path = if source_path.is_empty() {
            None
        } else {
            Some(source_path)
        };
        tx.execute(
            "INSERT OR IGNORE INTO native_links (session_row, provider, native_id, path)
             VALUES (?1, ?2, ?3, ?4)",
            params![row, provider, native_id, path],
        )
        .context("Failed to backfill a native session link")?;
    }
    tx.execute(
        "UPDATE archive_meta SET value = '30' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v30 schema version")?;
    tx.commit()
        .context("Failed to commit the identity backfill")?;
    Ok(())
}

fn migrate_v25_to_v26(conn: &Connection) -> Result<()> {
    conn.execute_batch("DROP INDEX IF EXISTS idx_sessions_canonical;")
        .context("Failed to drop the canonical session index")?;
    if table_has_column(conn, "sessions", "canonical_id")? {
        conn.execute("ALTER TABLE sessions DROP COLUMN canonical_id", [])
            .context("Failed to remove the duplicate canonical session id")?;
    }
    conn.execute(
        "UPDATE archive_meta SET value = '26' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v26 schema version")?;
    Ok(())
}

fn migrate_v24_to_v25(conn: &Connection) -> Result<()> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the session identity migration")?;
    let events_target = table_exists(&tx, "session_events")?
        && table_has_column(&tx, "session_events", "session_row")?;
    let links_target =
        table_exists(&tx, "native_links")? && table_has_column(&tx, "native_links", "session_row")?;
    if !events_target {
        tx.execute_batch(
            "DROP TABLE IF EXISTS session_events_v25;
             CREATE TABLE session_events_v25 (
                 session_row   INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                 seq           INTEGER NOT NULL,
                 event_version INTEGER NOT NULL,
                 payload       BLOB NOT NULL,
                 created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
                 PRIMARY KEY (session_row, seq)
             ) WITHOUT ROWID;
             INSERT INTO session_events_v25 (session_row, seq, event_version, payload, created_at)
             SELECT s.id, e.seq, 1, e.payload, e.created_at
             FROM session_events e
             JOIN sessions s ON s.provider = e.provider AND s.session_id = e.session_id;
             DROP TABLE session_events;
             ALTER TABLE session_events_v25 RENAME TO session_events;",
        )
        .context("Failed to rebuild the session event table")?;
    }
    if !links_target {
        tx.execute_batch(
            "DROP TABLE IF EXISTS native_links_v25;
             CREATE TABLE native_links_v25 (
                 session_row  INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                 provider     TEXT NOT NULL,
                 native_id    TEXT NOT NULL,
                 path         TEXT,
                 updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
                 PRIMARY KEY(session_row, provider),
                 UNIQUE(provider, native_id)
             ) WITHOUT ROWID;
             INSERT INTO native_links_v25 (session_row, provider, native_id, path, updated_at)
             SELECT s.id, n.provider, n.native_id, n.path, n.created_at
             FROM native_links n
             JOIN sessions s ON s.provider = n.provider AND s.session_id = n.session_id;
             DROP TABLE native_links;
             ALTER TABLE native_links_v25 RENAME TO native_links;",
        )
        .context("Failed to rebuild the native link table")?;
    }
    let rows: Vec<(i64, String, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, provider, session_id FROM sessions")
            .context("Failed to read sessions for global ids")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .context("Failed to read sessions for global ids")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read sessions for global ids")?
    };
    for (row, provider, session_id) in rows {
        let global_id = crate::record::global_session_id(
            crate::agents::AgentProvider::parse(&provider).as_ref(),
            &session_id,
        );
        tx.execute(
            "UPDATE sessions SET global_id = ?2 WHERE id = ?1",
            params![row, global_id],
        )
        .context("Failed to backfill a global session id")?;
    }
    tx.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_global ON sessions(global_id);",
    )
    .context("Failed to index global session ids")?;
    tx.execute(
        "UPDATE archive_meta SET value = '25' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v25 schema version")?;
    tx.commit()
        .context("Failed to commit the session identity migration")?;
    Ok(())
}

fn migrate_v18_to_v19(conn: &Connection) -> Result<()> {
    if table_exists(conn, "session_events")?
        && table_has_column(conn, "session_events", "session_row")?
    {
        conn.execute("DROP TABLE session_events", [])
            .context("Failed to clear a target-shaped event table")?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_events (
             session_id TEXT NOT NULL,
             seq        INTEGER NOT NULL,
             payload    BLOB NOT NULL,
             created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             PRIMARY KEY (session_id, seq)
         ) WITHOUT ROWID;",
    )
    .context("Failed to create the session event log")?;
    conn.execute(
        "UPDATE archive_meta SET value = '19' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v19 schema version")?;
    Ok(())
}

/// v20 adds the canonical session → native provider link table.
fn migrate_v19_to_v20(conn: &Connection) -> Result<()> {
    if table_exists(conn, "native_links")? && table_has_column(conn, "native_links", "session_row")?
    {
        conn.execute("DROP TABLE native_links", [])
            .context("Failed to clear a target-shaped native link table")?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS native_links (
             session_id   TEXT NOT NULL,
             provider     TEXT NOT NULL,
             native_id    TEXT NOT NULL,
             path         TEXT,
             content_hash TEXT NOT NULL DEFAULT '',
             created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             PRIMARY KEY(session_id, provider),
             UNIQUE(provider, native_id)
         ) WITHOUT ROWID;",
    )
    .context("Failed to create native session links")?;
    conn.execute(
        "UPDATE archive_meta SET value = '20' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v20 schema version")?;
    Ok(())
}

/// v20 left parent/fork/merge columns that no code reads; drop them.
fn migrate_v20_to_v21(conn: &Connection) -> Result<()> {
    for column in ["parent_id", "fork_seq", "merge_parents", "head_seq"] {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name = ?1)",
                [column],
                |row| row.get(0),
            )
            .context("Failed to inspect unused session columns")?;
        if exists {
            conn.execute(&format!("ALTER TABLE sessions DROP COLUMN {column}"), [])
                .with_context(|| format!("Failed to drop unused session column {column}"))?;
        }
    }
    conn.execute(
        "UPDATE archive_meta SET value = '21' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v21 schema version")?;
    Ok(())
}

/// Records are read from the event log; the payload copy is gone.
fn migrate_v21_to_v22(conn: &Connection) -> Result<()> {
    conn.execute("DROP TABLE IF EXISTS record_payloads", [])
        .context("Failed to drop the duplicate record payload table")?;
    conn.execute(
        "UPDATE archive_meta SET value = '22' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v22 schema version")?;
    Ok(())
}

/// Provider is part of the event-log key: native session ids are only unique
/// within one provider, so `(session_id, seq)` alone can merge two timelines.
fn migrate_v22_to_v23(conn: &Connection) -> Result<()> {
    if table_exists(conn, "session_events")?
        && table_has_column(conn, "session_events", "session_row")?
    {
        conn.execute(
            "UPDATE archive_meta SET value = '23' WHERE key = 'schema_version'",
            [],
        )
        .context("Failed to stamp the v23 schema version")?;
        return Ok(());
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_events_v23 (
             provider   TEXT NOT NULL,
             session_id TEXT NOT NULL,
             seq        INTEGER NOT NULL,
             payload    BLOB NOT NULL,
             created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             PRIMARY KEY (provider, session_id, seq)
         ) WITHOUT ROWID;
         INSERT INTO session_events_v23 (provider, session_id, seq, payload, created_at)
         SELECT s.provider, e.session_id, e.seq, e.payload, e.created_at
         FROM session_events e JOIN sessions s ON s.session_id = e.session_id;
         DROP TABLE session_events;
         ALTER TABLE session_events_v23 RENAME TO session_events;",
    )
    .context("Failed to key session events by provider")?;
    conn.execute(
        "UPDATE archive_meta SET value = '23' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v23 schema version")?;
    Ok(())
}

/// Terminal captures live only in the archive: they have no native source file
/// to re-import, so a destructive rebuild must not drop them silently.
fn capture_session_count(conn: &Connection) -> Result<i64> {
    let has_sessions: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sessions')",
            [],
            |row| row.get(0),
        )
        .context("Failed to inspect archive sessions")?;
    if !has_sessions {
        return Ok(0);
    }
    let has_source_path: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'source_path')",
            [],
            |row| row.get(0),
        )
        .context("Failed to inspect the archive session schema")?;
    if !has_source_path {
        return Ok(0);
    }
    conn.query_row(
        "SELECT COUNT(*) FROM sessions
         WHERE provider = 'terminal' AND source_path LIKE 'capture://%'",
        [],
        |row| row.get(0),
    )
    .context("Failed to count terminal capture sessions")
}

fn stored_schema_version(conn: &Connection) -> Result<Option<i64>> {
    let has_meta: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'archive_meta')",
            [],
            |row| row.get(0),
        )
        .context("Failed to inspect the archive metadata table")?;
    if !has_meta {
        return Ok(None);
    }
    conn.query_row(
        "SELECT value FROM archive_meta WHERE key = 'schema_version'",
        [],
        |row| {
            // `value` is a TEXT-affinity column: SQLite converts an
            // INTEGER write back to TEXT on read, so parse here.
            let text: String = row.get(0)?;
            text.parse::<i64>().map_err(|_| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    "archive schema version is not an integer".into(),
                )
            })
        },
    )
    .optional()
    .context("Failed to read archive schema version")
}

fn migrate_cloud_backed_markers(conn: &Connection) -> Result<()> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'cloud_restored_sessions')",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(());
    }
    conn.execute(
        "UPDATE sessions SET cloud_backed = 1
         WHERE id IN (SELECT session_row FROM cloud_restored_sessions)",
        [],
    )?;
    conn.execute("DROP TABLE cloud_restored_sessions", [])?;
    Ok(())
}

fn ensure_column(conn: &Connection, name: &str, definition: &str) -> Result<()> {
    ensure_table_column(conn, "sessions", name, definition)
}

fn ensure_table_column(conn: &Connection, table: &str, name: &str, definition: &str) -> Result<()> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        params![table, name],
        |row| row.get(0),
    )?;
    if !exists {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {name} {definition}"),
            [],
        )?;
    }
    Ok(())
}

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS archive_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS native_links (
    session_row  INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    provider     TEXT NOT NULL,
    native_id    TEXT NOT NULL,
    path         TEXT,
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(session_row, provider),
    UNIQUE(provider, native_id)
) WITHOUT ROWID;

-- Append-only decoders persist how far they have consumed a source. The
-- decoder version invalidates the offset when a format parser changes.
CREATE TABLE IF NOT EXISTS session_cursors (
    provider        TEXT NOT NULL,
    session_id      TEXT NOT NULL,
    cursor          INTEGER NOT NULL DEFAULT 0,
    decoder_version INTEGER NOT NULL DEFAULT 1,
    updated_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (provider, session_id)
);

-- One row per archived source file. `provider` is the query namespace
-- (`terminal`, `codex`, ...); `session_id` is the stable identity used by
-- upserts; `source_path` anchors the stat-stamp freshness check.
CREATE TABLE IF NOT EXISTS sessions (
    id            INTEGER PRIMARY KEY,
    provider      TEXT NOT NULL,
    session_id    TEXT NOT NULL,
    global_id     TEXT,
    body_kind     TEXT NOT NULL DEFAULT 'events',
    origin        TEXT NOT NULL DEFAULT 'native',
    source_path   TEXT NOT NULL,
    cwd           TEXT,
    cwd_norm      TEXT NOT NULL DEFAULT '',
    workspace_key TEXT NOT NULL DEFAULT '',
    title         TEXT,
    started_at    TEXT,
    ended_at      TEXT,
    record_count  INTEGER NOT NULL DEFAULT 0,
    project       TEXT NOT NULL DEFAULT '',
    starred       INTEGER NOT NULL DEFAULT 0,
    files_fingerprint INTEGER NOT NULL DEFAULT 0,
    content_revision INTEGER NOT NULL DEFAULT 0,
    cloud_backed  INTEGER NOT NULL DEFAULT 0,
    mtime_secs    INTEGER NOT NULL DEFAULT 0,
    mtime_nanos   INTEGER NOT NULL DEFAULT 0,
    size          INTEGER NOT NULL DEFAULT 0,
    synced_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    UNIQUE(provider, session_id)
);
CREATE INDEX IF NOT EXISTS idx_sessions_workspace
    ON sessions(workspace_key);
CREATE INDEX IF NOT EXISTS idx_sessions_mtime
    ON sessions(provider, mtime_secs DESC, mtime_nanos DESC);
-- Embedding refs carry a session id; at least the first 8 characters let
-- orphan probes resolve ownership through an index instead of scanning one
-- provider's sessions per embedding.
CREATE INDEX IF NOT EXISTS idx_sessions_id_prefix
    ON sessions(provider, (substr(session_id, 1, 8)));
-- Append-only conversation facts. `payload` is the serialized SessionEvent;
-- `seq` is the position inside one session timeline.
CREATE TABLE IF NOT EXISTS session_events (
    session_row   INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq           INTEGER NOT NULL,
    event_version INTEGER NOT NULL,
    payload       BLOB NOT NULL,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (session_row, seq)
) WITHOUT ROWID;

-- Capture truth for sessions whose body is captured: the materialized
-- WorkRecords, in ref order. `payload` is the serialized record. A session
-- body is exactly one kind (`sessions.body_kind`); the other table stays empty.
CREATE TABLE IF NOT EXISTS session_captured_records (
    session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq         INTEGER NOT NULL,
    payload     BLOB NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (session_row, seq)
) WITHOUT ROWID;

-- Sessions whose archive rows were removed to reclaim local space while the
-- cloud catalog keeps the encrypted copy. The tombstone survives source
-- reconciliation so a native file that still exists is not re-imported on
-- the next sync. `restore` clears it after the cloud copy is materialized.
CREATE TABLE IF NOT EXISTS offloaded_sessions (
    provider     TEXT NOT NULL,
    session_id   TEXT NOT NULL,
    source_path  TEXT NOT NULL DEFAULT '',
    title        TEXT,
    size_bytes   INTEGER NOT NULL DEFAULT 0,
    offloaded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (provider, session_id)
);

-- Cloud content hashes are expensive (full record decode + canonical JSONL +
-- SHA-256). Cache them keyed by the session row and the source stamp that
-- produced the records; upserts invalidate the row.
CREATE TABLE IF NOT EXISTS cloud_session_cache (
    session_row       INTEGER PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    mtime_secs        INTEGER NOT NULL,
    mtime_nanos       INTEGER NOT NULL,
    size              INTEGER NOT NULL,
    files_fingerprint INTEGER NOT NULL,
    record_count      INTEGER NOT NULL,
    content_revision  INTEGER NOT NULL,
    content_hash      TEXT NOT NULL
);

-- One row per WorkRecord, in ref-index order. `blob` is the full
-- MessagePack record; light loads decode this blob and strip parts in memory.
-- Part text lives inside the blob, so a re-sync that produces identical refs
-- simply replaces rows in place. The terminal/agent kind is not stored: it
-- derives from the record ref.
CREATE TABLE IF NOT EXISTS records (
    id          INTEGER PRIMARY KEY,
    session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    idx         INTEGER NOT NULL,
    title       TEXT NOT NULL,
    started_at  TEXT,
    ended_at    TEXT,
    outcome     TEXT,
    exit_code   INTEGER,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    UNIQUE(session_row, idx)
);
CREATE INDEX IF NOT EXISTS idx_records_ended ON records(ended_at);

-- Record bodies live apart from queryable metadata so metadata scans never
-- walk payload pages.
-- Ranked query cache, keyed by the archive revision so any ingest or
-- deletion invalidates it without touching the cache.
CREATE TABLE IF NOT EXISTS search_cache (
    scope    TEXT NOT NULL,
    query    TEXT NOT NULL,
    max_hits INTEGER NOT NULL,
    revision TEXT NOT NULL,
    hits     TEXT NOT NULL,
    PRIMARY KEY (scope, query, max_hits)
) WITHOUT ROWID;

-- Random-access search projection: one row per query term occurrence, kept
-- transactionally with the records it indexes.
CREATE TABLE IF NOT EXISTS postings (
    term       TEXT NOT NULL,
    record_id  INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
    passage_id INTEGER NOT NULL,
    kind       INTEGER NOT NULL,
    tf         INTEGER NOT NULL,
    len        INTEGER NOT NULL,
    PRIMARY KEY(term, record_id, passage_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_postings_record ON postings(record_id);
-- Per-session rollup of passage counts and token totals: ranked queries read
-- corpus length statistics in O(sessions) instead of scanning every record.
CREATE TABLE IF NOT EXISTS session_kind_stats (
    session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    kind        INTEGER NOT NULL,
    passages    INTEGER NOT NULL,
    tokens      INTEGER NOT NULL,
    PRIMARY KEY(session_row, kind)
) WITHOUT ROWID;

-- Part text projection for regex filters: queries scan text without decoding
-- every record payload. `role`/`target` carry the part kind discriminators.
-- shortcut: text is zstd-compressed per row but still scanned linearly
-- within the scope; upgrade to an FTS5 trigram table when archives pass
-- ~100k records.
CREATE TABLE IF NOT EXISTS part_text (
    record_id   INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
    part_seq    INTEGER NOT NULL,
    session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role        TEXT NOT NULL DEFAULT '',
    target      TEXT NOT NULL DEFAULT '',
    text        BLOB NOT NULL,
    PRIMARY KEY(record_id, part_seq)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS secret_findings (
    session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    occurrences INTEGER NOT NULL,
    PRIMARY KEY (session_row, kind)
);

-- Raw per-call token usage extracted at sync time (Claude and Codex
-- transcripts today). Costs are NOT stored: they are computed at read
-- time from the embedded pricing snapshot, so a pricing refresh re-prices
-- history without touching these rows. `dedup_key` collapses duplicate
-- extraction across re-syncs via the partial unique index.
CREATE TABLE IF NOT EXISTS usage_events (
    id                   INTEGER PRIMARY KEY,
    session_row          INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    model                TEXT NOT NULL DEFAULT '',
    input_tokens         INTEGER NOT NULL DEFAULT 0,
    output_tokens        INTEGER NOT NULL DEFAULT 0,
    cache_read_tokens    INTEGER NOT NULL DEFAULT 0,
    cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
    occurred_at          TEXT,
    dedup_key            TEXT NOT NULL DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_usage_events_dedup
    ON usage_events(session_row, dedup_key) WHERE dedup_key != '';
CREATE INDEX IF NOT EXISTS idx_usage_events_occurred
    ON usage_events(occurred_at);

-- Embeddings are derived from record text and use one current model. Changing
-- model or dimensions clears this derived index before the next query rebuilds
-- it; archived records remain authoritative.
CREATE TABLE IF NOT EXISTS embedding_state (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    model      TEXT NOT NULL,
    dimensions INTEGER NOT NULL
);
-- Keyed by record id so record/session deletion cascades; the display ref is
-- kept as a unique lookup key for semantic queries.
CREATE TABLE IF NOT EXISTS record_embeddings (
    record_id    INTEGER PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE,
    record_ref   TEXT NOT NULL UNIQUE,
    content_hash TEXT NOT NULL,
    vector       BLOB NOT NULL
);

-- Embedding refs carry the display session id (the short, unique prefix that
-- query normalization assigns), while `sessions.session_id` keeps the
-- canonical id. Parse the ref once so health checks and cleanup resolve
-- ownership without assuming the two ids are equal.
CREATE VIEW IF NOT EXISTS embedding_refs AS
SELECT
    record_ref,
    substr(record_ref, 1, instr(record_ref, '/') - 1) AS provider,
    substr(
        record_ref,
        instr(record_ref, '/') + 1,
        CASE
            WHEN instr(substr(record_ref, instr(record_ref, '/') + 1), '/') = 0
                THEN length(record_ref)
            ELSE instr(substr(record_ref, instr(record_ref, '/') + 1), '/') - 1
        END
    ) AS session_ref
FROM record_embeddings;

-- Per-source freshness bookkeeping. Each source advances independently so a
-- single failing file cannot pin every read to a full archive scan.
CREATE TABLE IF NOT EXISTS source_sync (
    source       TEXT PRIMARY KEY,
    synced_at    TEXT NOT NULL,
    next_sync_at TEXT NOT NULL,
    failures     INTEGER NOT NULL DEFAULT 0,
    last_error   TEXT
);

-- Locally forgotten/pruned sessions. The source stamp lets a later sync
-- re-ingest the session only after its native source changes.
CREATE TABLE IF NOT EXISTS ignored_sessions (
    provider    TEXT NOT NULL,
    session_id  TEXT NOT NULL,
    source_path TEXT NOT NULL DEFAULT '',
    stamp_secs  INTEGER NOT NULL DEFAULT 0,
    stamp_nanos INTEGER NOT NULL DEFAULT 0,
    size        INTEGER NOT NULL DEFAULT 0,
    files_fingerprint INTEGER NOT NULL DEFAULT 0,
    ignored_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (provider, session_id)
);

-- User labels for archived sessions. Tags belong to the local archive and
-- disappear with the session when its row is deleted.
CREATE TABLE IF NOT EXISTS session_tags (
    provider    TEXT NOT NULL,
    session_id  TEXT NOT NULL,
    tag         TEXT NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (provider, session_id, tag),
    FOREIGN KEY (provider, session_id) REFERENCES sessions(provider, session_id)
        ON UPDATE CASCADE
        ON DELETE CASCADE
);
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_rebuild_requires_explicit_opt_in() {
        let _guard = crate::test_env_lock();
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, session_id, source_path)
             VALUES ('terminal', 'capture-1', 'capture://capture-1.jsonl')",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE archive_meta SET value = '7' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
        std::env::remove_var("SIVTR_ALLOW_CAPTURE_REBUILD");

        let error = init_schema(&conn).expect_err("captures must block the rebuild");
        assert!(
            format!("{error:#}").contains("capture"),
            "unexpected: {error:#}"
        );

        std::env::set_var("SIVTR_ALLOW_CAPTURE_REBUILD", "1");
        init_schema(&conn).expect("explicit opt-in rebuild");
        std::env::remove_var("SIVTR_ALLOW_CAPTURE_REBUILD");
        let sessions: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            sessions, 0,
            "the opted-in rebuild starts from an empty archive"
        );
    }

    #[test]
    fn open_creates_schema_and_is_reopenable() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        {
            let conn = open().expect("open creates the archive");
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
                .unwrap();
            assert_eq!(count, 0);
        }
        let reopened = open().expect("reopen is idempotent");
        let wal_limit: i64 = reopened
            .query_row("PRAGMA journal_size_limit", [], |row| row.get(0))
            .unwrap();
        assert_eq!(wal_limit, 32 * 1024 * 1024);
        let version: i64 = reopened
            .query_row(
                "SELECT value FROM archive_meta WHERE key = 'schema_version'",
                [],
                |row| {
                    let text: String = row.get(0)?;
                    Ok(text.parse::<i64>().unwrap_or(0))
                },
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn inspection_open_refuses_destructive_upgrade() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let path = db_path();
        std::fs::create_dir_all(path.parent().expect("archive cache dir")).unwrap();
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE archive_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO archive_meta (key, value) VALUES ('schema_version', '3');
             CREATE TABLE sessions (id INTEGER PRIMARY KEY, provider TEXT NOT NULL);
             INSERT INTO sessions (provider) VALUES ('codex');",
        )
        .unwrap();
        drop(old);

        let error = open_for_inspection().expect_err("an old schema must be refused");
        assert!(
            format!("{error:#}").contains("sivtr sync"),
            "unexpected error: {error:#}"
        );
        let check = Connection::open(&path).unwrap();
        let surviving: i64 = check
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(surviving, 1, "inspection must not drop archived rows");
        drop(check);
        std::env::remove_var("SIVTR_HOME");
    }

    #[test]
    fn replaces_the_previous_multi_generation_embedding_index() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let path = db_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create archive cache dir");
        }
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE archive_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO archive_meta (key, value) VALUES ('schema_version', '3');
             CREATE TABLE embedding_generations (
                 id TEXT PRIMARY KEY, model TEXT NOT NULL, dimensions INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE record_embeddings (
                 generation_id TEXT NOT NULL, record_ref TEXT NOT NULL,
                 content_hash TEXT NOT NULL, vector BLOB NOT NULL,
                 PRIMARY KEY (generation_id, record_ref)
             );",
        )
        .unwrap();
        drop(old);

        let conn = open().unwrap();
        let has_generation_id: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('record_embeddings')
                 WHERE name = 'generation_id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let has_embedding_state: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'table' AND name = 'embedding_state'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_generation_id, 0);
        assert_eq!(has_embedding_state, 1);
        std::env::remove_var("SIVTR_HOME");
    }
    #[test]
    fn v24_schema_migrates_session_lifecycle_tables() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_sessions_global;
             DROP TABLE session_events;
             DROP TABLE native_links;
             ALTER TABLE sessions DROP COLUMN global_id;
             CREATE TABLE session_events (
                 provider TEXT NOT NULL,
                 session_id TEXT NOT NULL,
                 seq INTEGER NOT NULL,
                 payload BLOB NOT NULL,
                 created_at TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY (provider, session_id, seq)
             ) WITHOUT ROWID;
             CREATE TABLE native_links (
                 session_id TEXT NOT NULL,
                 provider TEXT NOT NULL,
                 native_id TEXT NOT NULL,
                 path TEXT,
                 content_hash TEXT NOT NULL DEFAULT '',
                 created_at TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY(session_id, provider),
                 UNIQUE(provider, native_id)
             ) WITHOUT ROWID;
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('claude', 's1', 'memory://s1');
             INSERT INTO session_events (provider, session_id, seq, payload)
                 VALUES ('claude', 's1', 1, X'7B7D');
             INSERT INTO native_links (session_id, provider, native_id, path, content_hash)
                 VALUES ('s1', 'claude', 'native-1', '/tmp/native-1', 'hash');
             UPDATE archive_meta SET value = '24' WHERE key = 'schema_version';",
        )
        .unwrap();
        init_schema(&conn).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM archive_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, "30");
        let global: String = conn
            .query_row(
                "SELECT global_id FROM sessions WHERE session_id = 's1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!global.is_empty());
        let events: i64 = conn
            .query_row("SELECT COUNT(*) FROM session_events", [], |row| row.get(0))
            .unwrap();
        let links: i64 = conn
            .query_row("SELECT COUNT(*) FROM native_links", [], |row| row.get(0))
            .unwrap();
        assert_eq!(events, 1);
        assert_eq!(links, 1);
        let event_columns: i64 = conn
            .query_row("SELECT COUNT(*) FROM pragma_table_info('session_events') WHERE name = 'session_row'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(event_columns, 1);
    }
    #[test]
    fn v19_without_native_links_migrates_to_v25() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_sessions_global;
             DROP TABLE native_links;
             DROP TABLE session_events;
             CREATE TABLE session_events (
                 session_id TEXT NOT NULL,
                 seq INTEGER NOT NULL,
                 payload BLOB NOT NULL,
                 created_at TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY (session_id, seq)
             ) WITHOUT ROWID;
             ALTER TABLE sessions DROP COLUMN global_id;
             ALTER TABLE sessions ADD COLUMN display_id TEXT NOT NULL DEFAULT '';
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('claude', 's1', 'memory://s1');
             UPDATE archive_meta SET value = '19' WHERE key = 'schema_version';",
        )
        .unwrap();
        let payload = br#"{"kind":"message","role":"user","text":"hi"}"#.to_vec();
        conn.execute(
            "INSERT INTO session_events (session_id, seq, payload) VALUES ('s1', 1, ?1)",
            [payload],
        )
        .unwrap();
        init_schema(&conn).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM archive_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, "30");
        let events: i64 = conn
            .query_row("SELECT COUNT(*) FROM session_events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(events, 1);
        let links: i64 = conn
            .query_row("SELECT COUNT(*) FROM native_links", [], |row| row.get(0))
            .unwrap();
        assert_eq!(links, 1, "the v30 backfill links every session row");
    }

    #[test]
    fn v24_legacy_native_links_resolve_one_owner() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute_batch(
            "DROP TABLE native_links;
             CREATE TABLE native_links (
                 session_id TEXT NOT NULL,
                 provider TEXT NOT NULL,
                 native_id TEXT NOT NULL,
                 path TEXT,
                 content_hash TEXT NOT NULL DEFAULT '',
                 created_at TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY(session_id, provider),
                 UNIQUE(provider, native_id)
             ) WITHOUT ROWID;
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('claude', 's1', 'memory://claude-s1');
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('codex', 's1', 'memory://codex-s1');
             INSERT INTO native_links (session_id, provider, native_id, path, content_hash)
                 VALUES ('s1', 'claude', 'native-1', '/tmp/native-1', 'hash');
             UPDATE archive_meta SET value = '24' WHERE key = 'schema_version';",
        )
        .unwrap();
        init_schema(&conn).unwrap();
        let rows: Vec<(String, String)> = {
            let mut stmt = conn
                .prepare("SELECT s.provider, n.native_id FROM native_links n JOIN sessions s ON s.id = n.session_row")
                .unwrap();
            let mapped = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap();
            mapped.collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        assert_eq!(
            rows,
            vec![
                ("claude".to_string(), "native-1".to_string()),
                ("codex".to_string(), "s1".to_string()),
            ]
        );
    }

    fn downgrade_events_to_v27(conn: &Connection) {
        conn.execute_batch(
            "DROP TABLE session_captured_records;
             ALTER TABLE sessions DROP COLUMN body_kind;
             UPDATE archive_meta SET value = '27' WHERE key = 'schema_version';",
        )
        .unwrap();
    }

    #[test]
    fn v27_unreadable_native_event_does_not_block_the_upgrade() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, session_id, source_path)
             VALUES ('claude', 'native-corrupt', '/repo/native.jsonl')",
            [],
        )
        .unwrap();
        let row = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO session_events (session_row, seq, event_version, payload)
             VALUES (?1, 1, 1, X'00')",
            [row],
        )
        .unwrap();
        downgrade_events_to_v27(&conn);

        init_schema(&conn).expect("a corrupt native log must not block the upgrade");
        let kind: String = conn
            .query_row(
                "SELECT body_kind FROM sessions WHERE id = ?1",
                [row],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kind, "events");
        let events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM session_events WHERE session_row = ?1",
                [row],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(events, 1, "the unreadable payload stays where it was");
    }

    #[test]
    fn v27_mixed_native_then_captured_log_is_rejected() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, session_id, source_path)
             VALUES ('claude', 'mixed', '/repo/mixed.jsonl')",
            [],
        )
        .unwrap();
        let row = conn.last_insert_rowid();
        let message = serde_json::json!({
            "kind": "message",
            "role": "user",
            "text": "hello",
            "at": null
        });
        let record = crate::test_fixtures::terminal_record("mixed", 1, "captured", "body");
        let mut record_value = serde_json::to_value(record).unwrap();
        record_value
            .as_object_mut()
            .unwrap()
            .insert("kind".into(), serde_json::Value::from("record"));
        conn.execute(
            "INSERT INTO session_events (session_row, seq, event_version, payload)
             VALUES (?1, 1, 1, ?2), (?1, 2, 1, ?3)",
            params![
                row,
                serde_json::to_vec(&message).unwrap(),
                serde_json::to_vec(&record_value).unwrap()
            ],
        )
        .unwrap();
        downgrade_events_to_v27(&conn);

        let error = init_schema(&conn).expect_err("mixed logs must be rejected");
        assert!(
            format!("{error:#}").contains("mixes"),
            "unexpected: {error:#}"
        );
    }

    #[test]
    fn v27_captured_events_move_to_captured_records() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, session_id, source_path)
             VALUES ('terminal', 'capture-1', 'capture://capture-1.jsonl')",
            [],
        )
        .unwrap();
        let row = conn.last_insert_rowid();
        let first = crate::test_fixtures::terminal_record("capture", 1, "first", "one");
        let second = crate::test_fixtures::terminal_record("capture", 2, "second", "two");
        let mut insert = conn
            .prepare(
                "INSERT INTO session_events (session_row, seq, event_version, payload)
                 VALUES (?1, ?2, 1, ?3)",
            )
            .unwrap();
        for (index, record) in [&first, &second].into_iter().enumerate() {
            let mut value = serde_json::to_value(record).unwrap();
            value
                .as_object_mut()
                .unwrap()
                .insert("kind".into(), serde_json::Value::from("record"));
            insert
                .execute(params![
                    row,
                    index as i64 + 1,
                    serde_json::to_vec(&value).unwrap()
                ])
                .unwrap();
        }
        drop(insert);

        // Shape the archive like a v27 database: no captured table, no body
        // kind column.
        conn.execute_batch(
            "DROP TABLE session_captured_records;
             ALTER TABLE sessions DROP COLUMN body_kind;
             UPDATE archive_meta SET value = '27' WHERE key = 'schema_version';",
        )
        .unwrap();

        init_schema(&conn).unwrap();

        let kind: String = conn
            .query_row(
                "SELECT body_kind FROM sessions WHERE id = ?1",
                [row],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kind, "captured");
        let events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM session_events WHERE session_row = ?1",
                [row],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(events, 0, "captured records must not remain as events");
        let stored: Vec<crate::record::WorkRecord> = {
            let mut stmt = conn
                .prepare(
                    "SELECT payload FROM session_captured_records
                     WHERE session_row = ?1 ORDER BY seq",
                )
                .unwrap();
            let rows = stmt
                .query_map([row], |row| row.get::<_, Vec<u8>>(0))
                .unwrap();
            rows.map(|payload| serde_json::from_slice(&payload.unwrap()).unwrap())
                .collect()
        };
        assert_eq!(stored, vec![first, second]);
        let version: String = conn
            .query_row(
                "SELECT value FROM archive_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, "30");
    }

    #[test]
    fn v28_classifies_legacy_origin_paths() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('terminal', 'cap', 'capture://cap.jsonl');
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('claude', 'fork', 'archive://fork');
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('acp', 'imported', 'archive://imported');
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('claude', 'native', '/repo/native.jsonl');",
        )
        .unwrap();

        // Shape the archive like v28: unconditional path index, no origin.
        conn.execute_batch(
            "DROP INDEX idx_sessions_source_path;
             CREATE UNIQUE INDEX idx_sessions_source_path
                 ON sessions(provider, source_path);
             ALTER TABLE sessions DROP COLUMN origin;
             UPDATE archive_meta SET value = '28' WHERE key = 'schema_version';",
        )
        .unwrap();

        init_schema(&conn).unwrap();

        let rows: Vec<(String, String, String)> = {
            let mut stmt = conn
                .prepare("SELECT session_id, origin, source_path FROM sessions ORDER BY id")
                .unwrap();
            let mapped = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .unwrap();
            mapped.collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        assert_eq!(
            rows,
            vec![
                ("cap".into(), "capture".into(), "capture://cap.jsonl".into()),
                ("fork".into(), "archive_fork".into(), "".into()),
                ("imported".into(), "import".into(), "".into()),
                (
                    "native".into(),
                    "native".into(),
                    "/repo/native.jsonl".into()
                ),
            ]
        );
        let index_sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'idx_sessions_source_path'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(index_sql.contains("WHERE origin"), "{index_sql}");
        let version: String = conn
            .query_row(
                "SELECT value FROM archive_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, "30");
    }

    #[test]
    fn v29_backfills_canonical_ids_and_native_links() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO sessions (provider, session_id, source_path, global_id)
             VALUES ('claude', 'legacy-1', '/repo/legacy.jsonl', NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE archive_meta SET value = '29' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();

        init_schema(&conn).unwrap();

        let (global, linked): (Option<String>, String) = conn
            .query_row(
                "SELECT s.global_id,
                        (SELECT n.native_id FROM native_links n
                          WHERE n.session_row = s.id AND n.provider = s.provider)
                 FROM sessions s WHERE s.session_id = 'legacy-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            global.as_deref(),
            Some(
                crate::record::global_session_id(
                    Some(&crate::agents::AgentProvider::Claude),
                    "legacy-1"
                )
                .as_str()
            )
        );
        assert_eq!(linked, "legacy-1");
        let version: String = conn
            .query_row(
                "SELECT value FROM archive_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, "30");
    }
}
