//! Archive database location, connection setup, and schema.

use std::path::PathBuf;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

/// Archive schema version. Bump when a release changes the table layout in a
/// way older rows cannot serve; the store then rebuilds from native sources
/// on the next sync (the archive is derived state, so a rebuild is safe).
pub const SCHEMA_VERSION: i64 = 30;

/// Path of the archive database (`<home>/cache/archive.db`).
pub fn db_path() -> PathBuf {
    db_path_in(&crate::workspace::home_dir())
}

/// Path of the archive database under an explicit home.
pub fn db_path_in(home: &std::path::Path) -> PathBuf {
    home.join("cache").join("archive.db")
}

/// Open (creating if needed) the archive database with WAL, foreign keys,
/// and a busy timeout — multiple sivtr processes (CLI, MCP server, daemon)
/// share one archive file.
pub fn open() -> Result<Connection> {
    open_at(&db_path())
}

/// Open the archive at an explicit path.
pub fn open_at(path: &std::path::Path) -> Result<Connection> {
    assert_not_real_archive(path);
    let conn = connect(path)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// Cargo test binaries live beside the crate in `target/*/deps`; the shipped
/// binary does not. Every test that touches the archive must point
/// `SIVTR_HOME` at a temporary directory.
fn test_process() -> bool {
    if cfg!(test) {
        return true;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.ends_with("deps")))
        .unwrap_or(false)
}

fn real_archive_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|home| home.join(".sivtr").join("cache").join("archive.db"))
}

/// Refuse the developer's real archive from a test binary. A test once
/// rebuilt the real archive during a suite run; this guard makes that a
/// failing test instead of silent data loss.
fn assert_not_real_archive(path: &std::path::Path) {
    if !test_process() {
        return;
    }
    let Some(real) = real_archive_path() else {
        return;
    };
    // A `..` component or a symlinked home can name the same file; compare
    // resolved paths when both exist and fall back to the literal path.
    let same_archive = match (std::fs::canonicalize(path), std::fs::canonicalize(&real)) {
        (Ok(requested), Ok(archive)) => requested == archive,
        _ => path == real.as_path(),
    };
    if same_archive {
        panic!(
            "refusing to open the real archive from a test; set SIVTR_HOME to a temporary directory"
        );
    }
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
    assert_not_real_archive(&path);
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

/// Open the archive read-only. Read models must not create, migrate, or
/// rebuild the schema; an archive this build cannot read is an error.
pub fn open_read_only() -> Result<Connection> {
    open_read_only_at(&db_path())
}

/// Open an explicit archive path read-only.
pub fn open_read_only_at(path: &std::path::Path) -> Result<Connection> {
    assert_not_real_archive(path);
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open archive {} read-only", path.display()))?;
    conn.busy_timeout(std::time::Duration::from_millis(5_000))
        .context("Failed to set archive busy timeout")?;
    register_functions(&conn)?;
    Ok(conn)
}

fn register_functions(conn: &Connection) -> Result<()> {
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
    Ok(())
}

/// Create tables when missing and verify the schema version. A stored version
/// newer than this build means the archive was written by a newer sivtr —
/// fail with an explicit message instead of misreading unknown columns.
pub fn init_schema(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")
        .context("Failed to enable foreign keys on the archive")?;
    register_functions(conn)?;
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
    // Nullable on purpose: rows cached before the attachment mode was tracked
    // have an unknown mode and must be recomputed instead of reused.
    ensure_table_column(
        conn,
        "cloud_session_cache",
        "include_attachments",
        "INTEGER",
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
    ensure_column(conn, "parent_global_id", "TEXT")?;
    ensure_column(conn, "relation", "TEXT")?;
    ensure_table_column(conn, "session_attachments", "name", "TEXT")?;
    ensure_table_column(conn, "session_attachments", "at", "TEXT")?;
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
        Some(version) if version == SCHEMA_VERSION => {}
        Some(version) => {
            // The archive is derived state: an older layout is rebuilt from
            // the native sources. Terminal captures exist only here, so refuse
            // to destroy them silently.
            let captures = capture_session_count(conn)?;
            if captures > 0 && std::env::var_os("SIVTR_ALLOW_CAPTURE_REBUILD").is_none() {
                anyhow::bail!(
                    "archive schema v{version} needs a rebuild, but it holds {captures} terminal capture session(s) that exist only in {}; back that file up, then set SIVTR_ALLOW_CAPTURE_REBUILD=1 to proceed",
                    db_path().display()
                );
            }
            conn.execute_batch(
                "DROP VIEW IF EXISTS sessions_native;
                 DROP TABLE IF EXISTS record_embeddings;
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
                 DROP TABLE IF EXISTS session_captured_records;
                 DROP TABLE IF EXISTS session_events;
                 DROP TABLE IF EXISTS session_attachments;
                 DROP TABLE IF EXISTS attachment_blobs;
                 DROP TABLE IF EXISTS session_exports;
                 DROP TABLE IF EXISTS native_links;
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
    ensure_sessions_native_view(conn)?;
    crate::archive::store::rebuild_postings(conn)?;
    ensure_part_text_session_index(conn)?;
    ensure_session_source_path_index(conn)?;
    Ok(())
}

/// Read-only projection: the provider's own id comes from native_links, the
/// only place it is stored. Created after migrations because a pre-v25 archive
/// has no native_links table at open time.
fn ensure_sessions_native_view(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "DROP VIEW IF EXISTS sessions_native;
         CREATE VIEW sessions_native AS
         SELECT s.id, s.provider,
                (SELECT n.native_id FROM native_links n
                  WHERE n.session_row = s.id AND n.provider = s.provider) AS session_id,
                s.global_id, s.body_kind, s.origin, s.source_path, s.cwd, s.cwd_norm,
                s.workspace_key, s.title, s.started_at, s.ended_at, s.record_count,
                s.project, s.starred, s.files_fingerprint, s.content_revision,
                s.cloud_backed, s.mtime_secs, s.mtime_nanos, s.size, s.synced_at,
                s.parent_global_id, s.relation
         FROM sessions s;",
    )
    .context("Failed to create the native-id session view")?;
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
        "SELECT COUNT(*) FROM sessions_native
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

-- Files this archive wrote through `session export`. Provider source
-- transcripts are never recorded here, so replacing or deleting an export
-- cannot touch a source.
CREATE TABLE IF NOT EXISTS session_exports (
    session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    provider    TEXT NOT NULL,
    path        TEXT NOT NULL,
    PRIMARY KEY (session_row, provider)
) WITHOUT ROWID;

-- Binary attachments are content-addressed. Events reference a hash, so a
-- session body stays small and identical images are stored once.
CREATE TABLE IF NOT EXISTS attachment_blobs (
    hash       TEXT PRIMARY KEY,
    media_type TEXT NOT NULL,
    bytes      INTEGER NOT NULL,
    data       BLOB NOT NULL
) WITHOUT ROWID;

-- Which attachments one session body references, in event order. The link
-- (not the blob) is owned by the session row and cascades with it.
CREATE TABLE IF NOT EXISTS session_attachments (
    session_row INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    hash        TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    name        TEXT,
    at          TEXT,
    PRIMARY KEY (session_row, hash)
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
    global_id     TEXT NOT NULL,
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
    -- Archive-owned lineage. `fork` / `resume` relations are created here;
    -- provider subagent links wait for a provider that exposes a parent id.
    parent_global_id TEXT,
    relation      TEXT,
    mtime_secs    INTEGER NOT NULL DEFAULT 0,
    mtime_nanos   INTEGER NOT NULL DEFAULT 0,
    size          INTEGER NOT NULL DEFAULT 0,
    synced_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_global
    ON sessions(global_id);
CREATE INDEX IF NOT EXISTS idx_sessions_workspace
    ON sessions(workspace_key);
CREATE INDEX IF NOT EXISTS idx_sessions_mtime
    ON sessions(provider, mtime_secs DESC, mtime_nanos DESC);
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
    content_hash      TEXT NOT NULL,
    include_attachments INTEGER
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

-- Embedding refs carry the canonical session id as the ref path segment.
-- Parse the ref once so health checks and cleanup resolve ownership without
-- re-deriving the id from provider metadata.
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
    FOREIGN KEY (provider, session_id) REFERENCES native_links(provider, native_id)
        ON UPDATE CASCADE
        ON DELETE CASCADE
);
";

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_v30_session(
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
        .unwrap();
        let row = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO native_links (session_row, provider, native_id, path)
             VALUES (?1, ?2, ?3, ?4)",
            params![row, provider, native_id, source_path],
        )
        .unwrap();
        row
    }

    #[test]
    fn capture_rebuild_requires_explicit_opt_in() {
        let _guard = crate::test_env_lock();
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        seed_v30_session(&conn, "terminal", "capture-1", "capture://capture-1.jsonl");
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
    fn test_binaries_refuse_the_real_archive() {
        assert!(test_process(), "unit tests run in a test binary");
        if let Some(real) = real_archive_path() {
            let refused = std::panic::catch_unwind(|| assert_not_real_archive(&real));
            assert!(
                refused.is_err(),
                "the real archive must be refused from tests"
            );
        }
    }
}
