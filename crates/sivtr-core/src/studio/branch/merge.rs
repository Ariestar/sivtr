//! Selective branch merge into an independent immutable revision with preview,
//! named-head CAS and persisted multi-parent provenance.
//!
//! Request (all selectors accept `revision:`, `view:`, `checkpoint:`,
//! `branch:`, a 64-hex revision hash, view/checkpoint name or branch id):
//!
//! ```json
//! {
//!   "op": "branch_merge",
//!   "base": "view:work",
//!   "sources": [
//!     {"revision": "revision:<donor-hash>", "indices": [2, 3], "at": 2}
//!   ],
//!   "name": "work",
//!   "expected": "<previous-head-hash>",
//!   "preview": false
//! }
//! ```
//!
//! `indices` are 1-based positions in the donor revision (`turns` is accepted
//! as an alias). `at` is a 1-based insertion position in the evolving merged
//! selection; it defaults to append. Sources are applied in order. Extraction
//! and insertion reuse `edit::select_indices` and `Edit::Insert`. The result
//! is a new immutable revision; the base and donor revisions never change.
//!
//! Response shape:
//!
//! ```json
//! {
//!   "preview": false,
//!   "applied": true,
//!   "created": true,
//!   "revision": "<new-or-existing-hash>",
//!   "revision_preexisting": false,
//!   "item_count": 4,
//!   "items": [{"source": "...", "revision": "...", "index": 1, "kind": "event", "value": {}}],
//!   "base": {"selector": "view:work", "resolved_as": "view", "revision": "<base>", "branch": null},
//!   "sources": [{
//!     "selector": "revision:<donor>", "resolved_as": "revision",
//!     "revision": "<donor>", "branch": null,
//!     "indices": [2, 3], "at": 2, "count": 2,
//!     "items": [{"source": "...", "revision": "...", "index": 2, "kind": "event", "record_ref": null}]
//!   }],
//!   "lineage": {
//!     "parents": [{"kind": "revision", "id": "<base>", "revision": "<base>",
//!                  "relation": "merge", "provenance": {"uses": [{}]}}],
//!     "sources": [{"source": "...", "revision": "...", "items": 4}],
//!     "recorded": true
//!   },
//!   "head": {"name": "work", "expected": "<previous>", "previous": "<previous>",
//!            "revision": "<new>", "moved": true, "applied": true},
//!   "diff": {"left": "<base>", "right": "<new>", "changed": 1, "added": 2,
//!            "removed": 0, "unchanged": 2, "changes": [{}]}
//! }
//! ```
//!
//! With `"preview": true` no revision, cell, lineage row, timeline position or
//! head is written; `head.moved` is `false`, `head.would_move` reports intent,
//! and the same source/attachment/CAS validation runs. On apply, revision
//! storage, lineage rows and the optional head CAS share one transaction; any
//! failure rolls all of them back. Attachment events are verified against
//! `studio.blobs` before persistence. If content-addressed storage already has
//! the resulting revision hash, its original lineage is left untouched
//! (`created: false`, `lineage.recorded: false`) instead of rewriting the
//! parent chain of existing immutable content.

use super::super::{
    edit::{self, Edit},
    store,
};
use super::{diff_report, lineage};
use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeRequest {
    base: String,
    sources: Vec<MergeSource>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    expected: Option<String>,
    #[serde(default)]
    preview: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeSource {
    #[serde(alias = "from")]
    revision: String,
    #[serde(alias = "turns")]
    indices: Vec<u64>,
    #[serde(default)]
    at: Option<u64>,
}

struct ParentPlan {
    kind: String,
    id: String,
    revision: String,
    uses: Vec<Value>,
}

fn add_parent_use(
    parents: &mut Vec<ParentPlan>,
    kind: &str,
    id: &str,
    revision: &str,
    usage: &Value,
) {
    if let Some(existing) = parents
        .iter_mut()
        .find(|parent| parent.kind == kind && parent.id == id && parent.revision == revision)
    {
        existing.uses.push(usage.clone());
    } else {
        parents.push(ParentPlan {
            kind: kind.to_string(),
            id: id.to_string(),
            revision: revision.to_string(),
            uses: vec![usage.clone()],
        });
    }
}

fn parents_json(parents: &[lineage::MergeParent]) -> Vec<Value> {
    parents
        .iter()
        .map(|parent| {
            json!({
                "kind": parent.kind,
                "id": parent.id,
                "revision": parent.revision,
                "relation": "merge",
                "provenance": parent.provenance,
            })
        })
        .collect()
}

pub(super) fn execute(conn: &Connection, fields: Map<String, Value>) -> Result<Value> {
    let request: MergeRequest = super::super::parse_fields(fields, "branch_merge")?;
    lineage::ensure_schema(conn)?;
    ensure!(
        !request.sources.is_empty(),
        "branch_merge requires at least one source selection"
    );
    ensure!(
        request.sources.len() <= 128,
        "branch_merge accepts at most 128 source selections"
    );
    if request.expected.is_some() {
        ensure!(request.name.is_some(), "`expected` requires a view name");
    }
    if let Some(name) = &request.name {
        store::validate_view_name(name)?;
    }

    let base_ref = lineage::resolve_revision_ref(conn, &request.base)?;
    let base_items = store::items(conn, &base_ref.revision)?;
    let mut items = base_items.clone();
    let mut source_plans = Vec::new();
    let mut raw_parents = Vec::new();

    let base_usage = json!({
        "role": "base",
        "selector": base_ref.input,
        "resolved_as": base_ref.resolved_as,
    });
    add_parent_use(
        &mut raw_parents,
        "revision",
        &base_ref.revision,
        &base_ref.revision,
        &base_usage,
    );
    if let Some(branch) = &base_ref.branch {
        add_parent_use(
            &mut raw_parents,
            "branch",
            branch,
            &base_ref.revision,
            &base_usage,
        );
    }

    for source in &request.sources {
        ensure!(
            !source.indices.is_empty(),
            "branch_merge source `{}` selects no turns",
            source.revision
        );
        let source_ref = lineage::resolve_revision_ref(conn, &source.revision)?;
        let source_items = store::items(conn, &source_ref.revision)?;
        let selected = edit::select_indices(&source_items, &source.indices)?;
        ensure!(
            !selected.is_empty(),
            "branch_merge source `{}` selects no turns",
            source.revision
        );
        let item_summaries: Vec<Value> = selected
            .iter()
            .map(|item| {
                json!({
                    "source": item.source,
                    "revision": item.revision,
                    "index": item.index,
                    "kind": item.kind,
                    "record_ref": item.record_ref,
                })
            })
            .collect();
        let at = match source.at {
            Some(at) => at,
            None => {
                let len = u64::try_from(items.len()).context("merged selection is too large")?;
                len.checked_add(1)
                    .context("merged insertion position overflow")?
            }
        };
        edit::apply(
            &mut items,
            Edit::Insert {
                at,
                items: selected,
            },
        )?;
        let usage = json!({
            "role": "source",
            "selector": source_ref.input,
            "resolved_as": source_ref.resolved_as,
            "indices": source.indices,
            "at": at,
            "count": item_summaries.len(),
        });
        add_parent_use(
            &mut raw_parents,
            "revision",
            &source_ref.revision,
            &source_ref.revision,
            &usage,
        );
        if let Some(branch) = &source_ref.branch {
            add_parent_use(
                &mut raw_parents,
                "branch",
                branch,
                &source_ref.revision,
                &usage,
            );
        }
        source_plans.push(json!({
            "selector": source_ref.input,
            "resolved_as": source_ref.resolved_as,
            "revision": source_ref.revision,
            "branch": source_ref.branch,
            "indices": source.indices,
            "at": at,
            "count": item_summaries.len(),
            "items": item_summaries,
        }));
    }

    edit::validate_items(&items)?;
    for item in &items {
        super::super::validate_typed_item(item)?;
    }
    store::validate_attachment_items(conn, &items)?;

    let planned_hash = store::preview_hash(&items)?;
    let revision_preexisting = store::revision_exists(conn, &planned_hash)?;
    let parents: Vec<lineage::MergeParent> = raw_parents
        .into_iter()
        .filter(|parent| {
            !(parent.kind == "revision" && parent.id == planned_hash)
                && !(parent.kind == "branch" && parent.revision == planned_hash)
        })
        .map(|parent| lineage::MergeParent {
            kind: parent.kind,
            id: parent.id,
            revision: parent.revision,
            provenance: json!({"uses": parent.uses}),
        })
        .collect();
    let source_map = lineage::item_sources(&items);
    let source_provenance: Vec<Value> = source_map
        .iter()
        .map(|((source, revision), count)| {
            json!({"source": source, "revision": revision, "items": count})
        })
        .collect();
    let item_count = items.len();
    let mut diff = diff_report(&base_items, &items, true);
    diff["left"] = json!(base_ref.revision);
    diff["right"] = json!(planned_hash);
    let base_json = json!({
        "selector": base_ref.input,
        "resolved_as": base_ref.resolved_as,
        "revision": base_ref.revision,
        "branch": base_ref.branch,
    });
    let parent_json = parents_json(&parents);

    if request.preview {
        let head = match &request.name {
            Some(name) => {
                let previous = store::check_head(conn, name, request.expected.as_deref())?;
                Some(json!({
                    "name": name,
                    "expected": request.expected,
                    "previous": previous,
                    "revision": planned_hash,
                    "moved": false,
                    "would_move": previous.as_deref() != Some(planned_hash.as_str()),
                    "applied": false,
                }))
            }
            None => None,
        };
        return Ok(json!({
            "preview": true,
            "applied": false,
            "created": false,
            "revision": planned_hash,
            "revision_preexisting": revision_preexisting,
            "would_create_revision": !revision_preexisting,
            "item_count": item_count,
            "items": items,
            "base": base_json,
            "sources": source_plans,
            "lineage": {
                "parents": parent_json,
                "sources": source_provenance,
                "recorded": false,
            },
            "head": head,
            "diff": diff,
        }));
    }

    let tx = conn
        .unchecked_transaction()
        .context("begin branch merge transaction")?;
    let previous_head: Option<String> = match &request.name {
        Some(name) => store::check_head(&tx, name, request.expected.as_deref())?,
        None => None,
    };
    let (hash, created) = store::save_in_tx(&tx, &items).context("persist merged revision")?;
    ensure!(
        hash == planned_hash,
        "merged revision hash changed while persisting"
    );
    if created {
        lineage::record_merge_lineage(&tx, &hash, &parents, &source_map)
            .context("record merge lineage")?;
    }
    if let Some(name) = &request.name {
        store::set_head(
            &tx,
            name,
            request.expected.as_deref(),
            Some(&hash),
            "branch_merge",
        )?;
    }
    store::items(&tx, &hash).context("verify merged revision")?;
    tx.commit().context("commit branch merge")?;

    let head = request.name.as_ref().map(|name| {
        json!({
            "name": name,
            "expected": request.expected,
            "previous": previous_head,
            "revision": hash,
            "moved": previous_head.as_deref() != Some(hash.as_str()),
            "applied": true,
        })
    });
    Ok(json!({
        "preview": false,
        "applied": true,
        "created": created,
        "revision": hash,
        "revision_preexisting": revision_preexisting,
        "item_count": item_count,
        "items": items,
        "base": base_json,
        "sources": source_plans,
        "lineage": {
            "parents": parent_json,
            "sources": source_provenance,
            "recorded": created,
        },
        "head": head,
        "diff": diff,
    }))
}
