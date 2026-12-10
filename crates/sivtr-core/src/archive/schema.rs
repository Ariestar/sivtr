//! Archive database location, connection setup, and schema.

use std::path::PathBuf;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

/// Archive schema version. Bump when a release changes the table layout in a
/// way older rows cannot serve; the store then rebuilds from native sources
/// on the next sync (the archive is derived state, so a rebuild is safe).
pub const SCHEMA_VERSION: i64 = 19;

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
    ensure_column(conn, "canonical_id", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(conn, "display_id", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(conn, "parent_id", "TEXT")?;
    ensure_column(conn, "fork_seq", "INTEGER")?;
    ensure_column(conn, "merge_parents", "TEXT")?;
    ensure_column(conn, "head_seq", "INTEGER NOT NULL DEFAULT 0")?;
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
        Some(version) if version < 8 => {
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
        Some(version) if version < SCHEMA_VERSION => {
            let mut version = version;
            while version < SCHEMA_VERSION {
                match version {
                    8 => migrate_v8_to_v9(conn)?,
                    9 => migrate_v9_to_v10(conn)?,
                    10 => migrate_v10_to_v11(conn)?,
                    11 => migrate_v11_to_v12(conn)?,
                    12 => migrate_v12_to_v13(conn)?,
                    13 => migrate_v13_to_v14(conn)?,
                    14 => migrate_v14_to_v15(conn)?,
                    15 => migrate_v15_to_v16(conn)?,
                    16 => migrate_v16_to_v17(conn)?,
                    17 => migrate_v17_to_v18(conn)?,
                    18 => migrate_v18_to_v19(conn)?,
                    other => anyhow::bail!(
                        "no migration path from archive schema v{other}; run `sivtr sync` to rebuild"
                    ),
                }
                version += 1;
            }
        }
        Some(_) => {}
    }
    // Additive migrations run only after a possible rebuild, so they never
    // decode blobs the rebuild is about to discard.
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_sessions_canonical
             ON sessions(provider, canonical_id);",
    )
    .context("Failed to index canonical session ids")?;
    backfill_record_durations(conn)?;
    backfill_canonical_session_ids(conn)?;
    backfill_display_ids(conn)?;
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

/// v8 stored record bodies in the `records` table. Move them into
/// `record_payloads` and rebuild `records` without the blob columns while
/// preserving every row id, session, star, and tag.
fn migrate_v8_to_v9(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE records_v9 (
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
         INSERT INTO records_v9 (id, session_row, idx, title, started_at, ended_at,
                                 outcome, exit_code, duration_ms)
         SELECT id, session_row, idx, title, started_at, ended_at,
                outcome, exit_code, duration_ms
         FROM records;
         CREATE TEMP TABLE record_payload_tmp AS
             SELECT id, blob, blob_light FROM records;
         DROP TABLE IF EXISTS record_payloads;
         DROP TABLE records;
         ALTER TABLE records_v9 RENAME TO records;
         CREATE INDEX idx_records_ended ON records(ended_at);
         CREATE TABLE record_payloads (
             record_id    INTEGER PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE,
             codec        TEXT NOT NULL,
             full         BLOB NOT NULL,
             light        BLOB NOT NULL,
             content_hash TEXT NOT NULL DEFAULT ''
         );
         INSERT INTO record_payloads (record_id, codec, full, light, content_hash)
         SELECT id, 'msgpack', blob, blob_light, '' FROM record_payload_tmp;
         DROP TABLE record_payload_tmp;",
    )
    .context("Failed to migrate record payloads to schema v9")?;
    conn.execute(
        "UPDATE archive_meta SET value = ?1 WHERE key = 'schema_version'",
        [9],
    )
    .context("Failed to stamp the v9 schema version")?;
    Ok(())
}
/// v9 maintained a `term_df` table on every ingest but no query ever read it.
/// Drop the derived table; postings stay the single source of document
/// frequencies.
fn migrate_v9_to_v10(conn: &Connection) -> Result<()> {
    conn.execute_batch("DROP TABLE IF EXISTS term_df;")
        .context("Failed to drop the unused term frequency table")?;
    conn.execute(
        "UPDATE archive_meta SET value = '10' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v10 schema version")?;
    Ok(())
}

/// v10 carried `idx_records_session`, already covered by the UNIQUE
/// (session_row, idx) constraint on the same table.
fn migrate_v10_to_v11(conn: &Connection) -> Result<()> {
    conn.execute_batch("DROP INDEX IF EXISTS idx_records_session;")
        .context("Failed to drop the redundant record session index")?;
    conn.execute(
        "UPDATE archive_meta SET value = '11' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v11 schema version")?;
    Ok(())
}

/// v11 aggregated corpus statistics by scanning every record on each ranked
/// query. Roll the same numbers up per session once; queries then sum sessions.
fn migrate_v11_to_v12(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_kind_stats (
             session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
             kind        INTEGER NOT NULL,
             passages    INTEGER NOT NULL,
             tokens      INTEGER NOT NULL,
             PRIMARY KEY(session_row, kind)
         ) WITHOUT ROWID;
         DELETE FROM session_kind_stats;
         INSERT INTO session_kind_stats (session_row, kind, passages, tokens)
             SELECT r.session_row, k.kind, SUM(k.passages), SUM(k.tokens)
             FROM record_kind_stats k
             JOIN records r ON r.id = k.record_id
             GROUP BY r.session_row, k.kind;",
    )
    .context("Failed to roll up per-session kind statistics")?;
    conn.execute(
        "UPDATE archive_meta SET value = '12' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v12 schema version")?;
    Ok(())
}

/// v12 decoded every record payload for pattern queries. Project each part's
/// text once so those queries scan text without touching the blobs.
fn migrate_v12_to_v13(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS part_text;
         CREATE TABLE part_text (
             record_id   INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
             part_seq    INTEGER NOT NULL,
             session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
             role        TEXT NOT NULL DEFAULT '',
             target      TEXT NOT NULL DEFAULT '',
             text        BLOB NOT NULL,
             PRIMARY KEY(record_id, part_seq)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS idx_part_text_session ON part_text(session_row);",
    )
    .context("Failed to create the part text projection")?;
    backfill_part_text(conn)?;
    conn.execute(
        "INSERT INTO archive_meta (key, value) VALUES ('part_text_backfill', '1')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [],
    )
    .context("Failed to stamp the part text projection")?;
    conn.execute(
        "UPDATE archive_meta SET value = '13' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v13 schema version")?;
    Ok(())
}

/// Rebuild the part-text projection from every stored payload.
fn backfill_part_text(conn: &Connection) -> Result<()> {
    let rows: Vec<(i64, i64, Vec<u8>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT r.id, r.session_row, p.full FROM records r
                 JOIN record_payloads p ON p.record_id = r.id",
            )
            .context("Failed to prepare the part text backfill")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .context("Failed to read records for the part text backfill")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read records for the part text backfill")?
    };
    for (id, session_row, blob) in rows {
        match rmp_serde::from_slice::<crate::record::WorkRecord>(&blob) {
            Ok(record) => crate::archive::store::index_part_text(conn, id, session_row, &record)?,
            Err(error) => crate::diagnostics::warn(format!(
                "skipped corrupt record {id} during the part text backfill: {error}"
            )),
        }
    }
    Ok(())
}

/// v13 ranked-cache rows stored only ids and references; v14 also stores the
/// score, so clear the derived cache and index the display-id probe.
fn migrate_v13_to_v14(conn: &Connection) -> Result<()> {
    let has_session_row: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('part_text') WHERE name = 'session_row')",
            [],
            |row| row.get(0),
        )
        .context("Failed to inspect the part text projection")?;
    if !has_session_row {
        // v13 shipped without the scope column; rebuild the derived table.
        conn.execute_batch(
            "DROP TABLE IF EXISTS part_text;
             CREATE TABLE part_text (
                 record_id   INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
                 part_seq    INTEGER NOT NULL,
                 session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                 role        TEXT NOT NULL DEFAULT '',
                 target      TEXT NOT NULL DEFAULT '',
                 text        TEXT NOT NULL,
                 PRIMARY KEY(record_id, part_seq)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS idx_part_text_session ON part_text(session_row);",
        )
        .context("Failed to rebuild the part text projection")?;
        backfill_part_text(conn)?;
    }
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_sessions_provider_display
             ON sessions(provider, display_id);
         DELETE FROM search_cache;",
    )
    .context("Failed to prepare the v14 cache and display index")?;
    let blobs: Vec<(i64, Vec<u8>)> = {
        let mut stmt = conn
            .prepare("SELECT record_id, full FROM record_payloads WHERE content_hash = ''")
            .context("Failed to prepare the content hash backfill")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .context("Failed to read payloads for the content hash backfill")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read payloads for the content hash backfill")?
    };
    let mut update = conn
        .prepare("UPDATE record_payloads SET content_hash = ?2 WHERE record_id = ?1")
        .context("Failed to prepare the content hash update")?;
    for (id, blob) in blobs {
        update
            .execute(params![id, crate::archive::store::payload_hash(&blob)])
            .context("Failed to backfill a record content hash")?;
    }
    drop(update);
    conn.execute(
        "UPDATE archive_meta SET value = '14' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v14 schema version")?;
    Ok(())
}

/// v14 kept per-record kind counters only to roll them up per session. The
/// session rollup now updates by delta, so the per-record table is dead.
fn migrate_v14_to_v15(conn: &Connection) -> Result<()> {
    conn.execute_batch("DROP TABLE IF EXISTS record_kind_stats;")
        .context("Failed to drop the per-record kind stats")?;
    conn.execute(
        "UPDATE archive_meta SET value = '15' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v15 schema version")?;
    Ok(())
}

/// v15 stored a second, stripped copy of every record for light loads. The
/// loader now strips parts in memory, so the duplicated column is dead.
fn migrate_v15_to_v16(conn: &Connection) -> Result<()> {
    let has_light: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('record_payloads') WHERE name = 'light')",
            [],
            |row| row.get(0),
        )
        .context("Failed to inspect the record payloads schema")?;
    if has_light {
        conn.execute_batch("ALTER TABLE record_payloads DROP COLUMN light;")
            .context("Failed to drop the duplicated light payload column")?;
    }
    conn.execute(
        "UPDATE archive_meta SET value = '16' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v16 schema version")?;
    Ok(())
}

/// v16 stored part text as plain TEXT. Compress it per row; rows already
/// written by the current writer are BLOB and must not be compressed twice.
fn migrate_v16_to_v17(conn: &Connection) -> Result<()> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the part text compression")?;
    tx.execute_batch(
        "CREATE TABLE part_text_v17 (
             record_id   INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
             part_seq    INTEGER NOT NULL,
             session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
             role        TEXT NOT NULL DEFAULT '',
             target      TEXT NOT NULL DEFAULT '',
             text        BLOB NOT NULL,
             PRIMARY KEY(record_id, part_seq)
         ) WITHOUT ROWID;",
    )
    .context("Failed to create the compressed part text table")?;
    let rows: Vec<(i64, i64, i64, String, String, rusqlite::types::Value)> = {
        let mut stmt = tx
            .prepare(
                "SELECT record_id, part_seq, session_row, role, target, text
                 FROM part_text",
            )
            .context("Failed to prepare the part text compression")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })
            .context("Failed to read part text for compression")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read part text for compression")?
    };
    let mut insert = tx
        .prepare(
            "INSERT INTO part_text_v17
             (record_id, part_seq, session_row, role, target, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .context("Failed to prepare compressed part text")?;
    for (record_id, part_seq, session_row, role, target, text) in rows {
        let blob = match text {
            rusqlite::types::Value::Text(text) => crate::archive::store::compress_text(&text)?,
            rusqlite::types::Value::Blob(blob) => blob,
            _ => anyhow::bail!("part text has an unsupported storage class"),
        };
        insert
            .execute(params![
                record_id,
                part_seq,
                session_row,
                role,
                target,
                blob
            ])
            .context("Failed to write compressed part text")?;
    }
    drop(insert);
    tx.execute_batch(
        "DROP TABLE part_text;
         ALTER TABLE part_text_v17 RENAME TO part_text;
         CREATE INDEX IF NOT EXISTS idx_part_text_session ON part_text(session_row);",
    )
    .context("Failed to replace the part text projection")?;
    tx.execute(
        "UPDATE archive_meta SET value = '17' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v17 schema version")?;
    tx.commit()
        .context("Failed to commit the part text compression")?;
    Ok(())
}

/// v17 keyed embeddings by display ref without a foreign key. Re-key them by
/// record id (cascade on delete) while keeping the ref as a lookup key.
fn migrate_v17_to_v18(conn: &Connection) -> Result<()> {
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the embedding re-key")?;
    let sessions: Vec<(i64, String, String, String, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, provider, session_id, canonical_id, display_id FROM sessions")
            .context("Failed to read sessions for the embedding re-key")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .context("Failed to read sessions for the embedding re-key")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read sessions for the embedding re-key")?
    };
    let mut by_session = std::collections::HashMap::new();
    let mut by_canonical = std::collections::HashMap::new();
    let mut by_display = std::collections::HashMap::new();
    for (row, provider, session_id, canonical_id, display_id) in sessions {
        by_session.insert((provider.clone(), session_id), row);
        if !canonical_id.is_empty() {
            by_canonical.insert((provider.clone(), canonical_id), row);
        }
        if !display_id.is_empty() {
            by_display.insert((provider, display_id), row);
        }
    }
    let records: std::collections::HashMap<(i64, i64), i64> = {
        let mut stmt = tx
            .prepare("SELECT id, session_row, idx FROM records")
            .context("Failed to read records for the embedding re-key")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .context("Failed to read records for the embedding re-key")?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("Failed to read records for the embedding re-key")?
            .into_iter()
            .map(|(id, session_row, idx)| ((session_row, idx), id))
            .collect()
    };
    let embeddings: Vec<(String, String, Vec<u8>)> = {
        let mut stmt = tx
            .prepare("SELECT record_ref, content_hash, vector FROM record_embeddings")
            .context("Failed to read embeddings for the re-key")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .context("Failed to read embeddings for the re-key")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read embeddings for the re-key")?
    };
    tx.execute_batch(
        "ALTER TABLE record_embeddings RENAME TO record_embeddings_old;
         CREATE TABLE record_embeddings (
             record_id    INTEGER PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE,
             record_ref   TEXT NOT NULL UNIQUE,
             content_hash TEXT NOT NULL,
             vector       BLOB NOT NULL
         );",
    )
    .context("Failed to recreate the embedding table")?;
    let mut insert = tx
        .prepare(
            "INSERT INTO record_embeddings (record_id, record_ref, content_hash, vector)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(record_ref) DO NOTHING",
        )
        .context("Failed to prepare the embedding re-key")?;
    for (record_ref, hash, vector) in embeddings {
        let Ok(reference) = record_ref.parse::<crate::record::WorkRef>() else {
            continue;
        };
        let provider = reference.path.namespace().to_string();
        let session = reference.path.session().to_string();
        let idx = reference.path.index() as i64;
        let session_row = by_display
            .get(&(provider.clone(), session.clone()))
            .or_else(|| by_canonical.get(&(provider.clone(), session.clone())))
            .or_else(|| by_session.get(&(provider, session)));
        let Some(session_row) = session_row else {
            continue;
        };
        let Some(record_id) = records.get(&(*session_row, idx)) else {
            continue;
        };
        insert
            .execute(params![record_id, record_ref, hash, vector])
            .context("Failed to re-key an embedding")?;
    }
    drop(insert);
    tx.execute_batch("DROP TABLE record_embeddings_old;")
        .context("Failed to drop the old embedding table")?;
    tx.execute(
        "UPDATE archive_meta SET value = '18' WHERE key = 'schema_version'",
        [],
    )
    .context("Failed to stamp the v18 schema version")?;
    tx.commit()
        .context("Failed to commit the embedding re-key")?;
    Ok(())
}

/// v19 adds the append-only session event log and session-level lineage.
fn migrate_v18_to_v19(conn: &Connection) -> Result<()> {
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

/// Populate the new `records.duration_ms` column once, so stats never has to
/// decode record blobs again.
fn backfill_record_durations(conn: &Connection) -> Result<()> {
    const KEY: &str = "record_duration_backfill";
    let has_marker: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_meta WHERE key = ?1)",
            params![KEY],
            |row| row.get(0),
        )
        .context("Failed to read the record duration backfill marker")?;
    if has_marker {
        return Ok(());
    }
    let rows: Vec<(i64, Vec<u8>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT r.id, p.full FROM records r
                 JOIN record_payloads p ON p.record_id = r.id
                 WHERE r.duration_ms = 0",
            )
            .context("Failed to prepare the record duration backfill")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .context("Failed to read records for the duration backfill")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read records for the duration backfill")?
    };
    for (id, blob) in rows {
        let record = match rmp_serde::from_slice::<crate::record::WorkRecord>(&blob) {
            Ok(record) => record,
            Err(error) => {
                crate::diagnostics::warn(format!(
                    "skipped corrupt record {id} during duration backfill: {error}"
                ));
                continue;
            }
        };
        if let Some(duration) = record.time.duration_ms {
            let duration = i64::try_from(duration).unwrap_or(i64::MAX);
            conn.execute(
                "UPDATE records SET duration_ms = ?2 WHERE id = ?1",
                params![id, duration],
            )
            .context("Failed to store a backfilled record duration")?;
        }
    }
    conn.execute(
        "INSERT INTO archive_meta (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY],
    )
    .context("Failed to mark the record duration backfill")?;
    Ok(())
}

/// Backfill the canonical session id (the id records and work refs carry)
/// once, so exact refs resolve without listing the provider.
fn backfill_canonical_session_ids(conn: &Connection) -> Result<()> {
    const KEY: &str = "canonical_id_backfill";
    let done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_meta WHERE key = ?1)",
            params![KEY],
            |row| row.get(0),
        )
        .context("Failed to read the canonical id backfill marker")?;
    if done {
        return Ok(());
    }
    let rows: Vec<(i64, Vec<u8>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT r.session_row, p.full FROM records r
                 JOIN record_payloads p ON p.record_id = r.id
                 WHERE r.session_row IN (SELECT id FROM sessions WHERE canonical_id = '')
                 ORDER BY r.session_row, r.idx",
            )
            .context("Failed to prepare the canonical id backfill")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .context("Failed to read records for the canonical id backfill")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read records for the canonical id backfill")?
    };
    let mut updated = std::collections::HashSet::new();
    for (session_row, blob) in rows {
        if !updated.insert(session_row) {
            continue;
        }
        let record = match rmp_serde::from_slice::<crate::record::WorkRecord>(&blob) {
            Ok(record) => record,
            Err(error) => {
                crate::diagnostics::warn(format!(
                    "skipped corrupt session row {session_row} during canonical id backfill: {error}"
                ));
                continue;
            }
        };
        let Some(canonical_id) = record.session.canonical_id else {
            continue;
        };
        conn.execute(
            "UPDATE sessions SET canonical_id = ?2 WHERE id = ?1",
            params![session_row, canonical_id],
        )
        .context("Failed to store a backfilled canonical session id")?;
    }
    conn.execute(
        "INSERT INTO archive_meta (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY],
    )
    .context("Failed to mark the canonical id backfill")?;
    Ok(())
}

/// Freeze one display id per session: the shortest canonical prefix that is
/// unique inside its provider/workspace scope. Existing rows are assigned
/// once; new sessions extend on collision and never rename old ones.
fn backfill_display_ids(conn: &Connection) -> Result<()> {
    const KEY: &str = "display_id_backfill";
    let done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_meta WHERE key = ?1)",
            params![KEY],
            |row| row.get(0),
        )
        .context("Failed to read the display id backfill marker")?;
    if done {
        return Ok(());
    }
    // One transaction: allocation, index creation and the marker commit
    // together, so an interrupted backfill never leaves duplicate ids behind.
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the display id backfill")?;
    let raced: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_meta WHERE key = ?1)",
            params![KEY],
            |row| row.get(0),
        )
        .context("Failed to re-check the display id backfill marker")?;
    if raced {
        return Ok(());
    }
    let rows: Vec<(i64, String, String, String, String, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, provider, workspace_key, canonical_id, session_id, display_id
                 FROM sessions ORDER BY id",
            )
            .context("Failed to prepare the display id backfill")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })
            .context("Failed to read sessions for the display id backfill")?;
        rows.collect::<std::result::Result<_, _>>()
            .context("Failed to read sessions for the display id backfill")?
    };
    let mut used: std::collections::HashMap<String, std::collections::HashSet<String>> =
        std::collections::HashMap::new();
    let mut canonical_display: std::collections::HashMap<(String, String), String> =
        std::collections::HashMap::new();
    for (id, provider, _workspace_key, canonical_id, session_id, display_id) in rows {
        let scope = provider.clone();
        if !display_id.is_empty() {
            used.entry(scope.clone())
                .or_default()
                .insert(display_id.clone());
            if !canonical_id.is_empty() {
                canonical_display.insert((provider, canonical_id.clone()), display_id);
            }
            continue;
        }
        let key = (provider.clone(), canonical_id.clone());
        let display = if let Some(existing) = canonical_display.get(&key) {
            existing.clone()
        } else {
            let displays = used.entry(scope).or_default();
            let base = crate::workspace::display_id_base(&canonical_id, &session_id);
            let display = crate::workspace::unique_session_prefix(base, |candidate| {
                Ok(displays.contains(candidate))
            })?;
            displays.insert(display.clone());
            if !canonical_id.is_empty() {
                canonical_display.insert(key, display.clone());
            }
            display
        };
        tx.execute(
            "UPDATE sessions SET display_id = ?2 WHERE id = ?1",
            params![id, display],
        )
        .context("Failed to store a backfilled display id")?;
    }
    tx.execute_batch(
        "DROP INDEX IF EXISTS idx_sessions_display;
         CREATE INDEX IF NOT EXISTS idx_sessions_display
             ON sessions(provider, workspace_key, display_id);",
    )
    .context("Failed to index display ids")?;
    tx.execute(
        "INSERT INTO archive_meta (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY],
    )
    .context("Failed to mark the display id backfill")?;
    tx.commit()
        .context("Failed to commit the display id backfill")?;
    Ok(())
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
    canonical_id  TEXT NOT NULL DEFAULT '',
    display_id    TEXT NOT NULL DEFAULT '',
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
CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_source_path
    ON sessions(provider, source_path);
CREATE INDEX IF NOT EXISTS idx_sessions_workspace
    ON sessions(workspace_key);
CREATE INDEX IF NOT EXISTS idx_sessions_mtime
    ON sessions(provider, mtime_secs DESC, mtime_nanos DESC);
-- Embedding refs carry the display id: at least the first 8 characters of the
-- canonical id. This lets orphan probes resolve ownership through an index
-- instead of scanning one provider's sessions per embedding.
CREATE INDEX IF NOT EXISTS idx_sessions_display_ref
    ON sessions(provider, (substr(session_id, 1, 8)));
-- Display-id conflict probes are per (provider, display_id); the composite
-- index with workspace_key cannot serve them without a workspace bound.
CREATE INDEX IF NOT EXISTS idx_sessions_provider_display
    ON sessions(provider, display_id);
-- Append-only conversation facts. `payload` is the serialized SessionEvent;
-- `seq` is the position inside one session timeline.
CREATE TABLE IF NOT EXISTS session_events (
    session_id TEXT NOT NULL,
    seq        INTEGER NOT NULL,
    payload    BLOB NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (session_id, seq)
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

CREATE TABLE IF NOT EXISTS record_payloads (
    record_id    INTEGER PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE,
    codec        TEXT NOT NULL,
    full         BLOB NOT NULL,
    content_hash TEXT NOT NULL DEFAULT ''
);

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
    fn v9_archive_migrates_without_losing_rows() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute_batch(
            "CREATE TABLE term_df (term TEXT PRIMARY KEY, df INTEGER NOT NULL) WITHOUT ROWID;
             INSERT INTO term_df VALUES ('error', 1);
             CREATE TABLE record_kind_stats (
                 record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
                 kind      INTEGER NOT NULL,
                 passages  INTEGER NOT NULL,
                 tokens    INTEGER NOT NULL,
                 PRIMARY KEY(record_id, kind)
             ) WITHOUT ROWID;
             CREATE INDEX idx_records_session ON records(session_row);
             ALTER TABLE record_payloads ADD COLUMN light BLOB NOT NULL DEFAULT X'00';
             INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('claude', 's', 'p');
             UPDATE archive_meta SET value = '9' WHERE key = 'schema_version';",
        )
        .unwrap();

        init_schema(&conn).unwrap();

        let sessions: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(sessions, 1, "a v9 archive keeps its rows");
        let term_df: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'term_df'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(term_df, 0, "the unused term frequency table is dropped");
        let redundant_index: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'index' AND name = 'idx_records_session'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            redundant_index, 0,
            "the duplicated records index is dropped"
        );
        let version: String = conn
            .query_row(
                "SELECT value FROM archive_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION.to_string());
    }

    #[test]
    fn v13_to_v14_backfills_content_hashes_and_the_display_index() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('terminal', 's1', 'p');
             INSERT INTO records (session_row, idx, title) VALUES (1, 1, 't');
             ALTER TABLE record_payloads ADD COLUMN light BLOB NOT NULL DEFAULT X'00';
             INSERT INTO record_payloads (record_id, codec, full, light, content_hash)
                 VALUES (1, 'msgpack', X'00', X'00', '');
             UPDATE archive_meta SET value = '13' WHERE key = 'schema_version';
             DROP INDEX idx_sessions_provider_display;",
        )
        .unwrap();

        init_schema(&conn).unwrap();

        let hash: String = conn
            .query_row(
                "SELECT content_hash FROM record_payloads WHERE record_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!hash.is_empty(), "existing payloads get a content hash");
        let index: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'index' AND name = 'idx_sessions_provider_display'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index, 1);
    }

    #[test]
    fn v12_to_v13_backfills_projected_part_text() {
        use serde::Serialize;

        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        let record = crate::test_fixtures::terminal_record("s1", 1, "title", "body text");
        let mut serializer = rmp_serde::encode::Serializer::new(Vec::new()).with_struct_map();
        record.serialize(&mut serializer).unwrap();
        let blob = serializer.into_inner();
        conn.execute_batch(
            "INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('terminal', 's1', 'p');
             INSERT INTO records (session_row, idx, title) VALUES (1, 1, 'title');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO record_payloads (record_id, codec, full, content_hash)
             VALUES (1, 'msgpack', ?1, '')",
            [&blob],
        )
        .unwrap();
        conn.execute_batch(
            "DELETE FROM part_text;
             UPDATE archive_meta SET value = '12' WHERE key = 'schema_version';",
        )
        .unwrap();

        init_schema(&conn).unwrap();

        let projected: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM part_text WHERE record_id = 1 AND session_row = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(projected > 0, "payloads are projected with their session");
        let blobs: Vec<Vec<u8>> = {
            let mut stmt = conn
                .prepare("SELECT text FROM part_text WHERE record_id = 1")
                .unwrap();
            let rows = stmt.query_map([], |row| row.get(0)).unwrap();
            rows.collect::<std::result::Result<_, _>>().unwrap()
        };
        assert!(
            blobs.iter().any(|blob| {
                crate::archive::store::decompress_text(blob)
                    .unwrap()
                    .contains("body text")
            }),
            "projected text round-trips through compression"
        );
    }

    #[test]
    fn v12_with_old_part_text_shape_migrates() {
        use serde::Serialize;

        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        let record = crate::test_fixtures::terminal_record("s1", 1, "title", "body text");
        let mut serializer = rmp_serde::encode::Serializer::new(Vec::new()).with_struct_map();
        record.serialize(&mut serializer).unwrap();
        let blob = serializer.into_inner();
        conn.execute_batch(
            "INSERT INTO sessions (provider, session_id, source_path)
                 VALUES ('terminal', 's1', 'p');
             INSERT INTO records (session_row, idx, title) VALUES (1, 1, 'title');
             DROP TABLE part_text;
             CREATE TABLE part_text (
                 record_id INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
                 part_seq  INTEGER NOT NULL,
                 role      TEXT NOT NULL DEFAULT '',
                 target    TEXT NOT NULL DEFAULT '',
                 text      TEXT NOT NULL,
                 PRIMARY KEY(record_id, part_seq)
             ) WITHOUT ROWID;
             INSERT INTO part_text VALUES (1, 1, '', '', 'stale projected row');
             UPDATE archive_meta SET value = '12' WHERE key = 'schema_version';",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO record_payloads (record_id, codec, full, content_hash)
             VALUES (1, 'msgpack', ?1, '')",
            [&blob],
        )
        .unwrap();

        init_schema(&conn).unwrap();

        let has_session_row: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('part_text')
                 WHERE name = 'session_row')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            has_session_row,
            "the projection is rebuilt in the new shape"
        );
        let blobs: Vec<Vec<u8>> = {
            let mut stmt = conn
                .prepare("SELECT text FROM part_text WHERE record_id = 1")
                .unwrap();
            let rows = stmt.query_map([], |row| row.get(0)).unwrap();
            rows.collect::<std::result::Result<_, _>>().unwrap()
        };
        assert!(
            blobs.iter().any(|blob| {
                crate::archive::store::decompress_text(blob)
                    .unwrap()
                    .contains("body text")
            }),
            "the derived table is re-projected from payloads"
        );
    }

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
}
