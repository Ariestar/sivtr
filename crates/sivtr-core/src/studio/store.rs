//! Immutable content-addressed revisions, independent of the rebuildable archive.

use super::edit::Item;
use crate::archive::session_store::SessionQuery;
use crate::session::{attachment_hash, SessionBody};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) fn init(conn: &Connection) -> Result<()> {
    let attached: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_database_list WHERE name='studio')",
        [],
        |r| r.get(0),
    )?;
    if !attached {
        let path = match conn.path().filter(|path| !path.is_empty()) {
            None => ":memory:".to_owned(),
            Some(path) => {
                let file = Path::new(path);
                let target = if file.ends_with("cache/archive.db") {
                    file.parent()
                        .and_then(Path::parent)
                        .context("missing archive home")?
                        .join("studio.db")
                } else {
                    file.with_extension("studio.db")
                };
                target
                    .to_str()
                    .context("invalid studio database path")?
                    .to_owned()
            }
        };
        conn.execute("ATTACH DATABASE ?1 AS studio", [&path])
            .context("open revision store")?;
    }
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS studio.cells(hash TEXT PRIMARY KEY, payload BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS studio.blobs(hash TEXT PRIMARY KEY, data BLOB NOT NULL, touched INTEGER DEFAULT (unixepoch()));
        CREATE TABLE IF NOT EXISTS studio.attachment_refs(
            revision TEXT NOT NULL REFERENCES revisions(hash), position INTEGER NOT NULL,
            source TEXT NOT NULL, origin_revision TEXT NOT NULL, item_index INTEGER NOT NULL,
            hash TEXT NOT NULL, media_type TEXT NOT NULL, name TEXT, at TEXT, bytes INTEGER NOT NULL,
            PRIMARY KEY(revision,position));
        CREATE INDEX IF NOT EXISTS studio.refs_by_blob ON attachment_refs(hash);
        CREATE TABLE IF NOT EXISTS studio.revisions(hash TEXT PRIMARY KEY, manifest BLOB NOT NULL, created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS studio.timeline(name TEXT, position INTEGER, revision TEXT NOT NULL REFERENCES revisions(hash), PRIMARY KEY(name, position));
        CREATE TABLE IF NOT EXISTS studio.heads(name TEXT PRIMARY KEY, position INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS studio.reflog(id INTEGER PRIMARY KEY, name TEXT, op TEXT, revision TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE TABLE IF NOT EXISTS studio.marks(revision TEXT, position INTEGER, kind TEXT, label TEXT, PRIMARY KEY(revision,position,kind));
        CREATE TABLE IF NOT EXISTS studio.branches(session TEXT PRIMARY KEY, revision TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS studio.checkpoints(name TEXT PRIMARY KEY, revision TEXT NOT NULL REFERENCES revisions(hash));
    ").context("initialize revision store")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry {
    pub(super) source: String,
    pub(super) revision: String,
    pub(super) index: u64,
    pub(super) kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) record_ref: Option<String>,
    pub(super) cell: String,
}

#[derive(Serialize)]
struct AttachmentDescriptor {
    seq: i64,
    hash: String,
    media_type: String,
    name: Option<String>,
    at: Option<String>,
    bytes: u64,
}

/// Store one JSON turn/item value in the shared content-addressed cell store.
pub(crate) fn put_cell(conn: &Connection, value: &Value) -> Result<String> {
    let payload = serde_json::to_vec(value)?;
    let hash = crate::session::attachment_hash(&payload);
    conn.execute(
        "INSERT INTO studio.cells(hash,payload) VALUES (?1,?2) ON CONFLICT(hash) DO NOTHING",
        params![&hash, &payload],
    )?;
    Ok(hash)
}

/// Read and hash-verify the raw stored cell bytes.
pub(crate) fn cell_payload(conn: &Connection, hash: &str) -> Result<Vec<u8>> {
    let payload: Vec<u8> = conn
        .query_row(
            "SELECT payload FROM studio.cells WHERE hash=?1",
            [hash],
            |row| row.get(0),
        )
        .context("missing thread turn content")?;
    ensure!(
        crate::session::attachment_hash(&payload) == hash,
        "corrupt thread turn content"
    );
    Ok(payload)
}

/// Store already-serialized cell bytes after verifying their content hash.
pub(crate) fn put_cell_bytes(conn: &Connection, hash: &str, payload: &[u8]) -> Result<()> {
    ensure!(
        crate::session::attachment_hash(payload) == hash,
        "corrupt thread turn content for `{hash}`"
    );
    conn.execute(
        "INSERT INTO studio.cells(hash,payload) VALUES (?1,?2) ON CONFLICT(hash) DO NOTHING",
        params![hash, payload],
    )?;
    Ok(())
}

/// Read and hash-verify one stored cell JSON value.
pub(crate) fn get_cell(conn: &Connection, hash: &str) -> Result<Value> {
    let payload: Vec<u8> = conn
        .query_row(
            "SELECT payload FROM studio.cells WHERE hash=?1",
            [hash],
            |row| row.get(0),
        )
        .context("missing thread turn content")?;
    ensure!(
        crate::session::attachment_hash(&payload) == hash,
        "corrupt thread turn content"
    );
    serde_json::from_slice(&payload).context("decode thread turn content")
}

pub(crate) fn put_blob(conn: &Connection, bytes: &[u8]) -> Result<String> {
    let hash = attachment_hash(bytes);
    conn.execute(
        "INSERT INTO studio.blobs(hash,data) VALUES (?1,?2) ON CONFLICT(hash) DO UPDATE SET touched=unixepoch()",
        params![hash, bytes],
    )?;
    Ok(hash)
}

pub(crate) fn blob(conn: &Connection, hash: &str) -> Result<Vec<u8>> {
    let data: Vec<u8> = conn
        .query_row("SELECT data FROM studio.blobs WHERE hash=?1", [hash], |r| {
            r.get(0)
        })
        .context("missing revision attachment")?;
    ensure!(
        attachment_hash(&data) == hash,
        "corrupt revision attachment"
    );
    Ok(data)
}

struct Prepared {
    hash: String,
    manifest: Vec<u8>,
    cells: Vec<(String, Vec<u8>)>,
}

fn prepare(items: &[Item]) -> Result<Prepared> {
    ensure!(items.len() <= 100_000, "too many revision entries");
    let mut manifest = Vec::with_capacity(items.len());
    let mut cells = Vec::with_capacity(items.len());
    let mut size = 0usize;
    for item in items {
        let data = serde_json::to_vec(&item.value)?;
        size = size.saturating_add(data.len());
        ensure!(size <= 64 * 1024 * 1024, "revision exceeds 64 MiB");
        let cell = attachment_hash(&data);
        cells.push((cell.clone(), data));
        manifest.push(Entry {
            source: item.source.clone(),
            revision: item.revision.clone(),
            index: item.index,
            kind: item.kind.clone(),
            record_ref: item.record_ref.clone(),
            cell,
        });
    }
    let manifest = serde_json::to_vec(&manifest)?;
    let hash = attachment_hash(&manifest);
    Ok(Prepared {
        hash,
        manifest,
        cells,
    })
}

pub(super) fn preview_hash(items: &[Item]) -> Result<String> {
    Ok(prepare(items)?.hash)
}

pub(crate) fn revision_exists(conn: &Connection, revision: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM studio.revisions WHERE hash=?1)",
        [revision],
        |r| r.get::<_, bool>(0),
    )
    .context("check revision existence")
}

/// Save a revision inside a caller-owned transaction so lineage and head moves
/// commit or roll back with the immutable content.
pub(crate) fn save_in_tx(tx: &rusqlite::Transaction<'_>, items: &[Item]) -> Result<(String, bool)> {
    let prepared = prepare(items)?;
    {
        let mut write =
            tx.prepare("INSERT INTO studio.cells VALUES (?1,?2) ON CONFLICT DO NOTHING")?;
        for (cell, data) in &prepared.cells {
            write.execute(params![cell, data])?;
        }
    }
    let inserted = tx
        .execute(
            "INSERT INTO studio.revisions(hash,manifest) VALUES (?1,?2) ON CONFLICT DO NOTHING",
            params![&prepared.hash, &prepared.manifest],
        )
        .context("save revision manifest")?;
    if inserted > 0 {
        let mut insert = tx.prepare(
            "INSERT INTO studio.attachment_refs VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        )?;
        for (position, item) in items.iter().enumerate() {
            if item.kind != "event" || item.value["kind"] != "attachment" {
                continue;
            }
            let value = &item.value;
            insert.execute(params![
                &prepared.hash,
                i64::try_from(position + 1)?,
                item.source,
                item.revision,
                i64::try_from(item.index)?,
                value["hash"].as_str().context("missing attachment hash")?,
                value["media_type"]
                    .as_str()
                    .context("missing attachment type")?,
                value["name"].as_str(),
                value["at"].as_str(),
                value["bytes"].as_i64().context("missing byte count")?
            ])?;
        }
    }
    Ok((prepared.hash, inserted > 0))
}

pub(crate) fn save(conn: &Connection, items: &[Item]) -> Result<String> {
    let tx = conn.unchecked_transaction().context("begin revision")?;
    let (hash, _) = save_in_tx(&tx, items)?;
    tx.commit().context("persist revision")?;
    Ok(hash)
}

/// Verify every attachment event in a selection still has its content-addressed
/// payload. This runs before a derived revision is persisted so a merge cannot
/// create a manifest that points at missing or mismatched bytes.
pub(super) fn validate_attachment_items(conn: &Connection, items: &[Item]) -> Result<()> {
    for item in items {
        if item.kind != "event" || item.value["kind"] != "attachment" {
            continue;
        }
        let hash = item.value["hash"]
            .as_str()
            .context("attachment event is missing `hash`")?;
        let bytes = item.value["bytes"]
            .as_u64()
            .context("attachment event is missing `bytes`")?;
        let data = blob(conn, hash).context("revision attachment payload is missing")?;
        ensure!(
            data.len() as u64 == bytes,
            "attachment length mismatch for `{hash}`"
        );
    }
    Ok(())
}

/// Read and verify a revision's manifest without loading cell payloads.
pub(super) fn manifest(conn: &Connection, revision: &str) -> Result<Vec<Entry>> {
    let bytes: Vec<u8> = conn
        .query_row(
            "SELECT manifest FROM studio.revisions WHERE hash=?1",
            [revision],
            |r| r.get(0),
        )
        .context("unknown revision")?;
    ensure!(
        attachment_hash(&bytes) == revision,
        "corrupt revision manifest"
    );
    serde_json::from_slice(&bytes).context("decode revision manifest")
}

pub(crate) fn items(conn: &Connection, revision: &str) -> Result<Vec<Item>> {
    let manifest = manifest(conn, revision)?;
    let mut read = conn.prepare("SELECT payload FROM studio.cells WHERE hash=?1")?;
    manifest
        .into_iter()
        .map(|entry| {
            let bytes: Vec<u8> = read
                .query_row([&entry.cell], |r| r.get(0))
                .context("missing revision cell")?;
            ensure!(
                attachment_hash(&bytes) == entry.cell,
                "corrupt revision cell"
            );
            Ok(Item {
                source: entry.source,
                revision: entry.revision,
                index: entry.index,
                kind: entry.kind,
                record_ref: entry.record_ref,
                value: serde_json::from_slice(&bytes)?,
            })
        })
        .collect()
}

fn attachment_descriptors(
    conn: &Connection,
    session_row: i64,
) -> Result<Vec<AttachmentDescriptor>> {
    let mut stmt = conn.prepare(
        "SELECT a.seq,a.hash,b.media_type,a.name,a.at,length(b.data)
         FROM session_attachments a JOIN attachment_blobs b USING(hash)
         WHERE a.session_row=?1 ORDER BY a.seq",
    )?;
    let rows = stmt.query_map([session_row], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })?;
    let mut descriptors = Vec::new();
    for row in rows {
        let (seq, hash, media_type, name, at, bytes) = row?;
        descriptors.push(AttachmentDescriptor {
            seq,
            hash,
            media_type,
            name,
            at,
            bytes: u64::try_from(bytes).context("attachment byte count is negative")?,
        });
    }
    Ok(descriptors)
}

/// Hash one stored source snapshot: body plus ordered attachment descriptors.
/// Capture and selection both use this so whole-record selections share the
/// captured record's provenance identity, including attachment changes.
pub(super) fn snapshot_revision(
    conn: &Connection,
    session_row: i64,
    body: &SessionBody,
) -> Result<String> {
    let attachments = attachment_descriptors(conn, session_row)?;
    let snapshot = serde_json::to_vec(&(body, &attachments))?;
    Ok(attachment_hash(&snapshot))
}

pub(crate) fn capture(conn: &Connection, source: &str) -> Result<String> {
    let tx = conn
        .unchecked_transaction()
        .context("open archive snapshot")?;
    let row = SessionQuery::parse(source)?
        .resolve_row(&tx)?
        .context("session not found")?;
    let id: String = tx.query_row("SELECT global_id FROM sessions WHERE id=?1", [row], |r| {
        r.get(0)
    })?;
    let body = crate::archive::session_store::replay(&tx, row)?;
    let rev = snapshot_revision(&tx, row, &body)?;
    let mut entries = Vec::new();
    let mut add = |kind: &str, record_ref: Option<String>, value: Value| {
        entries.push(Item {
            source: id.clone(),
            revision: rev.clone(),
            index: entries.len() as u64 + 1,
            kind: kind.into(),
            record_ref,
            value,
        });
    };
    match &body {
        SessionBody::Events { events } => {
            for e in events {
                add("event", None, serde_json::to_value(e)?);
            }
        }
        SessionBody::Captured { records } => {
            for r in records {
                add(
                    "record",
                    Some(r.work_ref.to_string()),
                    serde_json::to_value(r)?,
                );
            }
        }
    }
    // Captured records from cloud imports have links but no native attachment
    // events. Keep links in sequence order; hydrate one blob at a time.
    {
        let mut stmt=tx.prepare("SELECT a.hash,b.media_type,a.name,a.at,b.data FROM session_attachments a JOIN attachment_blobs b USING(hash) WHERE a.session_row=?1 ORDER BY a.seq")?;
        let mut rows = stmt.query([row])?;
        while let Some(r) = rows.next()? {
            let hash: String = r.get(0)?;
            let bytes: Vec<u8> = r.get(4)?;
            ensure!(
                put_blob(&tx, &bytes)? == hash,
                "attachment content mismatch"
            );
            if matches!(body, SessionBody::Captured { .. }) {
                add(
                    "event",
                    None,
                    serde_json::to_value(crate::session::SessionEvent::Attachment {
                        hash,
                        bytes: bytes.len() as u64,
                        media_type: r.get(1)?,
                        name: r.get(2)?,
                        at: r.get(3)?,
                    })?,
                );
            }
        }
    }
    tx.commit().context("freeze source attachments")?;
    save(conn, &entries)
}

pub(super) fn move_head(
    conn: &Connection,
    name: &str,
    expected: Option<&str>,
    next: Option<&str>,
    op: &str,
) -> Result<(String, Vec<Item>)> {
    let tx = conn.unchecked_transaction()?;
    let revision = set_head(&tx, name, expected, next, op)?;
    // Verify the target can actually be loaded before committing the move.
    let items = items(&tx, &revision)?;
    tx.commit().context("advance view")?;
    Ok((revision, items))
}

pub(super) fn validate_view_name(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control),
        "invalid view name"
    );
    Ok(())
}

pub(super) fn head_revision(conn: &Connection, name: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT revision FROM studio.heads JOIN studio.timeline USING(name,position) WHERE name=?1",
        [name],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .context("resolve view head")
}

/// Validate a new empty head name without writing, and return the current head
/// for response metadata.
pub(super) fn check_head(
    conn: &Connection,
    name: &str,
    expected: Option<&str>,
) -> Result<Option<String>> {
    validate_view_name(name)?;
    let current = head_revision(conn, name)?;
    ensure!(
        current.as_deref() == expected,
        "view conflict: expected head does not match {}",
        current.as_deref().unwrap_or("<missing>")
    );
    Ok(current)
}

pub(super) fn set_head(
    tx: &rusqlite::Transaction<'_>,
    name: &str,
    expected: Option<&str>,
    next: Option<&str>,
    op: &str,
) -> Result<String> {
    validate_view_name(name)?;
    let old:Option<(i64,String)>=tx.query_row("SELECT position,revision FROM studio.heads JOIN studio.timeline USING(name,position) WHERE name=?1",[name],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    ensure!(
        old.as_ref().map(|(_, r)| r.as_str()) == expected,
        "view conflict: expected head does not match {}",
        old.as_ref().map_or("<missing>", |(_, r)| r.as_str())
    );
    let position = old.map_or(0, |(p, _)| p);
    let (target, revision) = if let Some(revision) = next {
        if Some(revision) == expected {
            return Ok(revision.into());
        }
        tx.execute(
            "DELETE FROM studio.timeline WHERE name=?1 AND position>?2",
            params![name, position],
        )?;
        tx.execute(
            "INSERT INTO studio.timeline VALUES (?1,?2,?3)",
            params![name, position + 1, revision],
        )?;
        (position + 1, revision.to_owned())
    } else {
        let target = position + if op == "undo" { -1 } else { 1 };
        let revision = tx
            .query_row(
                "SELECT revision FROM studio.timeline WHERE name=?1 AND position=?2",
                params![name, target],
                |r| r.get::<_, String>(0),
            )
            .context("no history in this direction")?;
        (target, revision)
    };
    tx.execute("INSERT INTO studio.heads VALUES (?1,?2) ON CONFLICT(name) DO UPDATE SET position=excluded.position",params![name,target])?;
    tx.execute(
        "INSERT INTO studio.reflog(name,op,revision) VALUES (?1,?2,?3)",
        params![name, op, revision],
    )?;
    Ok(revision)
}

pub(super) fn list(conn: &Connection, op: &str, name: Option<&str>) -> Result<Value> {
    let sql=match op {
        "views"=>"SELECT name,revision,'head','' FROM studio.heads JOIN studio.timeline USING(name,position) ORDER BY name",
        "checkpoints"=>"SELECT name,revision,'checkpoint','' FROM studio.checkpoints ORDER BY name",
        _=>"SELECT name,revision,op,created FROM studio.reflog WHERE name=?1 ORDER BY id DESC",
    };
    let mut stmt = conn.prepare(sql)?;
    let mut rows = if op == "history" {
        stmt.query([name.context("missing name")?])?
    } else {
        stmt.query([])?
    };
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        out.push(json!({"name":row.get::<_,String>(0)?,"revision":row.get::<_,String>(1)?,"op":row.get::<_,String>(2)?,"created":row.get::<_,String>(3)?}));
    }
    Ok(Value::Array(out))
}
