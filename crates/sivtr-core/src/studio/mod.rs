//! Non-destructive editing of frozen session history.

mod branch;
#[cfg(test)]
mod core_tests;
pub mod disclose;
pub mod drive;
pub mod edit;
mod field;
mod library;
mod portable;
pub mod replica;
mod run;
pub(crate) mod store;
#[cfg(test)]
mod tests;
/// Local Web daemon adapter; keeps MCP on [`interactive`].
pub mod web;
mod workspace;

use anyhow::{bail, ensure, Context, Result};
use edit::Edit;
use rusqlite::{params, Connection};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};

/// Split the outer `{op, ...}` envelope into its operation name and remaining fields.
///
/// # Errors
/// Returns an error when the request is not an object or has no string `op`.
pub fn split_request(request: Value) -> Result<(String, Map<String, Value>)> {
    let Value::Object(mut fields) = request else {
        bail!("studio request must be a JSON object with an `op` field");
    };
    let op = match fields.remove("op") {
        Some(Value::String(op)) => op,
        Some(_) => bail!("studio `op` must be a string"),
        None => bail!("studio request is missing the `op` field"),
    };
    Ok((op, fields))
}

pub(crate) fn parse_fields<T: DeserializeOwned>(fields: Map<String, Value>, op: &str) -> Result<T> {
    parse_request(Value::Object(fields), op)
}

pub(crate) fn parse_request<T: DeserializeOwned>(value: Value, op: &str) -> Result<T> {
    serde_json::from_value(value).with_context(|| format!("invalid `{op}` request"))
}

fn is_path_boundary(previous: Option<char>) -> bool {
    previous.is_none_or(|character| {
        character.is_whitespace()
            || matches!(
                character,
                '=' | ':' | ',' | ';' | '"' | '\'' | '(' | '[' | '{' | '<'
            )
    })
}

fn local_path_start(chars: &[char], index: usize) -> bool {
    if !is_path_boundary(index.checked_sub(1).map(|position| chars[position])) {
        return false;
    }
    let current = chars[index];
    let next = chars.get(index + 1).copied();
    let after = chars.get(index + 2).copied();
    if current.is_ascii_alphabetic() && next == Some(':') && matches!(after, Some('/' | '\\')) {
        return true;
    }
    if current == '~' && matches!(next, Some('/' | '\\')) {
        return true;
    }
    if current == '\\' && next == Some('\\') {
        return true;
    }
    current == '/' && next.is_some_and(|character| character != '/' && !character.is_whitespace())
}

fn redact_local_paths_in_text(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut output = String::with_capacity(text.len());
    let mut index = 0usize;
    let mut changed = false;
    while index < chars.len() {
        if local_path_start(&chars, index) {
            let mut end = index + 1;
            while end < chars.len()
                && !matches!(
                    chars[end],
                    '\n' | '\r' | '"' | '\'' | ',' | ';' | ')' | ']' | '}' | '>'
                )
            {
                end += 1;
            }
            output.push_str("[REDACTED]");
            changed = true;
            index = end;
            continue;
        }
        output.push(chars[index]);
        index += 1;
    }
    changed.then_some(output)
}

/// Unified safe projection for responses that may contain local paths nested
/// inside values (for example collection rules or future policy explanations).
/// Only response copies are rewritten; stored records and rules remain intact.
pub fn project_local_paths(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some(projected) = redact_local_paths_in_text(text) {
                *text = projected;
            }
        }
        Value::Array(items) => {
            for item in items {
                project_local_paths(item);
            }
        }
        Value::Object(object) => {
            for (key, item) in object.iter_mut() {
                if key == "remote" {
                    continue;
                }
                project_local_paths(item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

pub(crate) fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn require_sha256(value: &str, field: &str) -> Result<()> {
    ensure!(
        is_sha256_hex(value),
        "{field} must be a 64-character lowercase hex SHA-256 hash"
    );
    Ok(())
}

pub(crate) fn validate_text(
    value: &str,
    field: &str,
    max_bytes: usize,
    context: &str,
) -> Result<()> {
    ensure!(
        !value.trim().is_empty(),
        "{context} {field} must not be empty"
    );
    ensure!(
        value.len() <= max_bytes,
        "{context} {field} is too long ({} bytes, over the {max_bytes} byte limit)",
        value.len()
    );
    ensure!(
        !value.chars().any(char::is_control),
        "{context} {field} contains control characters"
    );
    Ok(())
}

pub(crate) fn validate_attachment_name(value: &str, context: &str) -> Result<()> {
    validate_text(value, "attachment `name`", 255, context)?;
    ensure!(
        !value.contains('/') && !value.contains('\\'),
        "{context} attachment `name` must be a single path component"
    );
    ensure!(
        value != "." && value != "..",
        "{context} attachment `name` must not be a relative path"
    );
    ensure!(
        !value.contains(':'),
        "{context} attachment `name` must not contain a drive or stream separator"
    );
    Ok(())
}

pub(crate) fn decode_hex(hex: &str) -> Result<Vec<u8>> {
    let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
    ensure!(remainder.is_empty(), "hex payload has an odd length");
    let mut bytes = Vec::with_capacity(pairs.len());
    for pair in pairs {
        bytes.push((hex_digit(pair[0])? << 4) | hex_digit(pair[1])?);
    }
    Ok(bytes)
}

pub(crate) fn parse_hex_key(value: &str, label: &str) -> Result<[u8; 32]> {
    ensure!(
        value.len() == 64,
        "{label} must be exactly 64 hexadecimal characters"
    );
    let bytes = decode_hex(value).with_context(|| format!("{label} must be hexadecimal"))?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("{label} must be exactly 32 bytes"))
}

fn hex_digit(byte: u8) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => bail!("invalid hexadecimal digit"),
    }
}

/// Operations available to the stdio MCP `sivtr_studio` tool. These stay
/// revision-local: no command execution, arbitrary filesystem targets,
/// publishing, or network access. Library mutations are intentionally absent
/// so MCP does not gain write permissions that only the Web library surface
/// needs.
const INTERACTIVE_OPS: &[&str] = &[
    "capture",
    "show",
    "selection",
    "compose",
    "edit",
    "views",
    "history",
    "undo",
    "redo",
    "inspect",
    "diff",
    "checkpoints",
    "checkpoint",
    "mark",
    "marks",
    "pinned",
    "restore",
    "fork",
    "disclose",
    "context",
    "library_list",
    "collection_list",
    "branch_graph",
    "branch_compare",
    "branch_merge",
];

/// Allow only local selection and view operations on interactive clients.
///
/// # Errors
/// Rejects filesystem access, execution, publishing, or invalid requests.
pub fn interactive(conn: &Connection, request: Value) -> Result<Value> {
    let op = request["op"].as_str();
    let allowed = op.is_some_and(|operation| INTERACTIVE_OPS.contains(&operation))
        || (op == Some("branch_workspace")
            && matches!(request["action"].as_str(), Some("link" | "unlink" | "list")));
    ensure!(allowed, "operation not available on this interface");
    let operation = op.map(str::to_string);
    let mut result = execute(conn, request)?;
    if matches!(
        operation.as_deref(),
        Some("branch_workspace" | "branch_graph")
    ) {
        branch::project_interactive(operation.as_deref().unwrap_or_default(), &mut result);
    }
    Ok(result)
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Capture {
        source: String,
    },
    Selection {
        refs: Vec<crate::record::WorkRef>,
    },
    Show {
        revision: String,
    },
    Edit {
        revision: String,
        edits: Vec<Edit>,
    },
    Compose {
        revisions: Vec<String>,
    },
    Set {
        left: String,
        right: String,
        operation: String,
    },
    Insert {
        revision: String,
        from: String,
        at: u64,
    },
    Split {
        revision: String,
        at: u64,
    },
    Undo,
    Redo,
    Views,
    History,
    Checkpoints,
    Checkpoint {
        revision: String,
    },
    Restore {
        checkpoint: String,
    },
    Fork {
        revision: String,
    },
    Inspect {
        revision: String,
    },
    Diff {
        left: String,
        right: String,
    },
    Mark {
        revision: String,
        index: usize,
        kind: String,
        label: Option<String>,
    },
    Marks {
        revision: String,
    },
    Pinned {
        revision: String,
    },
    AttachmentGc {
        #[serde(default)]
        apply: bool,
    },
}

/// Execute one local Studio request. Only trusted CLI callers can use all operations.
///
/// # Errors
/// Returns validation, conflict, storage or requested operation errors to the caller.
pub fn execute(conn: &Connection, mut request: Value) -> Result<Value> {
    store::init(conn)?;
    let op = request["op"]
        .as_str()
        .context("missing studio operation")?
        .to_owned();
    match op.as_str() {
        "context" | "continue" | "runs" | "retry" | "replay" | "run_diff" => {
            return run::execute(conn, request)
        }
        "disclose" => return disclose::execute(conn, request),
        key if key.starts_with("field_") => return field::execute(conn, request),
        key if key.starts_with("workspace_") => return workspace::execute(conn, request),
        key if key.starts_with("branch_") => return branch::execute(conn, request),
        key if key.starts_with("drive_") => return drive::execute(conn, request),
        key if key.starts_with("replica_") => return replica::execute(conn, request),
        "attachment_gc" => {}
        key if key.starts_with("attachment_") || key.starts_with("portable_") => {
            return portable::execute(conn, request)
        }
        key if key.starts_with("library_") || key.starts_with("collection_") => {
            return library::execute(conn, request)
        }
        _ => {}
    }
    let fields = request
        .as_object_mut()
        .context("expected a request object")?;
    let name: Option<String> = fields
        .remove("name")
        .map(serde_json::from_value)
        .transpose()?
        .flatten();
    let expected: Option<String> = fields
        .remove("expected")
        .map(serde_json::from_value)
        .transpose()?
        .flatten();
    ensure!(
        name.is_some() || expected.is_none(),
        "expected requires a view name"
    );
    let name = name.as_deref();
    let required_name = || name.context("missing view name");
    let action: Action = serde_json::from_value(request).context("invalid studio operation")?;
    ensure!(
        !matches!(
            action,
            Action::Split { .. }
                | Action::AttachmentGc { .. }
                | Action::Views
                | Action::History
                | Action::Checkpoints
                | Action::Checkpoint { .. }
                | Action::Fork { .. }
                | Action::Inspect { .. }
                | Action::Diff { .. }
                | Action::Mark { .. }
                | Action::Marks { .. }
        ) || expected.is_none(),
        "`expected` is not valid for this operation"
    );
    let revision = match action {
        Action::AttachmentGc { apply } => {
            // Allow interrupted imports a full day before reclaiming unlinked payloads.
            let tx = conn.unchecked_transaction()?;
            let filter="touched < unixepoch()-86400 AND NOT EXISTS (SELECT 1 FROM studio.attachment_refs r WHERE r.hash=blobs.hash)";
            let (count,bytes):(i64,i64)=tx.query_row(&format!("SELECT count(*),COALESCE(sum(length(data)),0) FROM studio.blobs WHERE {filter}"),[],|r|Ok((r.get(0)?,r.get(1)?)))?;
            if apply {
                tx.execute(&format!("DELETE FROM studio.blobs WHERE {filter}"), [])?;
            }
            tx.commit()?;
            return Ok(json!({"count":count,"bytes":bytes,"applied":apply}));
        }
        Action::Capture { source } => store::capture(conn, &source)?,
        Action::Selection { refs } => branch::selection(conn, &refs)?,
        Action::Show { revision } => revision,
        Action::Edit { revision, edits } => {
            ensure!(edits.len() <= 1024, "too many edits");
            let mut items = store::items(conn, &revision)?;
            for edit in edits {
                ensure!(
                    !matches!(edit, Edit::Insert { .. }),
                    "insert from a saved revision, not supplied items"
                );
                if let Edit::Mask { index, path } | Edit::Replace { index, path, .. } = &edit {
                    let current = usize::try_from(*index)?
                        .checked_sub(1)
                        .and_then(|i| items.get(i))
                        .context("field outside selection")?;
                    field::validate_target(current, path)?;
                }
                edit::apply_in_place(&mut items, edit)?;
            }
            for item in &items {
                validate_typed_item(item)?;
            }
            persist_derived(conn, &[revision], "edit", &items)?
        }
        Action::Compose { revisions } => {
            ensure!(
                !revisions.is_empty() && revisions.len() <= 128,
                "compose requires 1..128 revisions"
            );
            let mut entries = Vec::new();
            let mut size = 0;
            for r in &revisions {
                let next = store::items(conn, r)?;
                size += serde_json::to_vec(&next)?.len();
                ensure!(size <= 64 * 1024 * 1024, "composition exceeds 64 MiB");
                entries.extend(next);
            }
            persist_derived(conn, &revisions, "compose", &entries)?
        }
        Action::Set {
            left,
            right,
            operation,
        } => {
            let a = store::items(conn, &left)?;
            let b = store::items(conn, &right)?;
            let items = match operation.as_str() {
                "union" => edit::union(&a, &b),
                "intersect" => edit::intersect(&a, &b),
                "difference" => edit::difference(&a, &b),
                _ => bail!("unknown set operation"),
            };
            persist_derived(conn, &[left, right], &operation, &items)?
        }
        Action::Insert { revision, from, at } => {
            let mut items = store::items(conn, &revision)?;
            edit::apply(
                &mut items,
                Edit::Insert {
                    at,
                    items: store::items(conn, &from)?,
                },
            )?;
            persist_derived(conn, &[revision, from], "insert", &items)?
        }
        Action::Split { revision, at } => {
            let (left, right) = edit::split(&store::items(conn, &revision)?, at)?;
            let tx = conn.unchecked_transaction()?;
            let left_revision =
                persist_derived_in_tx(&tx, std::slice::from_ref(&revision), "split", &left)?;
            let right_revision = persist_derived_in_tx(&tx, &[revision], "split", &right)?;
            tx.commit().context("persist split revisions")?;
            return Ok(json!({"left":left_revision,"right":right_revision}));
        }
        Action::Views | Action::History | Action::Checkpoints => {
            return store::list(conn, &op, name)
        }
        Action::Checkpoint { revision } => {
            let key = required_name()?;
            ensure!(
                !key.trim().is_empty() && key.len() <= 256,
                "invalid checkpoint name"
            );
            store::items(conn, &revision)?;
            conn.execute(
                "INSERT INTO studio.checkpoints VALUES (?1,?2)",
                params![key, revision],
            )
            .context("checkpoint already exists or could not be saved")?;
            return Ok(json!({"checkpoint":key,"revision":revision}));
        }
        Action::Restore { checkpoint } => conn
            .query_row(
                "SELECT revision FROM studio.checkpoints WHERE name=?1",
                [checkpoint],
                |row| row.get(0),
            )
            .context("unknown checkpoint")?,
        Action::Undo | Action::Redo => {
            let (revision, items) =
                store::move_head(conn, required_name()?, expected.as_deref(), None, &op)?;
            return Ok(json!({"revision": revision, "items": items}));
        }
        Action::Fork { revision } => return branch::fork(conn, &revision),
        Action::Inspect { revision } => return branch::inspect(conn, &revision),
        Action::Diff { left, right } => {
            let a = store::items(conn, &left)?;
            let b = store::items(conn, &right)?;
            let changes = branch::diff_changes(&a, &b);
            return Ok(json!({"changes":changes}));
        }
        Action::Mark {
            revision,
            index,
            kind,
            label,
        } => {
            ensure!(
                matches!(kind.as_str(), "pin" | "comment" | "bookmark" | "fold"),
                "unknown annotation"
            );
            ensure!(
                (1..=store::items(conn, &revision)?.len()).contains(&index),
                "mark outside revision"
            );
            let index = i64::try_from(index)?;
            if let Some(label) = label {
                conn.execute("INSERT INTO studio.marks VALUES (?1,?2,?3,?4) ON CONFLICT(revision,position,kind) DO UPDATE SET label=excluded.label",params![revision,index,kind,label])?;
            } else {
                conn.execute(
                    "DELETE FROM studio.marks WHERE revision=?1 AND position=?2 AND kind=?3",
                    params![revision, index, kind],
                )?;
            }
            return marks(conn, &revision);
        }
        Action::Marks { revision } => return marks(conn, &revision),
        Action::Pinned { revision } => {
            let mut items = store::items(conn, &revision)?;
            let mut stmt=conn.prepare("SELECT position FROM studio.marks WHERE revision=?1 AND kind='pin' ORDER BY position")?;
            let indices = stmt
                .query_map([revision.as_str()], |r| r.get::<_, u32>(0).map(u64::from))?
                .collect::<rusqlite::Result<Vec<u64>>>()?;
            edit::apply(&mut items, Edit::Keep { indices })?;
            persist_derived(conn, &[revision], "pinned", &items)?
        }
    };
    let items = store::items(conn, &revision)?;
    if let Some(name) = name.filter(|_| !matches!(op.as_str(), "undo" | "redo")) {
        store::move_head(conn, name, expected.as_deref(), Some(&revision), &op)?;
    }
    Ok(json!({"revision":revision,"items":items}))
}

/// Persist a revision derived by an edit-like operation and record its parent
/// chain in the same transaction. Pre-existing content hashes keep their
/// original lineage; `record_derivation_lineage` also rejects self edges.
fn persist_derived(
    conn: &Connection,
    parents: &[String],
    relation: &str,
    items: &[edit::Item],
) -> Result<String> {
    let tx = conn
        .unchecked_transaction()
        .context("begin derived revision transaction")?;
    let revision = persist_derived_in_tx(&tx, parents, relation, items)?;
    tx.commit().context("persist derived revision")?;
    Ok(revision)
}

fn persist_derived_in_tx(
    tx: &rusqlite::Transaction<'_>,
    parents: &[String],
    relation: &str,
    items: &[edit::Item],
) -> Result<String> {
    let (revision, created) = store::save_in_tx(tx, items)?;
    if created {
        branch::record_derivation_lineage(tx, &revision, relation, parents, items)
            .context("record derived revision lineage")?;
    }
    Ok(revision)
}

pub(crate) fn validate_typed_item(item: &edit::Item) -> Result<()> {
    match item.kind.as_str() {
        "event" => {
            crate::session::SessionEvent::deserialize(&item.value)
                .context("edited event does not match the typed event schema")?;
        }
        "record" => {
            crate::record::WorkRecord::deserialize(&item.value)
                .context("edited record does not match the typed record schema")?;
        }
        _ => {}
    }
    Ok(())
}

fn marks(conn: &Connection, revision: &str) -> Result<Value> {
    let mut stmt = conn.prepare(
        "SELECT position,kind,label FROM studio.marks WHERE revision=?1 ORDER BY position,kind",
    )?;
    let rows=stmt.query_map([revision],|r| Ok(json!({"index":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"label":r.get::<_,String>(2)?})))?;
    Ok(Value::Array(rows.collect::<rusqlite::Result<_>>()?))
}
