//! Persistent branch lineage, visual-tree graph and ancestry comparison.
//!
//! Requests:
//!
//! ```json
//! {"op":"branch_graph"}
//! {"op":"branch_graph","revision":"<hash>","include_diff":true}
//! {"op":"branch_compare","left":"view:work","right":"branch:<canonical-id>"}
//! ```
//!
//! `branch_graph` accepts at most one focus selector (`branch`, `revision`,
//! `source`, `node`, `view` or `checkpoint`) and returns the connected
//! component for that node, or the whole Studio lineage graph when none is
//! supplied. Every node has stable `parents`/`children` node ids. Revision and
//! content edges carry `{changed, added, removed, unchanged}` diff counts;
//! `include_diff` adds the exact `{index, before, after}` entries.
//!
//! Lineage is stored in `studio.db`, independent of the rebuildable archive:
//! `lineage_edges` is the reverse-indexed parent/child DAG, `lineage_sources`
//! records `(source, source revision)` provenance for branches and merged
//! revisions, and legacy `studio.branches` plus archive
//! `sessions.parent_global_id`/`relation` rows stay readable for existing
//! databases. Traversal deduplicates repeated edges and detects cycles instead
//! of looping.

use super::super::{edit::Item, store};
use super::diff_report;
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS studio.lineage_edges (
    child_kind TEXT NOT NULL,
    child_id TEXT NOT NULL,
    parent_kind TEXT NOT NULL,
    parent_id TEXT NOT NULL,
    relation TEXT NOT NULL,
    parent_revision TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL DEFAULT 0,
    provenance TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (child_kind, child_id, parent_kind, parent_id, relation, parent_revision, position)
);
CREATE INDEX IF NOT EXISTS studio.lineage_edges_parent
    ON lineage_edges(parent_kind, parent_id);
CREATE INDEX IF NOT EXISTS studio.lineage_edges_child
    ON lineage_edges(child_kind, child_id);
CREATE TABLE IF NOT EXISTS studio.lineage_sources (
    owner_kind TEXT NOT NULL,
    owner_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    source TEXT NOT NULL,
    source_revision TEXT NOT NULL,
    item_count INTEGER NOT NULL,
    PRIMARY KEY (owner_kind, owner_id, source, source_revision)
);
CREATE INDEX IF NOT EXISTS studio.lineage_sources_source
    ON lineage_sources(source, source_revision);
CREATE TABLE IF NOT EXISTS studio.branch_workspace_links (
    target_kind TEXT NOT NULL,
    target_id TEXT NOT NULL,
    checkpoint_id TEXT NOT NULL,
    revision TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (target_kind, target_id, checkpoint_id)
);
CREATE INDEX IF NOT EXISTS studio.branch_workspace_links_checkpoint
    ON branch_workspace_links(checkpoint_id);
";

pub(super) fn ensure_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)
        .context("initialize branch lineage store")
}

fn table_exists(conn: &Connection, schema: &str, table: &str) -> Result<bool> {
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM {schema}.sqlite_master WHERE type='table' AND name=?1)"
    );
    conn.query_row(&sql, [table], |row| row.get::<_, bool>(0))
        .context("check sqlite table existence")
}

fn source_counts<'a>(
    pairs: impl Iterator<Item = (&'a str, &'a str)>,
) -> BTreeMap<(String, String), usize> {
    let mut sources = BTreeMap::new();
    for (source, revision) in pairs {
        *sources
            .entry((source.to_string(), revision.to_string()))
            .or_insert(0) += 1;
    }
    sources
}

pub(super) fn item_sources(items: &[Item]) -> BTreeMap<(String, String), usize> {
    source_counts(
        items
            .iter()
            .map(|item| (item.source.as_str(), item.revision.as_str())),
    )
}

fn entry_sources(entries: &[store::Entry]) -> BTreeMap<(String, String), usize> {
    source_counts(
        entries
            .iter()
            .map(|entry| (entry.source.as_str(), entry.revision.as_str())),
    )
}

struct EdgeInsert<'a> {
    child_kind: &'a str,
    child_id: &'a str,
    parent_kind: &'a str,
    parent_id: &'a str,
    relation: &'a str,
    parent_revision: &'a str,
    position: i64,
    provenance: Option<&'a str>,
}

fn insert_edge(conn: &Connection, edge: EdgeInsert<'_>) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO studio.lineage_edges(
            child_kind, child_id, parent_kind, parent_id, relation,
            parent_revision, position, provenance
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            edge.child_kind,
            edge.child_id,
            edge.parent_kind,
            edge.parent_id,
            edge.relation,
            edge.parent_revision,
            edge.position,
            edge.provenance,
        ],
    )
    .context("record lineage edge")?;
    Ok(())
}

pub(super) fn record_sources(
    conn: &Connection,
    owner_kind: &str,
    owner_id: &str,
    sources: &BTreeMap<(String, String), usize>,
) -> Result<()> {
    let mut statement = conn
        .prepare(
            "INSERT OR IGNORE INTO studio.lineage_sources(
                owner_kind, owner_id, position, source, source_revision, item_count
             ) VALUES (?1,?2,?3,?4,?5,?6)",
        )
        .context("prepare lineage source insert")?;
    for (position, ((source, revision), count)) in sources.iter().enumerate() {
        statement
            .execute(params![
                owner_kind,
                owner_id,
                i64::try_from(position)?,
                source,
                revision,
                i64::try_from(*count)?,
            ])
            .context("record lineage source")?;
    }
    Ok(())
}

pub(super) fn record_fork_lineage(
    conn: &Connection,
    child: &str,
    revision: &str,
    sources: &BTreeMap<(String, String), usize>,
) -> Result<()> {
    let provenance = json!({"role": "fork", "revision": revision}).to_string();
    insert_edge(
        conn,
        EdgeInsert {
            child_kind: "branch",
            child_id: child,
            parent_kind: "revision",
            parent_id: revision,
            relation: "fork",
            parent_revision: revision,
            position: 0,
            provenance: Some(&provenance),
        },
    )?;
    for (offset, ((source, snapshot), _)) in sources.iter().enumerate() {
        insert_edge(
            conn,
            EdgeInsert {
                child_kind: "branch",
                child_id: child,
                parent_kind: "session",
                parent_id: source,
                relation: "source",
                parent_revision: snapshot,
                position: i64::try_from(offset + 1)?,
                provenance: None,
            },
        )?;
    }
    let single_source = if sources.len() == 1 {
        sources.keys().next()
    } else {
        None
    };
    if let Some((source, _)) = single_source {
        let parent_provenance = json!({"role": "fork", "source": source}).to_string();
        insert_edge(
            conn,
            EdgeInsert {
                child_kind: "branch",
                child_id: child,
                parent_kind: "session",
                parent_id: source,
                relation: "fork",
                parent_revision: "",
                position: 1,
                provenance: Some(&parent_provenance),
            },
        )?;
    }
    record_sources(conn, "branch", child, sources)?;
    Ok(())
}

pub(super) fn remove_branch_lineage(conn: &Connection, child: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM studio.lineage_edges WHERE child_kind='branch' AND child_id=?1",
        [child],
    )
    .context("remove partial branch lineage edges")?;
    conn.execute(
        "DELETE FROM studio.lineage_sources WHERE owner_kind='branch' AND owner_id=?1",
        [child],
    )
    .context("remove partial branch lineage sources")?;
    conn.execute(
        "DELETE FROM studio.branch_workspace_links WHERE target_kind='branch' AND target_id=?1",
        [child],
    )
    .context("remove partial branch workspace links")?;
    conn.execute("DELETE FROM studio.branches WHERE session=?1", [child])
        .context("remove partial branch provenance")?;
    Ok(())
}

pub(super) struct MergeParent {
    pub kind: String,
    pub id: String,
    pub revision: String,
    pub provenance: Value,
}

pub(super) fn record_merge_lineage(
    conn: &Connection,
    revision: &str,
    parents: &[MergeParent],
    sources: &BTreeMap<(String, String), usize>,
) -> Result<()> {
    for (position, parent) in parents.iter().enumerate() {
        if parent.kind == "revision" && parent.id == revision {
            continue;
        }
        let provenance = serde_json::to_string(&parent.provenance)?;
        insert_edge(
            conn,
            EdgeInsert {
                child_kind: "revision",
                child_id: revision,
                parent_kind: &parent.kind,
                parent_id: &parent.id,
                relation: "merge",
                parent_revision: &parent.revision,
                position: i64::try_from(position)?,
                provenance: Some(&provenance),
            },
        )?;
    }
    record_sources(conn, "revision", revision, sources)?;
    Ok(())
}

/// Record the parent chain of a newly persisted derived revision. Existing
/// content hashes are skipped by the caller (`save_in_tx` reports `created`),
/// and self edges are rejected here so a no-op can never fabricate lineage.
pub(super) fn record_derivation_lineage(
    conn: &Connection,
    revision: &str,
    relation: &str,
    parents: &[String],
    items: &[Item],
) -> Result<()> {
    ensure_schema(conn)?;
    let provenance = json!({"role": relation}).to_string();
    let mut seen = BTreeSet::new();
    let mut position = 0i64;
    for parent in parents {
        if parent == revision || !seen.insert(parent.as_str()) {
            continue;
        }
        insert_edge(
            conn,
            EdgeInsert {
                child_kind: "revision",
                child_id: revision,
                parent_kind: "revision",
                parent_id: parent,
                relation,
                parent_revision: parent,
                position,
                provenance: Some(&provenance),
            },
        )?;
        position += 1;
    }
    record_sources(conn, "revision", revision, &item_sources(items))?;
    Ok(())
}

pub(super) fn view_revision(conn: &Connection, name: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT t.revision FROM studio.heads h
         JOIN studio.timeline t ON t.name=h.name AND t.position=h.position
         WHERE h.name=?1",
        [name],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .context("resolve view head")
}

pub(super) fn studio_checkpoint_revision(conn: &Connection, name: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT revision FROM studio.checkpoints WHERE name=?1",
        [name],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .context("resolve studio checkpoint")
}

pub(super) fn branch_revision(conn: &Connection, branch: &str) -> Result<Option<String>> {
    if let Some(revision) = conn
        .query_row(
            "SELECT revision FROM studio.branches WHERE session=?1",
            [branch],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .context("read branch revision")?
    {
        return Ok(Some(revision));
    }
    conn.query_row(
        "SELECT parent_id FROM studio.lineage_edges
         WHERE child_kind='branch' AND child_id=?1 AND parent_kind='revision'
         ORDER BY CASE relation WHEN 'fork' THEN 0 WHEN 'materialize' THEN 1 ELSE 2 END, position
         LIMIT 1",
        [branch],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .context("read branch lineage revision")
}

pub(super) fn branch_known(conn: &Connection, branch: &str) -> Result<bool> {
    if conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM studio.branches WHERE session=?1)",
            [branch],
            |row| row.get::<_, bool>(0),
        )
        .context("check branch provenance")?
    {
        return Ok(true);
    }
    if conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM studio.lineage_edges
             WHERE child_kind='branch' AND child_id=?1)",
            [branch],
            |row| row.get::<_, bool>(0),
        )
        .context("check branch lineage")?
    {
        return Ok(true);
    }
    if table_exists(conn, "main", "sessions")? {
        return conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM main.sessions WHERE global_id=?1)",
                [branch],
                |row| row.get::<_, bool>(0),
            )
            .context("check archived branch session");
    }
    Ok(false)
}

#[derive(Clone, Debug)]
pub(super) struct ResolvedRevision {
    pub input: String,
    pub resolved_as: String,
    pub revision: String,
    pub branch: Option<String>,
}

fn require_revision_exists(conn: &Connection, revision: &str, label: &str) -> Result<()> {
    ensure!(
        store::revision_exists(conn, revision)?,
        "unknown revision `{revision}` for {label}"
    );
    Ok(())
}

/// Resolve a revision selector for merge/workspace operations without
/// building the full lineage graph. Supports explicit prefixes plus bare
/// revision hashes, branch ids, view names and Studio checkpoint names.
pub(super) fn resolve_revision_ref(conn: &Connection, selector: &str) -> Result<ResolvedRevision> {
    ensure_schema(conn)?;
    ensure!(
        !selector.trim().is_empty(),
        "version selector must not be empty"
    );
    let known_prefix = selector.split_once(':').filter(|(prefix, _)| {
        matches!(
            *prefix,
            "revision" | "branch" | "view" | "checkpoint" | "session" | "source"
        )
    });
    if let Some((prefix, rest)) = known_prefix {
        return match prefix {
            "revision" => {
                require_revision_exists(conn, rest, "revision selector")?;
                Ok(ResolvedRevision {
                    input: selector.to_string(),
                    resolved_as: "revision".into(),
                    revision: rest.to_string(),
                    branch: None,
                })
            }
            "branch" => {
                ensure!(branch_known(conn, rest)?, "unknown branch `{rest}`");
                let revision = branch_revision(conn, rest)?
                    .with_context(|| format!("branch `{rest}` has no frozen revision"))?;
                require_revision_exists(conn, &revision, &format!("branch `{rest}`"))?;
                Ok(ResolvedRevision {
                    input: selector.to_string(),
                    resolved_as: "branch".into(),
                    revision,
                    branch: Some(rest.to_string()),
                })
            }
            "view" => {
                let revision = view_revision(conn, rest)?
                    .with_context(|| format!("unknown view `{rest}`"))?;
                require_revision_exists(conn, &revision, &format!("view `{rest}`"))?;
                Ok(ResolvedRevision {
                    input: selector.to_string(),
                    resolved_as: "view".into(),
                    revision,
                    branch: None,
                })
            }
            "checkpoint" => {
                let revision = studio_checkpoint_revision(conn, rest)?
                    .with_context(|| format!("unknown checkpoint `{rest}`"))?;
                require_revision_exists(conn, &revision, &format!("checkpoint `{rest}`"))?;
                Ok(ResolvedRevision {
                    input: selector.to_string(),
                    resolved_as: "checkpoint".into(),
                    revision,
                    branch: None,
                })
            }
            "session" | "source" => bail!(
                "merge requires a frozen revision, view, checkpoint or branch selector, not `{prefix}:`"
            ),
            other => bail!("unsupported selector prefix `{other}:`"),
        };
    }
    if super::super::is_sha256_hex(selector) {
        require_revision_exists(conn, selector, "revision selector")?;
        return Ok(ResolvedRevision {
            input: selector.to_string(),
            resolved_as: "revision".into(),
            revision: selector.to_string(),
            branch: None,
        });
    }
    if branch_known(conn, selector)? {
        let revision = branch_revision(conn, selector)?
            .with_context(|| format!("branch `{selector}` has no frozen revision"))?;
        require_revision_exists(conn, &revision, &format!("branch `{selector}`"))?;
        return Ok(ResolvedRevision {
            input: selector.to_string(),
            resolved_as: "branch".into(),
            revision,
            branch: Some(selector.to_string()),
        });
    }
    if let Some(revision) = view_revision(conn, selector)? {
        require_revision_exists(conn, &revision, &format!("view `{selector}`"))?;
        return Ok(ResolvedRevision {
            input: selector.to_string(),
            resolved_as: "view".into(),
            revision,
            branch: None,
        });
    }
    if let Some(revision) = studio_checkpoint_revision(conn, selector)? {
        require_revision_exists(conn, &revision, &format!("checkpoint `{selector}`"))?;
        return Ok(ResolvedRevision {
            input: selector.to_string(),
            resolved_as: "checkpoint".into(),
            revision,
            branch: None,
        });
    }
    bail!("unknown studio version `{selector}`")
}

#[derive(Clone, Debug)]
struct GraphNode {
    id: String,
    kind: &'static str,
    canonical_id: Option<String>,
    revision: Option<String>,
    snapshot_revision: Option<String>,
    available: Option<bool>,
    item_count: Option<usize>,
    local_only: Option<bool>,
    sources: Vec<Value>,
    views: Vec<String>,
    checkpoints: Vec<String>,
    workspace: Vec<Value>,
}

#[derive(Clone, Debug)]
struct GraphEdge {
    from: String,
    to: String,
    relation: String,
    parent_revision: Option<String>,
    provenance: Option<Value>,
    diff: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EdgeKey {
    from: String,
    to: String,
    relation: String,
    parent_revision: Option<String>,
}

#[derive(Clone, Debug)]
struct RevisionData {
    entries: Vec<store::Entry>,
    sources: BTreeMap<(String, String), usize>,
}

#[derive(Clone, Debug)]
pub(super) struct Graph {
    nodes: BTreeMap<String, GraphNode>,
    edges: Vec<GraphEdge>,
    duplicates: Vec<Value>,
    cycles: Vec<Value>,
    warnings: Vec<String>,
    revisions: BTreeMap<String, RevisionData>,
}

struct EdgeDbRow {
    child_kind: String,
    child_id: String,
    parent_kind: String,
    parent_id: String,
    relation: String,
    parent_revision: String,
    provenance: Option<String>,
}

struct Builder {
    nodes: BTreeMap<String, GraphNode>,
    edges: BTreeMap<EdgeKey, (GraphEdge, usize)>,
    branch_ids: BTreeSet<String>,
    warnings: Vec<String>,
}

impl Builder {
    fn ensure_branch(&mut self, canonical: &str) -> String {
        let id = format!("branch:{canonical}");
        self.nodes.entry(id.clone()).or_insert_with(|| GraphNode {
            id: id.clone(),
            kind: "branch",
            canonical_id: Some(canonical.to_string()),
            revision: None,
            snapshot_revision: None,
            available: None,
            item_count: None,
            local_only: None,
            sources: Vec::new(),
            views: Vec::new(),
            checkpoints: Vec::new(),
            workspace: Vec::new(),
        });
        id
    }

    fn ensure_revision(&mut self, hash: &str) -> String {
        let id = format!("revision:{hash}");
        self.nodes.entry(id.clone()).or_insert_with(|| GraphNode {
            id: id.clone(),
            kind: "revision",
            canonical_id: None,
            revision: Some(hash.to_string()),
            snapshot_revision: None,
            available: Some(false),
            item_count: None,
            local_only: None,
            sources: Vec::new(),
            views: Vec::new(),
            checkpoints: Vec::new(),
            workspace: Vec::new(),
        });
        id
    }

    fn ensure_session(&mut self, canonical: &str) -> String {
        if self.branch_ids.contains(canonical) {
            return self.ensure_branch(canonical);
        }
        let id = format!("session:{canonical}");
        self.nodes.entry(id.clone()).or_insert_with(|| GraphNode {
            id: id.clone(),
            kind: "session",
            canonical_id: Some(canonical.to_string()),
            revision: None,
            snapshot_revision: None,
            available: None,
            item_count: None,
            local_only: None,
            sources: Vec::new(),
            views: Vec::new(),
            checkpoints: Vec::new(),
            workspace: Vec::new(),
        });
        id
    }

    fn ensure_source(&mut self, canonical: &str, snapshot: &str) -> String {
        let session_id = self.ensure_session(canonical);
        let id = format!("source:{canonical}@{snapshot}");
        self.nodes.entry(id.clone()).or_insert_with(|| GraphNode {
            id: id.clone(),
            kind: "source",
            canonical_id: Some(canonical.to_string()),
            revision: None,
            snapshot_revision: Some(snapshot.to_string()),
            available: None,
            item_count: None,
            local_only: None,
            sources: Vec::new(),
            views: Vec::new(),
            checkpoints: Vec::new(),
            workspace: Vec::new(),
        });
        self.add_edge_once(GraphEdge {
            from: session_id,
            to: id.clone(),
            relation: "snapshot".into(),
            parent_revision: Some(snapshot.to_string()),
            provenance: None,
            diff: None,
        });
        id
    }

    fn add_edge_once(&mut self, edge: GraphEdge) {
        let key = EdgeKey {
            from: edge.from.clone(),
            to: edge.to.clone(),
            relation: edge.relation.clone(),
            parent_revision: edge.parent_revision.clone(),
        };
        self.edges.entry(key).or_insert((edge, 1));
    }

    fn add_edge_counting(&mut self, edge: GraphEdge) {
        let key = EdgeKey {
            from: edge.from.clone(),
            to: edge.to.clone(),
            relation: edge.relation.clone(),
            parent_revision: edge.parent_revision.clone(),
        };
        match self.edges.get_mut(&key) {
            Some((_, count)) => *count += 1,
            None => {
                self.edges.insert(key, (edge, 1));
            }
        }
    }
}

fn parse_provenance(value: Option<&str>) -> Option<Value> {
    value.map(|text| match serde_json::from_str::<Value>(text) {
        Ok(parsed) => parsed,
        Err(_) => Value::String(text.to_string()),
    })
}

fn node_sources_from_map(sources: &BTreeMap<(String, String), usize>) -> Vec<Value> {
    sources
        .iter()
        .map(|((source, revision), count)| {
            json!({"source": source, "revision": revision, "items": count})
        })
        .collect()
}

pub(super) fn build_graph(conn: &Connection, edge_diffs: bool) -> Result<Graph> {
    ensure_schema(conn)?;
    let archive_sessions: BTreeSet<String> = if table_exists(conn, "main", "sessions")? {
        let mut statement = conn
            .prepare("SELECT global_id FROM main.sessions")
            .context("prepare archive session scan")?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .context("scan archive sessions")?;
        let mut sessions = BTreeSet::new();
        for row in rows {
            sessions.insert(row.context("read archive session id")?);
        }
        sessions
    } else {
        BTreeSet::new()
    };
    let archive_lineage: Vec<(String, String, String)> = if archive_sessions.is_empty() {
        Vec::new()
    } else {
        let mut statement = conn
            .prepare(
                "SELECT global_id, parent_global_id, COALESCE(relation, 'fork')
                 FROM main.sessions
                 WHERE parent_global_id IS NOT NULL AND parent_global_id <> ''
                 ORDER BY global_id",
            )
            .context("prepare archive lineage scan")?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .context("scan archive lineage")?;
        let mut lineage = Vec::new();
        for row in rows {
            lineage.push(row.context("read archive lineage row")?);
        }
        lineage
    };

    let mut revisions = BTreeMap::new();
    let mut revision_ids = BTreeSet::new();
    {
        let mut statement = conn
            .prepare("SELECT hash FROM studio.revisions ORDER BY hash")
            .context("prepare revision scan")?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .context("scan revisions")?;
        let mut hashes = Vec::new();
        for row in rows {
            hashes.push(row.context("read revision hash")?);
        }
        for hash in hashes {
            let entries = store::manifest(conn, &hash)?;
            let sources = entry_sources(&entries);
            revisions.insert(hash.clone(), RevisionData { entries, sources });
            revision_ids.insert(hash);
        }
    }

    let mut studio_branches = Vec::new();
    let mut branch_ids = BTreeSet::new();
    {
        let mut statement = conn
            .prepare("SELECT session, revision FROM studio.branches ORDER BY session")
            .context("prepare studio branch scan")?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("scan studio branches")?;
        for row in rows {
            let (session, revision) = row.context("read studio branch row")?;
            branch_ids.insert(session.clone());
            revision_ids.insert(revision.clone());
            studio_branches.push((session, revision));
        }
    }

    let mut lineage_rows = Vec::new();
    {
        let mut statement = conn
            .prepare(
                "SELECT child_kind, child_id, parent_kind, parent_id, relation,
                        parent_revision, provenance
                 FROM studio.lineage_edges
                 ORDER BY child_kind, child_id, position, parent_kind, parent_id,
                          relation, parent_revision",
            )
            .context("prepare lineage edge scan")?;
        let rows = statement
            .query_map([], |row| {
                Ok(EdgeDbRow {
                    child_kind: row.get(0)?,
                    child_id: row.get(1)?,
                    parent_kind: row.get(2)?,
                    parent_id: row.get(3)?,
                    relation: row.get(4)?,
                    parent_revision: row.get(5)?,
                    provenance: row.get(6)?,
                })
            })
            .context("scan lineage edges")?;
        for row in rows {
            let row = row.context("read lineage edge")?;
            match row.child_kind.as_str() {
                "branch" => {
                    branch_ids.insert(row.child_id.clone());
                    if row.parent_kind == "branch" {
                        branch_ids.insert(row.parent_id.clone());
                    }
                    if row.parent_kind == "revision" {
                        revision_ids.insert(row.parent_id.clone());
                    }
                }
                "revision" => {
                    revision_ids.insert(row.child_id.clone());
                    match row.parent_kind.as_str() {
                        "revision" => {
                            revision_ids.insert(row.parent_id.clone());
                        }
                        "branch" => {
                            branch_ids.insert(row.parent_id.clone());
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            lineage_rows.push(row);
        }
    }
    for (child, _, _) in &archive_lineage {
        branch_ids.insert(child.clone());
    }

    let mut branch_source_rows: BTreeMap<String, Vec<(String, String, usize)>> = BTreeMap::new();
    let mut revision_source_rows: BTreeMap<String, Vec<(String, String, usize)>> = BTreeMap::new();
    {
        let mut statement = conn
            .prepare(
                "SELECT owner_kind, owner_id, source, source_revision, item_count
                 FROM studio.lineage_sources
                 ORDER BY owner_kind, owner_id, source, source_revision",
            )
            .context("prepare lineage source scan")?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })
            .context("scan lineage sources")?;
        for row in rows {
            let (owner_kind, owner_id, source, source_revision, count) =
                row.context("read lineage source")?;
            let count = usize::try_from(count).context("lineage source count is negative")?;
            match owner_kind.as_str() {
                "branch" => {
                    branch_ids.insert(owner_id.clone());
                    branch_source_rows.entry(owner_id).or_default().push((
                        source,
                        source_revision,
                        count,
                    ));
                }
                "revision" => {
                    revision_ids.insert(owner_id.clone());
                    revision_source_rows.entry(owner_id).or_default().push((
                        source,
                        source_revision,
                        count,
                    ));
                }
                _ => {}
            }
        }
    }

    let workspace_table_exists = table_exists(conn, "studio", "studio_workspace_checkpoints")?;
    let workspace_meta: BTreeMap<String, (Option<String>, Option<String>)> =
        if workspace_table_exists {
            let mut statement = conn
                .prepare(
                    "SELECT checkpoint_id, revision, label
                     FROM studio.studio_workspace_checkpoints ORDER BY checkpoint_id",
                )
                .context("prepare workspace checkpoint scan")?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                })
                .context("scan workspace checkpoints")?;
            let mut metas = BTreeMap::new();
            for row in rows {
                let (checkpoint, revision, label) = row.context("read workspace checkpoint")?;
                if let Some(revision) = &revision {
                    revision_ids.insert(revision.clone());
                }
                metas.insert(checkpoint, (revision, label));
            }
            metas
        } else {
            BTreeMap::new()
        };

    let mut workspace_explicit = Vec::new();
    if table_exists(conn, "studio", "branch_workspace_links")? {
        let mut statement = conn
            .prepare(
                "SELECT target_kind, target_id, checkpoint_id, revision, created_at
                 FROM studio.branch_workspace_links
                 ORDER BY target_kind, target_id, checkpoint_id",
            )
            .context("prepare branch workspace link scan")?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .context("scan branch workspace links")?;
        for row in rows {
            let (kind, id, checkpoint, revision, created_at) =
                row.context("read branch workspace link")?;
            match kind.as_str() {
                "branch" => {
                    branch_ids.insert(id.clone());
                }
                "revision" => {
                    revision_ids.insert(id.clone());
                }
                _ => {}
            }
            if let Some(revision) = &revision {
                revision_ids.insert(revision.clone());
            }
            workspace_explicit.push((kind, id, checkpoint, revision, created_at));
        }
    }

    let views_by_revision: BTreeMap<String, Vec<String>> = {
        let mut statement = conn
            .prepare(
                "SELECT h.name, t.revision FROM studio.heads h
                 JOIN studio.timeline t ON t.name=h.name AND t.position=h.position
                 ORDER BY h.name",
            )
            .context("prepare view head scan")?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("scan view heads")?;
        let mut views: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for row in rows {
            let (name, revision) = row.context("read view head")?;
            revision_ids.insert(revision.clone());
            views.entry(revision).or_default().push(name);
        }
        views
    };
    let checkpoints_by_revision: BTreeMap<String, Vec<String>> = {
        let mut statement = conn
            .prepare("SELECT name, revision FROM studio.checkpoints ORDER BY name")
            .context("prepare studio checkpoint scan")?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("scan studio checkpoints")?;
        let mut checkpoints: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for row in rows {
            let (name, revision) = row.context("read studio checkpoint")?;
            revision_ids.insert(revision.clone());
            checkpoints.entry(revision).or_default().push(name);
        }
        checkpoints
    };

    let mut builder = Builder {
        nodes: BTreeMap::new(),
        edges: BTreeMap::new(),
        branch_ids: branch_ids.clone(),
        warnings: Vec::new(),
    };
    for branch in &branch_ids {
        builder.ensure_branch(branch);
    }
    for revision in &revision_ids {
        builder.ensure_revision(revision);
    }

    for (session, revision) in &studio_branches {
        let branch_node = builder.ensure_branch(session);
        if let Some(node) = builder.nodes.get_mut(&branch_node) {
            node.revision.get_or_insert_with(|| revision.clone());
        }
        builder.ensure_revision(revision);
    }

    for row in lineage_rows {
        let child_node = match row.child_kind.as_str() {
            "branch" => builder.ensure_branch(&row.child_id),
            "revision" => builder.ensure_revision(&row.child_id),
            other => {
                builder.warnings.push(format!(
                    "skipped lineage edge with unsupported child kind `{other}`"
                ));
                continue;
            }
        };
        let parent_node = match row.parent_kind.as_str() {
            "branch" => builder.ensure_branch(&row.parent_id),
            "revision" => builder.ensure_revision(&row.parent_id),
            "session" => {
                if row.parent_revision.is_empty() {
                    builder.ensure_session(&row.parent_id)
                } else {
                    builder.ensure_source(&row.parent_id, &row.parent_revision)
                }
            }
            "source" => {
                if row.parent_revision.is_empty() {
                    builder.warnings.push(
                        "skipped source lineage edge without a snapshot revision".to_string(),
                    );
                    continue;
                }
                builder.ensure_source(&row.parent_id, &row.parent_revision)
            }
            other => {
                builder.warnings.push(format!(
                    "skipped lineage edge with unsupported parent kind `{other}`"
                ));
                continue;
            }
        };
        if let Some(node) = builder.nodes.get_mut(&child_node).filter(|_| {
            row.child_kind == "branch"
                && row.parent_kind == "revision"
                && matches!(row.relation.as_str(), "fork" | "materialize")
        }) {
            node.revision.get_or_insert_with(|| row.parent_id.clone());
        }
        builder.add_edge_counting(GraphEdge {
            from: parent_node,
            to: child_node,
            relation: row.relation.clone(),
            parent_revision: if row.parent_revision.is_empty() {
                None
            } else {
                Some(row.parent_revision.clone())
            },
            provenance: parse_provenance(row.provenance.as_deref()),
            diff: None,
        });
    }

    // Legacy studio.branches rows stay readable, but when the persistent
    // lineage already carries the same revision -> branch fork edge they
    // describe one relationship rather than a duplicate edge.
    for (session, revision) in &studio_branches {
        let branch_node = builder.ensure_branch(session);
        let revision_node = builder.ensure_revision(revision);
        builder.add_edge_once(GraphEdge {
            from: revision_node,
            to: branch_node,
            relation: "fork".into(),
            parent_revision: Some(revision.clone()),
            provenance: Some(json!({"source": "studio.branches"})),
            diff: None,
        });
    }

    for (child, parent, relation) in &archive_lineage {
        let child_node = builder.ensure_branch(child);
        let parent_node = builder.ensure_session(parent);
        let relation = if relation.is_empty() {
            "fork"
        } else {
            relation
        };
        builder.add_edge_once(GraphEdge {
            from: parent_node,
            to: child_node,
            relation: relation.to_string(),
            parent_revision: None,
            provenance: Some(json!({"source": "archive_lineage"})),
            diff: None,
        });
    }

    for (revision, data) in &revisions {
        let revision_node = builder.ensure_revision(revision);
        let source_values = node_sources_from_map(&data.sources);
        if let Some(node) = builder.nodes.get_mut(&revision_node) {
            node.available = Some(true);
            node.item_count = Some(data.entries.len());
            node.sources = source_values;
        }
        for ((source, snapshot), count) in &data.sources {
            let source_node = builder.ensure_source(source, snapshot);
            builder.add_edge_once(GraphEdge {
                from: source_node,
                to: revision_node.clone(),
                relation: "source".into(),
                parent_revision: Some(snapshot.clone()),
                provenance: Some(json!({"items": count})),
                diff: None,
            });
        }
    }
    for (revision, rows) in &revision_source_rows {
        if revisions.contains_key(revision) {
            continue;
        }
        let revision_node = builder.ensure_revision(revision);
        let mut node_sources = Vec::new();
        for (source, snapshot, count) in rows {
            let source_node = builder.ensure_source(source, snapshot);
            builder.add_edge_once(GraphEdge {
                from: source_node,
                to: revision_node.clone(),
                relation: "source".into(),
                parent_revision: Some(snapshot.clone()),
                provenance: Some(json!({"items": count})),
                diff: None,
            });
            node_sources.push(json!({"source": source, "revision": snapshot, "items": count}));
        }
        if let Some(node) = builder.nodes.get_mut(&revision_node) {
            node.sources = node_sources;
        }
    }

    for (branch, rows) in &branch_source_rows {
        let branch_node = builder.ensure_branch(branch);
        let mut node_sources = Vec::new();
        for (source, snapshot, count) in rows {
            let source_node = builder.ensure_source(source, snapshot);
            builder.add_edge_once(GraphEdge {
                from: source_node,
                to: branch_node.clone(),
                relation: "source".into(),
                parent_revision: Some(snapshot.clone()),
                provenance: Some(json!({"items": count})),
                diff: None,
            });
            node_sources.push(json!({"source": source, "revision": snapshot, "items": count}));
        }
        if let Some(node) = builder.nodes.get_mut(&branch_node) {
            node.sources = node_sources;
        }
    }

    for (branch, _) in &studio_branches {
        let branch_node = format!("branch:{branch}");
        let Some(branch_revision) = builder
            .nodes
            .get(&branch_node)
            .and_then(|node| node.revision.clone())
        else {
            continue;
        };
        let revision_node = format!("revision:{branch_revision}");
        let Some(revision) = builder.nodes.get(&revision_node) else {
            continue;
        };
        if builder
            .nodes
            .get(&branch_node)
            .is_some_and(|node| node.sources.is_empty())
        {
            let sources = revision.sources.clone();
            if let Some(node) = builder.nodes.get_mut(&branch_node) {
                node.sources = sources;
            }
        }
    }

    for (revision, views) in &views_by_revision {
        let node_id = format!("revision:{revision}");
        if let Some(node) = builder.nodes.get_mut(&node_id) {
            node.views = views.clone();
        }
    }
    for (revision, checkpoints) in &checkpoints_by_revision {
        let node_id = format!("revision:{revision}");
        if let Some(node) = builder.nodes.get_mut(&node_id) {
            node.checkpoints = checkpoints.clone();
        }
    }

    for branch in &branch_ids {
        let node_id = format!("branch:{branch}");
        if let Some(node) = builder.nodes.get_mut(&node_id) {
            node.available = Some(archive_sessions.contains(branch));
        }
    }
    let mut session_canonicals: BTreeSet<String> = archive_sessions.clone();
    session_canonicals.extend(
        builder
            .nodes
            .values()
            .filter(|node| node.kind == "session")
            .filter_map(|node| node.canonical_id.clone()),
    );
    for canonical in session_canonicals {
        let node_id = format!("session:{canonical}");
        if let Some(node) = builder.nodes.get_mut(&node_id) {
            node.available = Some(archive_sessions.contains(&canonical));
        }
    }
    for node in builder.nodes.values_mut() {
        if node.kind == "source" {
            node.available = Some(true);
        }
    }

    let policy_map: BTreeMap<String, String> =
        if table_exists(conn, "studio", "studio_drive_policies")? {
            let mut statement = conn
            .prepare(
                "SELECT canonical_id, COALESCE(sync_mode, '') FROM studio.studio_drive_policies",
            )
            .context("prepare drive policy scan")?;
            let rows = statement
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .context("scan drive policies")?;
            let mut policies = BTreeMap::new();
            for row in rows {
                let (canonical, mode) = row.context("read drive policy")?;
                policies.insert(canonical, mode);
            }
            policies
        } else {
            BTreeMap::new()
        };
    for branch in &branch_ids {
        let node_id = format!("branch:{branch}");
        if let Some(node) = builder.nodes.get_mut(&node_id) {
            node.local_only = policy_map.get(branch).map(|mode| mode == "local-only");
        }
    }

    let mut workspace_by_node: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (checkpoint, (revision, label)) in &workspace_meta {
        if let Some(revision) = revision {
            workspace_by_node
                .entry(format!("revision:{revision}"))
                .or_default()
                .push(json!({
                    "checkpoint": checkpoint,
                    "label": label,
                    "target_kind": "revision",
                    "target_id": revision,
                    "source": "capture_revision",
                }));
        }
    }
    for (kind, id, checkpoint, revision, created_at) in &workspace_explicit {
        let node_id = match kind.as_str() {
            "branch" => format!("branch:{id}"),
            "revision" => format!("revision:{id}"),
            _ => continue,
        };
        let (_, label) = workspace_meta
            .get(checkpoint)
            .cloned()
            .unwrap_or((None, None));
        workspace_by_node.entry(node_id).or_default().push(json!({
            "checkpoint": checkpoint,
            "label": label,
            "target_kind": kind,
            "target_id": id,
            "revision": revision,
            "source": "link",
            "created_at": created_at,
        }));
    }
    let branch_workspace_copy: Vec<(String, Vec<Value>)> = builder
        .nodes
        .values()
        .filter(|node| node.kind == "branch")
        .filter_map(|node| {
            let revision = node.revision.as_ref()?;
            let entries = workspace_by_node
                .get(&format!("revision:{revision}"))?
                .clone();
            Some((node.id.clone(), entries))
        })
        .collect();
    for (node_id, entries) in branch_workspace_copy {
        workspace_by_node
            .entry(node_id)
            .or_default()
            .extend(entries);
    }
    for (node_id, entries) in workspace_by_node {
        let Some(node) = builder.nodes.get_mut(&node_id) else {
            continue;
        };
        let mut seen = BTreeSet::new();
        node.workspace.retain(|entry| {
            let key = (
                entry["checkpoint"].as_str().unwrap_or_default().to_string(),
                entry["target_kind"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                entry["target_id"].as_str().unwrap_or_default().to_string(),
            );
            seen.insert(key)
        });
        node.workspace.extend(entries.into_iter().filter(|entry| {
            let key = (
                entry["checkpoint"].as_str().unwrap_or_default().to_string(),
                entry["target_kind"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                entry["target_id"].as_str().unwrap_or_default().to_string(),
            );
            seen.insert(key)
        }));
    }

    for revision in &revision_ids {
        if !revisions.contains_key(revision) {
            builder.warnings.push(format!(
                "revision `{revision}` is referenced by lineage but missing from the revision store"
            ));
        }
    }

    let mut edges: Vec<(GraphEdge, usize)> = builder.edges.into_values().collect::<Vec<_>>();
    if edge_diffs {
        for (edge, _) in &mut edges {
            let from_revision = effective_revision(&builder.nodes, &edge.from);
            let to_revision = effective_revision(&builder.nodes, &edge.to);
            if let (Some(from), Some(to)) = (from_revision, to_revision) {
                if let (Some(left), Some(right)) = (revisions.get(&from), revisions.get(&to)) {
                    edge.diff = Some(super::diff_counts_value(
                        &left.entries,
                        &right.entries,
                        |a, b| a == b,
                    ));
                }
            }
        }
    }
    let duplicates: Vec<Value> = edges
        .iter()
        .filter(|(_, count)| *count > 1)
        .map(|(edge, count)| {
            json!({
                "from": edge.from,
                "to": edge.to,
                "relation": edge.relation,
                "parent_revision": edge.parent_revision,
                "count": count,
            })
        })
        .collect();
    let edge_list: Vec<GraphEdge> = edges.into_iter().map(|(edge, _)| edge).collect();
    let cycles = find_cycles(&builder.nodes, &edge_list);

    Ok(Graph {
        nodes: builder.nodes,
        edges: edge_list,
        duplicates,
        cycles,
        warnings: builder.warnings,
        revisions,
    })
}

fn effective_revision(nodes: &BTreeMap<String, GraphNode>, node_id: &str) -> Option<String> {
    let node = nodes.get(node_id)?;
    match node.kind {
        "revision" | "branch" => node.revision.clone(),
        _ => None,
    }
}

fn find_cycles(nodes: &BTreeMap<String, GraphNode>, edges: &[GraphEdge]) -> Vec<Value> {
    let mut adjacency: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, edge) in edges.iter().enumerate() {
        adjacency.entry(edge.from.clone()).or_default().push(index);
    }
    for list in adjacency.values_mut() {
        list.sort_by(|a, b| {
            let left = &edges[*a];
            let right = &edges[*b];
            (left.to.as_str(), left.relation.as_str())
                .cmp(&(right.to.as_str(), right.relation.as_str()))
        });
    }
    let mut color: BTreeMap<String, u8> = BTreeMap::new();
    let mut cycles = Vec::new();
    let mut seen_cycles = BTreeSet::new();
    for start in nodes.keys() {
        if color.get(start).copied().unwrap_or(0) != 0 {
            continue;
        }
        color.insert(start.clone(), 1);
        let mut path: Vec<String> = vec![start.clone()];
        let mut path_edges: Vec<Option<usize>> = vec![None];
        let mut on_path: BTreeMap<String, usize> = BTreeMap::new();
        on_path.insert(start.clone(), 0);
        let mut stack: Vec<(String, usize)> = vec![(start.clone(), 0)];
        while let Some((current, next_index)) = stack.last().cloned() {
            let neighbors = adjacency.get(&current).cloned().unwrap_or_default();
            if let Some((_, index)) = stack.last_mut() {
                *index = next_index + 1;
            }
            if next_index < neighbors.len() {
                let edge_index = neighbors[next_index];
                let next = edges[edge_index].to.clone();
                match color.get(&next).copied().unwrap_or(0) {
                    0 => {
                        color.insert(next.clone(), 1);
                        on_path.insert(next.clone(), path.len());
                        path.push(next.clone());
                        path_edges.push(Some(edge_index));
                        stack.push((next, 0));
                    }
                    1 => {
                        if let Some(position) = on_path.get(&next).copied() {
                            let cycle_nodes = path[position..].to_vec();
                            let mut cycle_edge_indices = Vec::new();
                            for edge_index in path_edges.iter().skip(position + 1).flatten() {
                                cycle_edge_indices.push(*edge_index);
                            }
                            cycle_edge_indices.push(edge_index);
                            let key = cycle_nodes.join("->");
                            if seen_cycles.insert(key) {
                                cycles.push(json!({
                                    "nodes": cycle_nodes,
                                    "edges": cycle_edge_indices
                                        .into_iter()
                                        .map(|index| {
                                            let edge = &edges[index];
                                            json!({
                                                "from": edge.from,
                                                "to": edge.to,
                                                "relation": edge.relation,
                                            })
                                        })
                                        .collect::<Vec<_>>(),
                                }));
                            }
                        }
                    }
                    _ => {}
                }
            } else {
                stack.pop();
                on_path.remove(&current);
                path.pop();
                path_edges.pop();
                color.insert(current, 2);
            }
        }
    }
    cycles
}

impl Graph {
    fn to_value(&self) -> Value {
        let mut parents: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let mut children: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for edge in &self.edges {
            parents
                .entry(edge.to.as_str())
                .or_default()
                .push(edge.from.clone());
            children
                .entry(edge.from.as_str())
                .or_default()
                .push(edge.to.clone());
        }
        for list in parents.values_mut() {
            list.sort();
            list.dedup();
        }
        for list in children.values_mut() {
            list.sort();
            list.dedup();
        }
        let nodes: Vec<Value> = self
            .nodes
            .values()
            .map(|node| {
                let mut value = Map::new();
                value.insert("id".into(), json!(node.id));
                value.insert("kind".into(), json!(node.kind));
                if let Some(canonical) = &node.canonical_id {
                    value.insert("canonical_id".into(), json!(canonical));
                }
                if let Some(revision) = &node.revision {
                    value.insert("revision".into(), json!(revision));
                }
                if let Some(snapshot) = &node.snapshot_revision {
                    value.insert("snapshot_revision".into(), json!(snapshot));
                }
                if let Some(available) = node.available {
                    value.insert("available".into(), json!(available));
                }
                if let Some(count) = node.item_count {
                    value.insert("item_count".into(), json!(count));
                }
                if let Some(local_only) = node.local_only {
                    value.insert("local_only".into(), json!(local_only));
                }
                if matches!(node.kind, "branch" | "revision") {
                    value.insert("sources".into(), json!(node.sources));
                }
                if node.kind == "revision" {
                    value.insert("views".into(), json!(node.views));
                    value.insert("checkpoints".into(), json!(node.checkpoints));
                }
                if !node.workspace.is_empty() {
                    value.insert("workspace_checkpoints".into(), json!(node.workspace));
                }
                value.insert(
                    "parents".into(),
                    json!(parents.get(node.id.as_str()).cloned().unwrap_or_default()),
                );
                value.insert(
                    "children".into(),
                    json!(children.get(node.id.as_str()).cloned().unwrap_or_default()),
                );
                Value::Object(value)
            })
            .collect();
        let edges: Vec<Value> = self
            .edges
            .iter()
            .map(|edge| {
                let mut value = Map::new();
                value.insert("from".into(), json!(edge.from));
                value.insert("to".into(), json!(edge.to));
                value.insert("relation".into(), json!(edge.relation));
                if let Some(parent_revision) = &edge.parent_revision {
                    value.insert("parent_revision".into(), json!(parent_revision));
                }
                if let Some(provenance) = &edge.provenance {
                    value.insert("provenance".into(), provenance.clone());
                }
                value.insert("diff".into(), edge.diff.clone().unwrap_or(Value::Null));
                Value::Object(value)
            })
            .collect();
        json!({
            "nodes": nodes,
            "edges": edges,
            "cycles": self.cycles,
            "duplicates": self.duplicates,
            "warnings": self.warnings,
            "node_count": self.nodes.len(),
            "edge_count": self.edges.len(),
        })
    }

    /// Load cell payloads only for edges that remain after focus filtering.
    fn populate_changes(&mut self, conn: &Connection) -> Result<()> {
        let pairs: Vec<(Option<String>, Option<String>)> = self
            .edges
            .iter()
            .map(|edge| {
                (
                    effective_revision(&self.nodes, &edge.from),
                    effective_revision(&self.nodes, &edge.to),
                )
            })
            .collect();
        let revisions = &self.revisions;
        let mut cache: BTreeMap<String, Vec<Item>> = BTreeMap::new();
        for (edge, (from, to)) in self.edges.iter_mut().zip(pairs) {
            let (Some(from), Some(to)) = (from, to) else {
                continue;
            };
            if !revisions.contains_key(&from) || !revisions.contains_key(&to) {
                continue;
            }
            if !cache.contains_key(&from) {
                cache.insert(from.clone(), store::items(conn, &from)?);
            }
            if !cache.contains_key(&to) {
                cache.insert(to.clone(), store::items(conn, &to)?);
            }
            let (Some(left), Some(right)) = (cache.get(&from), cache.get(&to)) else {
                continue;
            };
            edge.diff = Some(diff_report(left, right, true));
        }
        Ok(())
    }

    fn filtered_focus(&self, focus_id: &str) -> Result<Graph> {
        ensure!(
            self.nodes.contains_key(focus_id),
            "unknown graph node `{focus_id}`"
        );
        let mut adjacent: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for edge in &self.edges {
            adjacent
                .entry(edge.from.as_str())
                .or_default()
                .push(edge.to.as_str());
            adjacent
                .entry(edge.to.as_str())
                .or_default()
                .push(edge.from.as_str());
        }
        let mut keep = BTreeSet::new();
        let mut queue = VecDeque::new();
        keep.insert(focus_id.to_string());
        queue.push_back(focus_id.to_string());
        while let Some(node) = queue.pop_front() {
            if let Some(neighbors) = adjacent.get(node.as_str()) {
                for neighbor in neighbors {
                    if keep.insert((*neighbor).to_string()) {
                        queue.push_back((*neighbor).to_string());
                    }
                }
            }
        }
        let nodes: BTreeMap<String, GraphNode> = self
            .nodes
            .iter()
            .filter(|(id, _)| keep.contains(*id))
            .map(|(id, node)| (id.clone(), node.clone()))
            .collect();
        let edges: Vec<GraphEdge> = self
            .edges
            .iter()
            .filter(|edge| keep.contains(&edge.from) && keep.contains(&edge.to))
            .cloned()
            .collect();
        let duplicates: Vec<Value> = self
            .duplicates
            .iter()
            .filter(|entry| {
                let from = entry["from"].as_str().unwrap_or_default();
                let to = entry["to"].as_str().unwrap_or_default();
                keep.contains(from) && keep.contains(to)
            })
            .cloned()
            .collect();
        let cycles: Vec<Value> = self
            .cycles
            .iter()
            .filter(|cycle| {
                cycle["nodes"].as_array().is_some_and(|nodes| {
                    nodes
                        .iter()
                        .filter_map(Value::as_str)
                        .all(|node| keep.contains(node))
                })
            })
            .cloned()
            .collect();
        let revisions = self
            .revisions
            .iter()
            .filter(|(hash, _)| nodes.contains_key(&format!("revision:{hash}")))
            .map(|(hash, data)| (hash.clone(), data.clone()))
            .collect();
        Ok(Graph {
            nodes,
            edges,
            duplicates,
            cycles,
            warnings: self.warnings.clone(),
            revisions,
        })
    }
}

fn ancestors_set(start: &str, parents: &BTreeMap<String, Vec<String>>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    seen.insert(start.to_string());
    queue.push_back(start.to_string());
    while let Some(node) = queue.pop_front() {
        if let Some(list) = parents.get(&node) {
            for parent in list {
                if seen.insert(parent.clone()) {
                    queue.push_back(parent.clone());
                }
            }
        }
    }
    seen
}

fn ancestor_distances(
    start: &str,
    parents: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, usize> {
    let mut distances = BTreeMap::new();
    let mut queue = VecDeque::new();
    distances.insert(start.to_string(), 0usize);
    queue.push_back(start.to_string());
    while let Some(node) = queue.pop_front() {
        let distance = distances.get(&node).copied().unwrap_or(0);
        if let Some(list) = parents.get(&node) {
            for parent in list {
                if let Entry::Vacant(slot) = distances.entry(parent.clone()) {
                    slot.insert(distance.saturating_add(1));
                    queue.push_back(parent.clone());
                }
            }
        }
    }
    distances
}

fn parent_map(graph: &Graph) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = graph
        .nodes
        .keys()
        .map(|id| (id.clone(), Vec::new()))
        .collect();
    for edge in &graph.edges {
        map.entry(edge.to.clone())
            .or_default()
            .push(edge.from.clone());
    }
    for list in map.values_mut() {
        list.sort();
        list.dedup();
    }
    map
}

fn upstream_ids(distances: &BTreeMap<String, usize>, start: &str) -> Vec<String> {
    let mut entries: Vec<(usize, &String)> = distances
        .iter()
        .filter(|(id, _)| id.as_str() != start)
        .map(|(id, distance)| (*distance, id))
        .collect();
    entries.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(right.1)));
    entries.into_iter().map(|(_, id)| id.clone()).collect()
}

#[derive(Clone, Debug)]
struct ResolvedSelector {
    input: String,
    resolved_as: String,
    node_id: String,
    kind: String,
    canonical_id: Option<String>,
    branch: Option<String>,
    revision: Option<String>,
}

fn resolved_from_node(
    graph: &Graph,
    input: &str,
    resolved_as: &str,
    node_id: &str,
) -> Result<ResolvedSelector> {
    let node = graph
        .nodes
        .get(node_id)
        .with_context(|| format!("resolved node `{node_id}` is missing"))?;
    Ok(ResolvedSelector {
        input: input.to_string(),
        resolved_as: resolved_as.to_string(),
        node_id: node_id.to_string(),
        kind: node.kind.to_string(),
        canonical_id: node.canonical_id.clone(),
        branch: if node.kind == "branch" {
            node.canonical_id.clone()
        } else {
            None
        },
        revision: match node.kind {
            "revision" | "branch" => node.revision.clone(),
            _ => None,
        },
    })
}

fn resolve_selector(conn: &Connection, graph: &Graph, selector: &str) -> Result<ResolvedSelector> {
    ensure!(
        !selector.trim().is_empty(),
        "studio reference selector must not be empty"
    );
    let known_prefix = selector.split_once(':').filter(|(prefix, _)| {
        matches!(
            *prefix,
            "revision" | "branch" | "view" | "checkpoint" | "session" | "source" | "node"
        )
    });
    if let Some((prefix, rest)) = known_prefix {
        return match prefix {
            "revision" => {
                let node_id = format!("revision:{rest}");
                ensure!(
                    graph.nodes.contains_key(&node_id),
                    "unknown revision `{rest}`"
                );
                resolved_from_node(graph, selector, "revision", &node_id)
            }
            "node" => {
                ensure!(
                    graph.nodes.contains_key(rest),
                    "unknown graph node `{rest}`"
                );
                let kind = graph.nodes.get(rest).map(|node| node.kind).unwrap_or("");
                resolved_from_node(graph, selector, kind, rest)
            }
            "branch" => {
                let node_id = format!("branch:{rest}");
                ensure!(
                    graph.nodes.contains_key(&node_id),
                    "unknown branch `{rest}`"
                );
                resolved_from_node(graph, selector, "branch", &node_id)
            }
            "session" => {
                let node_id = if graph.nodes.contains_key(&format!("branch:{rest}")) {
                    format!("branch:{rest}")
                } else if graph.nodes.contains_key(&format!("session:{rest}")) {
                    format!("session:{rest}")
                } else {
                    bail!("unknown session `{rest}`");
                };
                resolved_from_node(graph, selector, "session", &node_id)
            }
            "view" => {
                let revision =
                    view_revision(conn, rest)?.with_context(|| format!("unknown view `{rest}`"))?;
                let node_id = format!("revision:{revision}");
                ensure!(
                    graph.nodes.contains_key(&node_id),
                    "view `{rest}` points to missing revision `{revision}`"
                );
                resolved_from_node(graph, selector, "view", &node_id)
            }
            "checkpoint" => {
                let revision = studio_checkpoint_revision(conn, rest)?
                    .with_context(|| format!("unknown checkpoint `{rest}`"))?;
                let node_id = format!("revision:{revision}");
                ensure!(
                    graph.nodes.contains_key(&node_id),
                    "checkpoint `{rest}` points to missing revision `{revision}`"
                );
                resolved_from_node(graph, selector, "checkpoint", &node_id)
            }
            "source" => {
                let node_id = format!("source:{rest}");
                if graph.nodes.contains_key(&node_id) {
                    return resolved_from_node(graph, selector, "source", &node_id);
                }
                let candidates: Vec<String> = graph
                    .nodes
                    .values()
                    .filter(|node| {
                        node.kind == "source" && node.canonical_id.as_deref() == Some(rest)
                    })
                    .map(|node| node.id.clone())
                    .collect();
                ensure!(
                    candidates.len() == 1,
                    "source selector `{selector}` must address one snapshot (found {})",
                    candidates.len()
                );
                resolved_from_node(graph, selector, "source", &candidates[0])
            }
            _ => bail!("unsupported selector prefix `{prefix}:`"),
        };
    }
    if super::super::is_sha256_hex(selector) {
        let node_id = format!("revision:{selector}");
        ensure!(
            graph.nodes.contains_key(&node_id),
            "unknown revision `{selector}`"
        );
        return resolved_from_node(graph, selector, "revision", &node_id);
    }
    let branch_id = format!("branch:{selector}");
    if graph.nodes.contains_key(&branch_id) {
        return resolved_from_node(graph, selector, "branch", &branch_id);
    }
    if let Some(revision) = view_revision(conn, selector)? {
        let node_id = format!("revision:{revision}");
        ensure!(
            graph.nodes.contains_key(&node_id),
            "view `{selector}` points to missing revision `{revision}`"
        );
        return resolved_from_node(graph, selector, "view", &node_id);
    }
    if let Some(revision) = studio_checkpoint_revision(conn, selector)? {
        let node_id = format!("revision:{revision}");
        ensure!(
            graph.nodes.contains_key(&node_id),
            "checkpoint `{selector}` points to missing revision `{revision}`"
        );
        return resolved_from_node(graph, selector, "checkpoint", &node_id);
    }
    let session_id = format!("session:{selector}");
    if graph.nodes.contains_key(&session_id) {
        return resolved_from_node(graph, selector, "session", &session_id);
    }
    bail!("unknown studio reference `{selector}`")
}

fn resolved_json(resolved: &ResolvedSelector) -> Value {
    json!({
        "selector": resolved.input,
        "resolved_as": resolved.resolved_as,
        "node": resolved.node_id,
        "kind": resolved.kind,
        "canonical_id": resolved.canonical_id,
        "branch": resolved.branch,
        "revision": resolved.revision,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphRequest {
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    revision: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    node: Option<String>,
    #[serde(default)]
    view: Option<String>,
    #[serde(default)]
    checkpoint: Option<String>,
    #[serde(default)]
    include_diff: bool,
}

fn resolve_focus(conn: &Connection, graph: &Graph, kind: &str, value: &str) -> Result<String> {
    match kind {
        "branch" => {
            let rest = value.strip_prefix("branch:").unwrap_or(value);
            let node_id = format!("branch:{rest}");
            ensure!(
                graph.nodes.contains_key(&node_id),
                "unknown branch `{rest}`"
            );
            Ok(node_id)
        }
        "revision" => {
            let rest = value.strip_prefix("revision:").unwrap_or(value);
            let node_id = format!("revision:{rest}");
            ensure!(
                graph.nodes.contains_key(&node_id),
                "unknown revision `{rest}`"
            );
            Ok(node_id)
        }
        "node" => {
            ensure!(
                graph.nodes.contains_key(value),
                "unknown graph node `{value}`"
            );
            Ok(value.to_string())
        }
        "view" => {
            let rest = value.strip_prefix("view:").unwrap_or(value);
            let revision =
                view_revision(conn, rest)?.with_context(|| format!("unknown view `{rest}`"))?;
            let node_id = format!("revision:{revision}");
            ensure!(
                graph.nodes.contains_key(&node_id),
                "view `{rest}` points to missing revision `{revision}`"
            );
            Ok(node_id)
        }
        "checkpoint" => {
            let rest = value.strip_prefix("checkpoint:").unwrap_or(value);
            let revision = studio_checkpoint_revision(conn, rest)?
                .with_context(|| format!("unknown checkpoint `{rest}`"))?;
            let node_id = format!("revision:{revision}");
            ensure!(
                graph.nodes.contains_key(&node_id),
                "checkpoint `{rest}` points to missing revision `{revision}`"
            );
            Ok(node_id)
        }
        "source" => {
            if let Some(rest) = value.strip_prefix("source:") {
                let node_id = format!("source:{rest}");
                ensure!(
                    graph.nodes.contains_key(&node_id),
                    "unknown source snapshot `{rest}`"
                );
                return Ok(node_id);
            }
            let session_id = format!("session:{value}");
            if graph.nodes.contains_key(&session_id) {
                return Ok(session_id);
            }
            let branch_id = format!("branch:{value}");
            if graph.nodes.contains_key(&branch_id) {
                return Ok(branch_id);
            }
            let candidates: Vec<String> = graph
                .nodes
                .values()
                .filter(|node| node.kind == "source" && node.canonical_id.as_deref() == Some(value))
                .map(|node| node.id.clone())
                .collect();
            ensure!(
                candidates.len() == 1,
                "source focus `{value}` must address one snapshot (found {})",
                candidates.len()
            );
            Ok(candidates[0].clone())
        }
        other => bail!("unsupported graph focus `{other}`"),
    }
}

pub(super) fn graph(conn: &Connection, fields: Map<String, Value>) -> Result<Value> {
    let request: GraphRequest = super::super::parse_fields(fields, "branch_graph")?;
    ensure_schema(conn)?;
    let mut selectors = Vec::new();
    if let Some(value) = &request.branch {
        selectors.push(("branch", value.as_str()));
    }
    if let Some(value) = &request.revision {
        selectors.push(("revision", value.as_str()));
    }
    if let Some(value) = &request.source {
        selectors.push(("source", value.as_str()));
    }
    if let Some(value) = &request.node {
        selectors.push(("node", value.as_str()));
    }
    if let Some(value) = &request.view {
        selectors.push(("view", value.as_str()));
    }
    if let Some(value) = &request.checkpoint {
        selectors.push(("checkpoint", value.as_str()));
    }
    ensure!(
        selectors.len() <= 1,
        "branch_graph accepts at most one focus selector"
    );
    let graph = build_graph(conn, true)?;
    let (mut graph, focus) = match selectors.first() {
        Some((kind, value)) => {
            let focus_id = resolve_focus(conn, &graph, kind, value)?;
            (graph.filtered_focus(&focus_id)?, Some(focus_id))
        }
        None => (graph, None),
    };
    if request.include_diff {
        graph.populate_changes(conn)?;
    }
    let mut value = graph.to_value();
    if let Some(focus) = focus {
        value["focus"] = json!(focus);
    }
    Ok(value)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareRequest {
    left: String,
    right: String,
}

pub(super) fn compare(conn: &Connection, fields: Map<String, Value>) -> Result<Value> {
    let request: CompareRequest = super::super::parse_fields(fields, "branch_compare")?;
    ensure_schema(conn)?;
    let graph = build_graph(conn, false)?;
    let left = resolve_selector(conn, &graph, &request.left)?;
    let right = resolve_selector(conn, &graph, &request.right)?;
    let parents = parent_map(&graph);
    let left_distances = ancestor_distances(&left.node_id, &parents);
    let right_distances = ancestor_distances(&right.node_id, &parents);
    let common: BTreeSet<String> = left_distances
        .keys()
        .filter(|id| right_distances.contains_key(*id))
        .cloned()
        .collect();
    let mut ancestor_cache: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for node in &common {
        ancestor_cache.insert(node.clone(), ancestors_set(node, &parents));
    }
    let mut minimal: Vec<String> = common
        .iter()
        .filter(|candidate| {
            !common.iter().any(|other| {
                other != *candidate
                    && ancestor_cache
                        .get(other)
                        .is_some_and(|set| set.contains(*candidate))
            })
        })
        .cloned()
        .collect();
    let distance_sum = |id: &str| {
        left_distances
            .get(id)
            .copied()
            .unwrap_or(usize::MAX)
            .saturating_add(right_distances.get(id).copied().unwrap_or(usize::MAX))
    };
    minimal.sort_by(|a, b| distance_sum(a).cmp(&distance_sum(b)).then_with(|| a.cmp(b)));
    let mut common_ordered: Vec<String> = common.into_iter().collect();
    common_ordered.sort_by(|a, b| distance_sum(a).cmp(&distance_sum(b)).then_with(|| a.cmp(b)));
    let first_fork_point = if minimal.len() == 1 {
        Some(minimal[0].clone())
    } else {
        None
    };
    let relationship = if left.node_id == right.node_id {
        "same"
    } else if right_distances.contains_key(&left.node_id) {
        "left_is_ancestor"
    } else if left_distances.contains_key(&right.node_id) {
        "right_is_ancestor"
    } else if !common_ordered.is_empty() {
        "diverged"
    } else {
        "unrelated"
    };
    let left_sources = node_sources(&graph, &left.node_id);
    let right_sources = node_sources(&graph, &right.node_id);
    let mut common_sources = Vec::new();
    let mut source_changed = false;
    for (source, left_snapshots) in &left_sources {
        if let Some(right_snapshots) = right_sources.get(source) {
            let snapshots_match = left_snapshots == right_snapshots;
            source_changed |= !snapshots_match;
            common_sources.push(json!({
                "source": source,
                "left_snapshots": left_snapshots.iter().collect::<Vec<_>>(),
                "right_snapshots": right_snapshots.iter().collect::<Vec<_>>(),
                "snapshots_match": snapshots_match,
            }));
        }
    }
    let left_revision = left.revision.clone();
    let right_revision = right.revision.clone();
    let diff = match (&left_revision, &right_revision) {
        (Some(left_rev), Some(right_rev))
            if graph.revisions.contains_key(left_rev)
                && graph.revisions.contains_key(right_rev) =>
        {
            let left_items = store::items(conn, left_rev)?;
            let right_items = if left_rev == right_rev {
                left_items.clone()
            } else {
                store::items(conn, right_rev)?
            };
            let mut report = diff_report(&left_items, &right_items, true);
            report["left"] = json!(left_rev);
            report["right"] = json!(right_rev);
            Some(report)
        }
        _ => None,
    };
    Ok(json!({
        "left": resolved_json(&left),
        "right": resolved_json(&right),
        "relationship": relationship,
        "first_fork_point": first_fork_point,
        "first_fork_points": minimal,
        "common_ancestors": common_ordered,
        "left_upstream": upstream_ids(&left_distances, &left.node_id),
        "right_upstream": upstream_ids(&right_distances, &right.node_id),
        "left_revision": left_revision,
        "right_revision": right_revision,
        "common_sources": common_sources,
        "source_changed": source_changed,
        "diff": diff,
        "cycles": graph.cycles,
        "duplicates": graph.duplicates,
        "warnings": graph.warnings,
    }))
}

fn node_sources(graph: &Graph, node_id: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut sources: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Some(node) = graph.nodes.get(node_id) else {
        return sources;
    };
    for entry in &node.sources {
        if let (Some(source), Some(revision)) =
            (entry["source"].as_str(), entry["revision"].as_str())
        {
            sources
                .entry(source.to_string())
                .or_default()
                .insert(revision.to_string());
        }
    }
    sources
}

/// Safe projection for interactive graph nodes: workspace associations keep
/// only non-path identity/label fields.
pub(super) fn project_interactive(value: &mut Value) {
    let Some(nodes) = value.get_mut("nodes").and_then(Value::as_array_mut) else {
        return;
    };
    for node in nodes {
        let Some(object) = node.as_object_mut() else {
            continue;
        };
        let Some(Value::Array(entries)) = object.get_mut("workspace_checkpoints") else {
            continue;
        };
        for entry in entries.iter_mut() {
            let Some(fields) = entry.as_object() else {
                continue;
            };
            let mut projected = Map::new();
            for key in [
                "checkpoint",
                "label",
                "target_kind",
                "target_id",
                "revision",
                "source",
                "created_at",
            ] {
                if let Some(item) = fields.get(key) {
                    projected.insert(key.to_string(), item.clone());
                }
            }
            *entry = Value::Object(projected);
        }
    }
}
