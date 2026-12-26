//! Studio library: logical archive/trash states and rule-driven collections.
//!
//! L01 covers reversible library states. The overlay is keyed by the canonical
//! session id and never rewrites session bodies, tags, attachments, backups,
//! or search projections; it only decides which sessions the default browse
//! view returns. Offload, ignore/forget, and permanent removal stay separate
//! operations and are rejected with an explanation here.
//!
//! L02 covers collections with multi-membership and smart conditions. Rules
//! are scoped to their owning collection, never to the global browse view.
//! Include rules are AND-ed; any matching exclude rule wins, and every
//! membership answer can carry the rules that decided it.
//!
//! The module exposes one entry point, [`execute`]. Requests keep the outer
//! `op`; unknown ops, unknown fields, and out-of-range values are rejected.
//!
//! Operations (`sessions` is always an array of session references):
//!
//! ```text
//! {op:"library_list", state?: active|archived|trashed|all, provider?, workspace?,
//!  query?, collection?, limit?, offset?}
//! {op:"library_archive"|"library_trash"|"library_restore", sessions:[ref]}
//! {op:"library_undo", id:<audit id>}
//! {op:"library_history", limit?}
//! {op:"collection_create", name, description?, rules?}
//! {op:"collection_update", collection, name?, description?, rules?}
//! {op:"collection_delete", collection}
//! {op:"collection_list"}
//! {op:"collection_add"|"collection_remove", collection, sessions:[ref]}
//! {op:"collection_members", collection, state?, limit?, offset?}
//! {op:"collection_explain", collection, session}
//! {op:"collection_for_session", session}
//! ```
//!
//! A session reference is `"provider/native-id"`, a canonical session id, or
//! `{"provider":"...","session":"..."}`. `collection` accepts an id or a
//! case-insensitive name.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::archive::store::{self, LibraryState};

mod collections;
pub(crate) mod org;
mod state;
#[cfg(test)]
mod tests;

/// Maximum number of sessions in one bulk request.
const MAX_BATCH: usize = 500;
/// Maximum number of archive rows one collection scan may materialize.
const MAX_SCAN: usize = 50_000;

/// Execute one studio library request against an open archive connection.
///
/// The envelope is `{op: string, ...}`. Every operation returns a JSON object
/// whose `op` echoes the request. The caller owns freshness, connection mode,
/// and any CLI/MCP/daemon transport.
///
/// # Errors
///
/// Returns an error for unknown or unsupported ops, unknown fields, invalid
/// references, invalid state, and conflicting undo. A bulk operation either
/// applies to every resolved session or to none.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let op = request
        .get("op")
        .and_then(Value::as_str)
        .context("studio library request must carry a string `op`")?
        .to_string();
    match op.as_str() {
        "library_list" | "library_archive" | "library_trash" | "library_restore"
        | "library_undo" | "library_history" | "collection_create" | "collection_update"
        | "collection_delete" | "collection_list" | "collection_add" | "collection_remove"
        | "collection_members" | "collection_explain" | "collection_for_session" => {}
        "library_purge" => anyhow::bail!(
            "`library_purge` is not a studio library operation: library states are reversible. Permanent removal stays the existing forget/offload/prune path, which is separate from trash"
        ),
        "library_offload" => anyhow::bail!(
            "`library_offload` is a cloud operation, not a library state: use the existing session offload path; library archive/trash keep the local row"
        ),
        "library_ignore" => anyhow::bail!(
            "`library_ignore` is a source-reconciliation operation, not a library state: use the existing forget/ignore path; recall is not the same as restore from trash"
        ),
        other => anyhow::bail!("unknown studio library op `{other}`"),
    }
    // Read operations also serve read-only archive connections, so they do not
    // create the additive tables. Writers create them on demand.
    let read_only = matches!(
        op.as_str(),
        "library_list"
            | "library_history"
            | "collection_list"
            | "collection_members"
            | "collection_explain"
            | "collection_for_session"
    );
    if !read_only && !schema_ready(conn)? {
        ensure_schema(conn)?;
    }
    match op.as_str() {
        "library_list" => state::list(conn, request),
        "library_archive" => state::apply(conn, request, LibraryState::Archived, "library_archive"),
        "library_trash" => state::apply(conn, request, LibraryState::Trashed, "library_trash"),
        "library_restore" => state::apply(conn, request, LibraryState::Active, "library_restore"),
        "library_undo" => state::undo(conn, request),
        "library_history" => state::history(conn, request),
        "collection_create" => collections::create(conn, request),
        "collection_update" => collections::update(conn, request),
        "collection_delete" => collections::delete(conn, request),
        "collection_list" => collections::list(conn, request),
        "collection_add" => collections::add(conn, request),
        "collection_remove" => collections::remove(conn, request),
        "collection_members" => collections::members(conn, request),
        "collection_explain" => collections::explain(conn, request),
        "collection_for_session" => collections::for_session(conn, request),
        other => anyhow::bail!("unknown studio library op `{other}`"),
    }
}

/// Additive tables owned by the studio library. They never alter the shared
/// archive schema, so an archive that never used the studio is unaffected.
pub(crate) fn ensure_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS studio_library_state (
             session_id TEXT PRIMARY KEY,
             state      TEXT NOT NULL CHECK (state IN ('archived', 'trashed')),
             updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS studio_library_audit (
             id        INTEGER PRIMARY KEY AUTOINCREMENT,
             op        TEXT NOT NULL,
             at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             items     TEXT NOT NULL,
             undone_at TEXT
         );
         CREATE TABLE IF NOT EXISTS studio_collections (
             id           TEXT PRIMARY KEY,
             name         TEXT NOT NULL,
             name_key     TEXT NOT NULL UNIQUE,
             description  TEXT NOT NULL DEFAULT '',
             created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         );
         CREATE TABLE IF NOT EXISTS studio_collection_sessions (
             collection_id TEXT NOT NULL REFERENCES studio_collections(id) ON DELETE CASCADE,
             session_id    TEXT NOT NULL,
             added_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             PRIMARY KEY (collection_id, session_id)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS idx_studio_collection_sessions_session
             ON studio_collection_sessions(session_id);
         CREATE TABLE IF NOT EXISTS studio_collection_rules (
             collection_id TEXT NOT NULL REFERENCES studio_collections(id) ON DELETE CASCADE,
             position      INTEGER NOT NULL,
             payload       TEXT NOT NULL,
             PRIMARY KEY (collection_id, position)
         ) WITHOUT ROWID;",
    )
    .context("failed to create the studio library schema")
}

/// True when the additive studio tables exist. Read operations use this to
/// degrade to "no overlay, no collections" on a read-only archive that never
/// used the studio.
fn schema_ready(conn: &Connection) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM sqlite_master
             WHERE type = 'table' AND name = 'studio_library_state'
         )",
        [],
        |row| row.get(0),
    )
    .context("failed to inspect the studio library schema")
}

/// One session reference: `provider/native-id`, a canonical id, or the
/// object form `{provider, session}`.
#[derive(Debug, Clone)]
enum SessionRef {
    Plain(String),
    Address { provider: String, session: String },
}

impl<'de> Deserialize<'de> for SessionRef {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct SessionRefVisitor;

        impl<'de> serde::de::Visitor<'de> for SessionRefVisitor {
            type Value = SessionRef;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(
                    "a `provider/session` string, a canonical session id, or a {provider, session} object",
                )
            }

            fn visit_str<E: serde::de::Error>(
                self,
                value: &str,
            ) -> std::result::Result<Self::Value, E> {
                Ok(SessionRef::Plain(value.to_string()))
            }

            fn visit_string<E: serde::de::Error>(
                self,
                value: String,
            ) -> std::result::Result<Self::Value, E> {
                Ok(SessionRef::Plain(value))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Address {
                    provider: String,
                    #[serde(alias = "session_id")]
                    session: String,
                }

                let address =
                    Address::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                Ok(SessionRef::Address {
                    provider: address.provider,
                    session: address.session,
                })
            }
        }

        deserializer.deserialize_any(SessionRefVisitor)
    }
}

fn ensure_op(op: &str, expected: &str) -> Result<()> {
    anyhow::ensure!(
        op == expected,
        "request `op` is `{op}`, expected `{expected}`"
    );
    Ok(())
}

fn resolve_session(conn: &Connection, reference: &SessionRef) -> Result<store::SessionRow> {
    match reference {
        SessionRef::Address { provider, session } => resolve_named(conn, provider, session),
        SessionRef::Plain(value) => {
            let value = value.trim();
            anyhow::ensure!(!value.is_empty(), "session reference must not be empty");
            if let Some((provider, session)) = value.split_once('/') {
                resolve_named(conn, provider, session)
            } else {
                match store::session_row_by_global_id(conn, value)? {
                    Some(row) => Ok(row),
                    None => anyhow::bail!("archived session `{value}` was not found"),
                }
            }
        }
    }
}

fn resolve_named(conn: &Connection, provider: &str, session: &str) -> Result<store::SessionRow> {
    let provider = provider.trim();
    let session = session.trim();
    anyhow::ensure!(!provider.is_empty(), "session provider must not be empty");
    anyhow::ensure!(!session.is_empty(), "session id must not be empty");
    let Some(resolved) = store::resolve_session_id(conn, provider, session)? else {
        return Err(missing_session(conn, Some(provider), session)?);
    };
    match store::session_row_by_key(conn, provider, &resolved)? {
        Some(row) => Ok(row),
        None => Err(missing_session(conn, Some(provider), &resolved)?),
    }
}

/// Explain why a session is absent instead of collapsing offload, ignore, and
/// a plain typo into one "not found".
fn missing_session(
    conn: &Connection,
    provider: Option<&str>,
    session: &str,
) -> Result<anyhow::Error> {
    let Some(provider) = provider else {
        return Ok(anyhow::anyhow!(
            "archived session `{session}` was not found"
        ));
    };
    let label = format!("{provider}/{session}");
    if store::offloaded_session(conn, provider, session)?.is_some() {
        return Ok(anyhow::anyhow!(
            "session `{label}` is offloaded: the local archive row is gone while its encrypted cloud copy stays. Library archive/trash only cover local rows; restore the cloud copy first, then apply a library state"
        ));
    }
    if store::ignored_stamp(conn, provider, session)?.is_some() {
        return Ok(anyhow::anyhow!(
            "session `{label}` is ignored/forgotten: recall it from its native source first; that is a different operation from restoring a library state"
        ));
    }
    Ok(anyhow::anyhow!("archived session `{label}` was not found"))
}

fn resolve_batch(conn: &Connection, references: &[SessionRef]) -> Result<Vec<store::SessionRow>> {
    anyhow::ensure!(
        !references.is_empty(),
        "`sessions` must contain at least one session reference"
    );
    anyhow::ensure!(
        references.len() <= MAX_BATCH,
        "`sessions` accepts at most {MAX_BATCH} references"
    );
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for reference in references {
        let row = resolve_session(conn, reference)?;
        if seen.insert(row.global_id.clone()) {
            rows.push(row);
        }
    }
    Ok(rows)
}

fn tags_for_row<'a>(
    tags: &'a HashMap<(String, String), Vec<String>>,
    row: &store::SessionRow,
) -> &'a [String] {
    tags.get(&(row.provider.clone(), row.session_id.clone()))
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn is_explicit_member(
    explicit: &HashMap<String, HashSet<String>>,
    collection_id: &str,
    global_id: &str,
) -> bool {
    explicit
        .get(collection_id)
        .is_some_and(|set| set.contains(global_id))
}

fn session_json(
    row: &store::SessionRow,
    state: LibraryState,
    tags: &[String],
    collections: &[String],
) -> Value {
    json!({
        "session": format!("{}/{}", row.provider, row.session_id),
        "global_id": row.global_id,
        "provider": row.provider,
        "session_id": row.session_id,
        "title": row.title,
        "cwd": row.cwd,
        "workspace_key": row.workspace_key,
        "project": row.project,
        "record_count": row.record_count,
        "started_at": row.started_at,
        "ended_at": row.ended_at,
        "starred": row.starred,
        "cloud_backed": row.cloud_backed,
        "state": state.as_str(),
        "tags": tags,
        "collections": collections,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct AuditItem {
    pub(super) global_id: String,
    pub(super) provider: String,
    pub(super) session_id: String,
    pub(super) before: LibraryState,
    pub(super) after: LibraryState,
}
