//! Associate conversation versions/branches with existing workspace checkpoints.
//!
//! Requests:
//!
//! ```json
//! {"op":"branch_workspace","action":"link","checkpoint":"<ws-id>","target":"branch:<canonical-id>"}
//! {"op":"branch_workspace","action":"list","target":"view:work"}
//! {"op":"branch_workspace","action":"unlink","checkpoint":"<ws-id>","target":"branch:<canonical-id>"}
//! {"op":"branch_workspace","action":"restore","checkpoint":"<ws-id>","target":"/abs/empty-dir","apply":false}
//! ```
//!
//! `target` for `link`/`list`/`unlink` is a version selector: `branch:`,
//! `revision:`, `view:`, `checkpoint:`, a bare revision hash, branch id, view
//! name or Studio checkpoint name. View/checkpoint selectors normalize to the
//! frozen revision they currently point at; branch selectors stay keyed by the
//! canonical branch id. Workspace checkpoints captured with
//! `workspace_capture.revision` appear as implicit `capture_revision` links;
//! explicit links live in `studio.branch_workspace_links` and can add multiple
//! checkpoints to one version/branch.
//!
//! `list` response:
//!
//! ```json
//! {"links":[{
//!   "checkpoint":"<ws-id>",
//!   "target":{"kind":"branch","id":"<canonical-id>"},
//!   "revision":"<branch-revision>",
//!   "label":"before refactor",
//!   "repo":"/abs/repo",
//!   "head":"<git-head>",
//!   "branch":"main",
//!   "created_at":"...",
//!   "source":"link"
//! }],"count":1}
//! ```
//!
//! `link` response:
//!
//! ```json
//! {"linked":true,"created":true,
//!  "target":{"kind":"branch","id":"<canonical-id>","revision":"<revision>"},
//!  "checkpoint":"<ws-id>","checkpoint_revision":null}
//! ```
//!
//! `restore` delegates to the existing `workspace_restore` operation without
//! duplicating restore logic: it previews by default (`apply: false`), only
//! writes when `apply: true`, requires an empty target outside any Git work
//! tree, and never writes into the captured repository. Linking or listing a
//! checkpoint never restores files or switches a repository.

use super::lineage;
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum WorkspaceRequest {
    Link {
        checkpoint: String,
        target: String,
    },
    Unlink {
        checkpoint: String,
        target: String,
    },
    List {
        #[serde(default)]
        checkpoint: Option<String>,
        #[serde(default)]
        target: Option<String>,
    },
    Restore {
        checkpoint: String,
        target: String,
        #[serde(default)]
        apply: bool,
    },
}

#[derive(Clone, Debug)]
struct LinkTarget {
    kind: &'static str,
    id: String,
    revision: Option<String>,
}

fn target_json(target: &LinkTarget) -> Value {
    json!({
        "kind": target.kind,
        "id": target.id,
        "revision": target.revision,
    })
}

fn require_revision(conn: &Connection, revision: &str, label: &str) -> Result<()> {
    ensure!(
        super::super::store::revision_exists(conn, revision)?,
        "unknown revision `{revision}` for {label}"
    );
    Ok(())
}

fn resolve_target(conn: &Connection, selector: &str) -> Result<LinkTarget> {
    lineage::ensure_schema(conn)?;
    ensure!(
        !selector.trim().is_empty(),
        "target selector must not be empty"
    );
    let known_prefix = selector.split_once(':').filter(|(prefix, _)| {
        matches!(
            *prefix,
            "branch" | "revision" | "view" | "checkpoint" | "session" | "source"
        )
    });
    if let Some((prefix, rest)) = known_prefix {
        return match prefix {
            "branch" => {
                ensure!(
                    lineage::branch_known(conn, rest)?,
                    "unknown branch `{rest}`"
                );
                Ok(LinkTarget {
                    kind: "branch",
                    id: rest.to_string(),
                    revision: lineage::branch_revision(conn, rest)?,
                })
            }
            "revision" => {
                require_revision(conn, rest, "workspace link target")?;
                Ok(LinkTarget {
                    kind: "revision",
                    id: rest.to_string(),
                    revision: Some(rest.to_string()),
                })
            }
            "view" => {
                let revision = lineage::view_revision(conn, rest)?
                    .with_context(|| format!("unknown view `{rest}`"))?;
                require_revision(conn, &revision, &format!("view `{rest}`"))?;
                Ok(LinkTarget {
                    kind: "revision",
                    id: revision.clone(),
                    revision: Some(revision),
                })
            }
            "checkpoint" => {
                let revision = lineage::studio_checkpoint_revision(conn, rest)?
                    .with_context(|| format!("unknown checkpoint `{rest}`"))?;
                require_revision(conn, &revision, &format!("checkpoint `{rest}`"))?;
                Ok(LinkTarget {
                    kind: "revision",
                    id: revision.clone(),
                    revision: Some(revision),
                })
            }
            "session" | "source" => {
                bail!("workspace links require a frozen revision or branch, not `{prefix}:`")
            }
            other => bail!("unsupported target selector prefix `{other}:`"),
        };
    }
    if super::super::is_sha256_hex(selector) {
        require_revision(conn, selector, "workspace link target")?;
        return Ok(LinkTarget {
            kind: "revision",
            id: selector.to_string(),
            revision: Some(selector.to_string()),
        });
    }
    if lineage::branch_known(conn, selector)? {
        return Ok(LinkTarget {
            kind: "branch",
            id: selector.to_string(),
            revision: lineage::branch_revision(conn, selector)?,
        });
    }
    if let Some(revision) = lineage::view_revision(conn, selector)? {
        require_revision(conn, &revision, &format!("view `{selector}`"))?;
        return Ok(LinkTarget {
            kind: "revision",
            id: revision.clone(),
            revision: Some(revision),
        });
    }
    if let Some(revision) = lineage::studio_checkpoint_revision(conn, selector)? {
        require_revision(conn, &revision, &format!("checkpoint `{selector}`"))?;
        return Ok(LinkTarget {
            kind: "revision",
            id: revision.clone(),
            revision: Some(revision),
        });
    }
    bail!("unknown workspace link target `{selector}`")
}

fn show_checkpoint(conn: &Connection, checkpoint: &str) -> Result<Value> {
    super::super::workspace::execute(
        conn,
        json!({
            "op": "workspace_show",
            "checkpoint": checkpoint,
            "include_diff": false,
        }),
    )
    .with_context(|| format!("invalid workspace checkpoint `{checkpoint}`"))
}

fn link(conn: &Connection, checkpoint: &str, selector: &str) -> Result<Value> {
    let meta = show_checkpoint(conn, checkpoint)?;
    let target = resolve_target(conn, selector)?;
    let tx = conn
        .unchecked_transaction()
        .context("begin branch workspace link")?;
    let created = tx
        .execute(
            "INSERT OR IGNORE INTO studio.branch_workspace_links(
                target_kind, target_id, checkpoint_id, revision
             ) VALUES (?1,?2,?3,?4)",
            params![target.kind, target.id, checkpoint, target.revision],
        )
        .context("record branch workspace link")?
        > 0;
    if !created {
        tx.execute(
            "UPDATE studio.branch_workspace_links SET revision=COALESCE(?4, revision)
             WHERE target_kind=?1 AND target_id=?2 AND checkpoint_id=?3",
            params![target.kind, target.id, checkpoint, target.revision],
        )
        .context("refresh branch workspace link revision")?;
    }
    tx.commit().context("commit branch workspace link")?;
    Ok(json!({
        "linked": true,
        "created": created,
        "target": target_json(&target),
        "checkpoint": checkpoint,
        "checkpoint_revision": meta["revision"],
    }))
}

fn unlink(conn: &Connection, checkpoint: &str, selector: &str) -> Result<Value> {
    let _meta = show_checkpoint(conn, checkpoint)?;
    let target = resolve_target(conn, selector)?;
    let tx = conn
        .unchecked_transaction()
        .context("begin branch workspace unlink")?;
    let explicit = tx
        .execute(
            "DELETE FROM studio.branch_workspace_links
             WHERE target_kind=?1 AND target_id=?2 AND checkpoint_id=?3",
            params![target.kind, target.id, checkpoint],
        )
        .context("remove branch workspace link")?;
    let implicit = if target.kind == "revision" {
        tx.execute(
            "UPDATE studio.studio_workspace_checkpoints SET revision=NULL
             WHERE checkpoint_id=?1 AND revision=?2",
            params![checkpoint, target.id],
        )
        .context("remove implicit workspace checkpoint association")?
    } else {
        0
    };
    ensure!(
        explicit > 0 || implicit > 0,
        "workspace checkpoint `{checkpoint}` is not linked to `{selector}`"
    );
    tx.commit().context("commit branch workspace unlink")?;
    Ok(json!({
        "unlinked": true,
        "target": target_json(&target),
        "checkpoint": checkpoint,
        "removed": explicit + implicit,
        "explicit_removed": explicit,
        "implicit_removed": implicit,
    }))
}

fn list_entry(
    checkpoint: &str,
    kind: &str,
    id: &str,
    link_revision: Option<&str>,
    meta: Option<&Value>,
    source: &str,
) -> Value {
    let meta_revision = meta
        .and_then(|value| value.get("revision"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let revision = link_revision.map(str::to_string).or(meta_revision);
    json!({
        "checkpoint": checkpoint,
        "target": {"kind": kind, "id": id},
        "revision": revision,
        "label": meta.and_then(|value| value.get("label")).cloned().unwrap_or(Value::Null),
        "repo": meta.and_then(|value| value.get("repo")).cloned().unwrap_or(Value::Null),
        "head": meta.and_then(|value| value.get("head")).cloned().unwrap_or(Value::Null),
        "branch": meta.and_then(|value| value.get("branch")).cloned().unwrap_or(Value::Null),
        "created_at": meta.and_then(|value| value.get("created_at")).cloned().unwrap_or(Value::Null),
        "source": source,
    })
}

fn merge_source(existing: &mut Value, source: &str) {
    let current = existing["source"].as_str().unwrap_or_default().to_string();
    if current.split('+').any(|part| part == source) {
        return;
    }
    existing["source"] = json!(format!("{current}+{source}"));
}

fn list(
    conn: &Connection,
    checkpoint_filter: Option<&str>,
    target_filter: Option<&str>,
) -> Result<Value> {
    let metas_value = super::super::workspace::execute(conn, json!({"op": "workspace_list"}))?;
    let Value::Array(metas) = metas_value else {
        bail!("workspace_list returned an unexpected payload");
    };
    let mut metas_by_id = BTreeMap::new();
    for meta in &metas {
        if let Some(checkpoint) = meta["checkpoint"].as_str() {
            metas_by_id.insert(checkpoint.to_string(), meta.clone());
        }
    }
    let mut entries: BTreeMap<(String, String, String), Value> = BTreeMap::new();
    for meta in &metas {
        let Some(checkpoint) = meta["checkpoint"].as_str() else {
            continue;
        };
        let Some(revision) = meta["revision"].as_str() else {
            continue;
        };
        let key = (
            "revision".to_string(),
            revision.to_string(),
            checkpoint.to_string(),
        );
        entries.insert(
            key,
            list_entry(
                checkpoint,
                "revision",
                revision,
                Some(revision),
                Some(meta),
                "capture_revision",
            ),
        );
    }
    let mut statement = conn
        .prepare(
            "SELECT target_kind, target_id, checkpoint_id, revision
             FROM studio.branch_workspace_links
             ORDER BY target_kind, target_id, checkpoint_id",
        )
        .context("prepare branch workspace link list")?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .context("query branch workspace links")?;
    for row in rows {
        let (kind, id, checkpoint, revision) = row.context("read branch workspace link")?;
        let meta = metas_by_id.get(&checkpoint);
        let key = (kind.clone(), id.clone(), checkpoint.clone());
        let entry = list_entry(&checkpoint, &kind, &id, revision.as_deref(), meta, "link");
        match entries.entry(key) {
            Entry::Occupied(mut occupied) => {
                let existing = occupied.get_mut();
                merge_source(existing, "link");
                let current = existing["revision"].clone();
                existing["revision"] = if current.is_null() {
                    entry["revision"].clone()
                } else {
                    current
                };
            }
            Entry::Vacant(vacant) => {
                vacant.insert(entry);
            }
        }
    }
    let normalized_filter = target_filter
        .map(|selector| resolve_target(conn, selector))
        .transpose()?;
    let links: Vec<Value> = entries
        .into_values()
        .filter(|entry| {
            if checkpoint_filter
                .is_some_and(|checkpoint| entry["checkpoint"].as_str() != Some(checkpoint))
            {
                return false;
            }
            let target_matches = normalized_filter.as_ref().is_none_or(|target| {
                let direct = entry["target"]["kind"].as_str() == Some(target.kind)
                    && entry["target"]["id"].as_str() == Some(target.id.as_str());
                if direct {
                    return true;
                }
                if target.kind != "branch" {
                    return false;
                }
                let Some(revision) = target.revision.as_deref() else {
                    return false;
                };
                entry["target"]["kind"].as_str() == Some("revision")
                    && entry["target"]["id"].as_str() == Some(revision)
            });
            target_matches
        })
        .collect();
    Ok(json!({
        "links": links,
        "count": links.len(),
    }))
}

fn project_link(value: &Value) -> Value {
    let Some(object) = value.as_object() else {
        return value.clone();
    };
    let mut out = Map::new();
    for key in [
        "checkpoint",
        "revision",
        "label",
        "head",
        "branch",
        "created_at",
        "source",
    ] {
        if let Some(item) = object.get(key) {
            out.insert(key.to_string(), item.clone());
        }
    }
    if let Some(target) = object.get("target").and_then(Value::as_object) {
        let mut projected = Map::new();
        for key in ["kind", "id"] {
            if let Some(item) = target.get(key) {
                projected.insert(key.to_string(), item.clone());
            }
        }
        out.insert("target".to_string(), Value::Object(projected));
    }
    Value::Object(out)
}

/// Safe projection for the interactive/MCP surface: local repository paths and
/// daemon-only metadata are dropped while the trusted CLI keeps raw links.
pub(super) fn project_interactive(value: &mut Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let Some(Value::Array(links)) = object.get_mut("links") else {
        return;
    };
    for link in links.iter_mut() {
        *link = project_link(link);
    }
    object.retain(|key, _| matches!(key.as_str(), "links" | "count"));
}

pub(super) fn execute(conn: &Connection, fields: Map<String, Value>) -> Result<Value> {
    let request: WorkspaceRequest = super::super::parse_fields(fields, "branch_workspace")?;
    lineage::ensure_schema(conn)?;
    match request {
        WorkspaceRequest::Link { checkpoint, target } => link(conn, &checkpoint, &target),
        WorkspaceRequest::Unlink { checkpoint, target } => unlink(conn, &checkpoint, &target),
        WorkspaceRequest::List { checkpoint, target } => {
            list(conn, checkpoint.as_deref(), target.as_deref())
        }
        WorkspaceRequest::Restore {
            checkpoint,
            target,
            apply,
        } => super::super::workspace::execute(
            conn,
            json!({
                "op": "workspace_restore",
                "checkpoint": checkpoint,
                "target": target,
                "apply": apply,
            }),
        )
        .context("restore workspace checkpoint"),
    }
}
