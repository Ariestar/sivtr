//! Resolve archive references and materialize derived branches.
//!
//! The `branch_*` operation family extends the original single-parent fork
//! with a persistent, reverse-lookupable lineage DAG:
//!
//! - `branch_graph` returns visual-tree nodes, edges and diff summaries.
//! - `branch_compare` resolves first fork points, common ancestors and diffs.
//! - `branch_merge` extracts selected turns from other versions into a new
//!   immutable revision, optionally moving a named head with CAS.
//! - `branch_workspace` associates workspace checkpoints with versions/branches
//!   and delegates restore to the explicit `workspace_restore` path.
//!
//! Exact request/response examples live in the module rustdoc of
//! `branch/lineage.rs`, `branch/merge.rs` and `branch/workspace.rs`.

mod lineage;
mod merge;
mod workspace;

#[cfg(test)]
mod tests;

/// Project one already-executed branch response for interactive/Web clients.
/// Trusted CLI `execute` keeps the raw daemon payload.
pub(super) fn project_interactive(op: &str, value: &mut Value) {
    match op {
        "branch_workspace" => workspace::project_interactive(value),
        "branch_graph" => lineage::project_interactive(value),
        _ => {}
    }
    super::project_local_paths(value);
}

use super::{edit::Item, store};
use crate::archive::{session_crud, session_store};
use crate::record::{MessageRole, WorkRecord, WorkRef};
use crate::session::{project, Session, SessionEvent, SessionId};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Execute one `branch_*` request.
pub(super) fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let (op, fields) = super::split_request(request)?;
    lineage::ensure_schema(conn)?;
    match op.as_str() {
        "branch_graph" => lineage::graph(conn, fields),
        "branch_compare" => lineage::compare(conn, fields),
        "branch_merge" => merge::execute(conn, fields),
        "branch_workspace" => workspace::execute(conn, fields),
        _ => bail!("unknown branch operation `{op}`"),
    }
}

/// Position-level changes between two selections. Shared by `diff`,
/// `branch_compare`, `branch_merge` and graph edges so all report the same
/// shape: `{index, before, after}` with 1-based indices.
pub(super) fn diff_changes(left: &[Item], right: &[Item]) -> Vec<Value> {
    (0..left.len().max(right.len()))
        .filter(|&i| left.get(i) != right.get(i))
        .map(|i| json!({"index": i + 1, "before": left.get(i), "after": right.get(i)}))
        .collect()
}

/// Structural diff counts for manifest entries or items compared by the same
/// position-level equality.
pub(super) fn diff_counts_value<T>(
    left: &[T],
    right: &[T],
    equal: impl Fn(&T, &T) -> bool,
) -> Value {
    let mut changed = 0usize;
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut unchanged = 0usize;
    for i in 0..left.len().max(right.len()) {
        match (left.get(i), right.get(i)) {
            (Some(a), Some(b)) if equal(a, b) => unchanged += 1,
            (Some(_), Some(_)) => changed += 1,
            (None, Some(_)) => added += 1,
            (Some(_), None) => removed += 1,
            (None, None) => break,
        }
    }
    json!({
        "changed": changed,
        "added": added,
        "removed": removed,
        "unchanged": unchanged,
    })
}

/// Structural diff counts plus, when requested, the exact change entries.
pub(super) fn diff_report(left: &[Item], right: &[Item], include_changes: bool) -> Value {
    let mut report = diff_counts_value(left, right, |a, b| a == b);
    if include_changes {
        report["changes"] = Value::Array(diff_changes(left, right));
    }
    report
}

pub(super) fn selection(conn: &Connection, refs: &[WorkRef]) -> Result<String> {
    ensure!(!refs.is_empty(), "empty selection");
    let items = session_store::read_snapshot(conn, || {
        let mut sources = BTreeMap::new();
        let mut items = Vec::with_capacity(refs.len());
        for anchor in refs {
            ensure!(anchor.is_local(), "cannot capture mounted records");
            let source = anchor.session();
            if !sources.contains_key(source) {
                let session = session_store::load_in_snapshot(conn, &SessionId::new(source)?)?
                    .context("missing selected session")?;
                ensure!(
                    session.id.as_str() == source,
                    "a canonical reference is required"
                );
                let row = session_store::SessionQuery::parse(source)?
                    .resolve_row(conn)?
                    .context("missing selected session")?;
                let revision = store::snapshot_revision(conn, row, &session.body)?;
                sources.insert(source, (revision, project(&session)?));
            }
            let (revision, records) = &sources[source];
            let mut record = records
                .iter()
                .find(|r| r.work_ref.index() == anchor.index())
                .context("missing selected record")?
                .clone();
            record.work_ref = anchor.clone();
            if anchor.part().is_some() {
                let part = record
                    .part_for_at(anchor.at)
                    .context("missing selected part")?
                    .clone();
                record.parts = vec![part];
                record.title.clear();
                record.cwd = None;
                record.session.path = None;
            }
            items.push(Item {
                source: source.into(),
                revision: revision.clone(),
                index: anchor.index() as u64,
                kind: "record".into(),
                record_ref: Some(anchor.to_string()),
                value: serde_json::to_value(record)?,
            });
        }
        Ok(items)
    })?;
    store::save(conn, &items)
}

/// Studio actions must not implicitly upload a new branch (including one assembled
/// from a local-only or mounted source). Reserve its policy before it becomes visible.
pub(super) fn reserve_local(
    conn: &Connection,
    session: &Session,
) -> Result<super::drive::policy::Target> {
    let target = session_crud::local_branch_target(session);
    super::drive::policy::reserve_local(conn, &target)?;
    Ok(target)
}

/// Record the in-session lineage edge for real derived revisions (`edit`,
/// `compose`, `insert`, `split`, ...). Callers save the revision and call this
/// inside one transaction; pre-existing content hashes keep their original
/// parent chain and never gain a self or fake parent edge.
pub(super) fn record_derivation_lineage(
    conn: &Connection,
    revision: &str,
    relation: &str,
    parents: &[String],
    items: &[Item],
) -> Result<()> {
    lineage::record_derivation_lineage(conn, revision, relation, parents, items)
}

pub(super) fn fork(conn: &Connection, revision: &str) -> Result<Value> {
    lineage::ensure_schema(conn)?;
    let items = store::items(conn, revision)?;
    let sources: BTreeSet<_> = items.iter().map(|i| i.source.as_str()).collect();
    let mut source_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut events = vec![];
    let mut blobs = BTreeMap::new();
    for (pos, item) in items.iter().enumerate() {
        *source_counts
            .entry((item.source.clone(), item.revision.clone()))
            .or_insert(0) += 1;
        let event = if item.kind == "record" {
            let record: WorkRecord =
                serde_json::from_value(item.value.clone()).context("invalid derived record")?;
            SessionEvent::Message {
                role: MessageRole::User,
                text: format!("[Quoted record {}]\n{}", pos + 1, record.combined_text()),
                at: None,
            }
        } else {
            serde_json::from_value(item.value.clone())
                .context("invalid derived event; cannot materialize branch")?
        };
        if let SessionEvent::Attachment { hash, bytes, .. } = &event {
            let data = store::blob(conn, hash)?;
            ensure!(data.len() as u64 == *bytes, "attachment length mismatch");
            blobs.insert(hash.clone(), data);
        }
        events.push(event);
    }
    let mut branch = Session::from_events(SessionId::now_v7(), "acp", events);
    branch.attachments = blobs;
    let parent = sources
        .first()
        .filter(|_| sources.len() == 1)
        .map(|parent| SessionId::new(*parent))
        .transpose()?;
    let target = session_crud::local_branch_target(&branch);
    let ingested = session_crud::create_archive_branch(
        conn,
        session_crud::ArchiveBranch {
            session: &branch,
            parent: parent.as_ref(),
            attachments: &[],
            studio_revision: Some(revision),
        },
    )?;
    if let Err(error) = record_fork_lineage(conn, ingested.as_str(), revision, &source_counts) {
        let cleanup = (|| -> Result<()> {
            lineage::remove_branch_lineage(conn, ingested.as_str())
                .context("remove partially created fork lineage")?;
            session_crud::rollback_archive_branch(conn, Some(&ingested), &target)
        })();
        return Err(match cleanup {
            Ok(()) => error,
            Err(cleanup) => error.context(format!("fork rollback failed: {cleanup:#}")),
        });
    }
    let source_revisions: Vec<_> = source_counts
        .iter()
        .map(|((source, snapshot), count)| {
            json!({"source": source, "revision": snapshot, "items": count})
        })
        .collect();
    Ok(json!({
        "session_id": ingested.as_str(),
        "revision": revision,
        "sources": sources,
        "source_revisions": source_revisions,
        "native": false,
    }))
}

fn record_fork_lineage(
    conn: &Connection,
    child: &str,
    revision: &str,
    source_counts: &BTreeMap<(String, String), usize>,
) -> Result<()> {
    let tx = conn
        .unchecked_transaction()
        .context("begin branch lineage transaction")?;
    lineage::record_fork_lineage(&tx, child, revision, source_counts)
        .context("record branch lineage")?;
    tx.commit().context("record branch lineage")
}

pub(super) fn inspect(conn: &Connection, revision: &str) -> Result<Value> {
    let items = store::items(conn, revision)?;
    let mut stmt=conn.prepare("SELECT 'view',name FROM studio.heads JOIN studio.timeline USING(name,position) WHERE revision=?1 UNION ALL SELECT 'checkpoint',name FROM studio.checkpoints WHERE revision=?1 UNION ALL SELECT 'branch',session FROM studio.branches WHERE revision=?1")?;
    let references = stmt
        .query_map([revision], |r| {
            Ok(json!({"kind":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut size = 0;
    let mut origins = vec![];
    for item in &items {
        let bytes = serde_json::to_vec(&item.value)?.len();
        size += bytes;
        origins.push(json!({"source":item.source,"revision":item.revision,"index":item.index,"kind":item.kind,"bytes":bytes,"attachment":item.value.get("hash")}));
    }
    Ok(
        json!({"revision":revision,"references":references,"origins":origins,"bytes":size,"marks":super::marks(conn,revision)?}),
    )
}
