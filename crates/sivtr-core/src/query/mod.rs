//! Workspace query orchestration.
//!
//! Aggregates terminal and agent records for a workspace, deduplicates them,
//! and normalizes session display ids. This is the shared read surface used by
//! both the CLI (`show`/`search`/`copy`/`work`/`nav`/`zoom`) and the server
//! transport (`sivtr serve`). Callers decide how to surface
//! [`QueryResult::skipped`] parse failures — the core does no printing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::agents::AgentProvider;
use crate::record::{WorkAt, WorkRecord, WorkRecordIndex, WorkRef, WorkRefSelector};
#[cfg(test)]
use crate::session_source::SessionSource;

/// Prefix of the error [`load_workspace_source`] raises when a selector
/// matches no records. An empty source is a normal browse outcome (a
/// workspace with no sessions yet), so callers treat this exact error as an
/// empty result; keep it a named constant so that contract cannot drift.
pub const NO_RECORD_FOR_SELECTOR: &str = "No record found for ref selector";

/// A session file that could not be parsed, retained so callers can warn.
#[derive(Debug, Clone)]
pub struct SkippedSession {
    /// Cache namespace of the source (`"terminal"` or a provider name).
    pub namespace: String,
    pub path: PathBuf,
    /// Rendered error message; `anyhow::Error` is not `Clone`, so the reason is
    /// stored as a string for cheap retention and reporting.
    pub error: String,
}

/// Report parse failures through the process diagnostics sink. Front-ends
/// should not each reimplement the same warning text.
pub fn warn_skipped(skipped: &[SkippedSession]) {
    for skipped in skipped {
        crate::diagnostics::warn(format!(
            "failed to parse {} session {}: {:#}",
            skipped.namespace,
            skipped.path.display(),
            skipped.error,
        ));
    }
}

/// The outcome of building a workspace record index.
#[derive(Debug, Default)]
pub struct QueryResult {
    /// Records successfully loaded, ready for `WorkRecordIndex::new`.
    pub records: Vec<WorkRecord>,
    /// Session files that failed to parse, with the reason.
    pub skipped: Vec<SkippedSession>,
}

/// Records and active anchors selected from one workspace source.
#[derive(Debug, Default)]
pub struct SourceQueryResult {
    pub records: Vec<WorkRecord>,
    pub anchors: Vec<WorkRef>,
    pub skipped: Vec<SkippedSession>,
    /// Ranking evidence for ranked fast-path results.
    pub matches: Vec<crate::workset::HitMeta>,
    /// Whether the result limit cut the ranked fast path.
    pub truncated: bool,
}

impl QueryResult {
    pub fn into_index(self) -> WorkRecordIndex {
        WorkRecordIndex::new(self.records)
    }
}

/// How much of each agent record a load must materialize.
///
/// `Light` loads records with empty `parts`: enough for session lists,
/// metadata filtering, and recency ordering. `Full` also loads part text for
/// rendering, pattern matching, and BM25 ranking (the index is built from
/// part text). Both views share one per-file stamp validation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoadMode {
    Light,
    Full,
}

impl From<LoadMode> for crate::archive::store::BlobMode {
    fn from(mode: LoadMode) -> Self {
        match mode {
            LoadMode::Full => Self::Full,
            LoadMode::Light => Self::Light,
        }
    }
}

/// Build the record index for a workspace: read every archived terminal
/// session and the given agent providers, deduplicate records, and sort
/// newest-first.
///
/// The archive is the single read surface: a stamp-gated freshness pass
/// brings it up to date first, then sessions are listed and decoded from
/// `archive.db` — native session files are only parsed by the sync engine.
///
/// `recent_sessions` truncates how many recent sessions each namespace
/// contributes.
pub fn load_workspace_records(
    providers: &[AgentProvider],
    cwd: &Path,
    recent_sessions: Option<usize>,
    mode: LoadMode,
) -> Result<QueryResult> {
    load_workspace_records_window(providers, cwd, recent_sessions, mode, None)
}

/// [`load_workspace_records`] with an optional newest-record window that is
/// applied inside SQLite. Browse and `--latest` queries decode only the head
/// of the recency order instead of the whole corpus.
pub fn load_workspace_records_window(
    providers: &[AgentProvider],
    cwd: &Path,
    recent_sessions: Option<usize>,
    mode: LoadMode,
    window: Option<crate::search::RecordWindow>,
) -> Result<QueryResult> {
    load_workspace_records_window_scoped(providers, true, cwd, recent_sessions, mode, window)
}

/// [`load_workspace_records_window`] with an explicit terminal flag. A
/// provider selector must not spend the SQL window on terminal records that
/// the selector will discard.
pub fn load_workspace_records_window_scoped(
    providers: &[AgentProvider],
    include_terminal: bool,
    cwd: &Path,
    recent_sessions: Option<usize>,
    mode: LoadMode,
    window: Option<crate::search::RecordWindow>,
) -> Result<QueryResult> {
    let mut namespaces = Vec::with_capacity(providers.len() + 1);
    if include_terminal {
        namespaces.push("terminal".to_string());
    }
    namespaces.extend(
        providers
            .iter()
            .map(|provider| provider.command_name().to_string()),
    );
    let conn = crate::archive::open()?;
    let sync_skipped = crate::archive::sync::ensure_fresh_with_conn(&conn)?;
    let blob_mode = crate::archive::store::BlobMode::from(mode);
    let mut result = QueryResult::default();
    if let Some(window) = window {
        let namespace_refs: Vec<&str> = namespaces.iter().map(String::as_str).collect();
        let (records, failed_rows) = crate::archive::store::list_recent_records(
            &conn,
            &namespace_refs,
            Some(cwd),
            &window,
            blob_mode,
        )?;
        result.records = records;
        for (_, provider, source_path) in
            crate::archive::store::session_identity_for_rows(&conn, &failed_rows)?
        {
            result.skipped.push(SkippedSession {
                namespace: provider,
                path: PathBuf::from(source_path),
                error: "failed to decode archived records".to_string(),
            });
        }
    } else {
        let listed = crate::archive::store::list_workspace_sessions(
            &conn,
            &namespaces.iter().map(String::as_str).collect::<Vec<_>>(),
            Some(cwd),
            recent_sessions,
        )?;
        result.records = decode_archived_sessions(&conn, &listed, mode, &mut result.skipped)?;
    }
    result.skipped.extend(sync_skipped);
    dedup_records(&mut result.records);
    normalize_session_display_ids_from_archive(&conn, &mut result.records, &namespaces, Some(cwd))?;
    result
        .records
        .sort_by(|a, b| b.time.primary_at().cmp(&a.time.primary_at()));
    Ok(result)
}

/// Decode one archived session's records per listed row, collecting decode
/// failures as skips so one corrupt row never hides the corpus.
fn decode_archived_sessions(
    conn: &rusqlite::Connection,
    listed: &[crate::archive::store::ListedSession],
    mode: LoadMode,
    skipped: &mut Vec<SkippedSession>,
) -> Result<Vec<WorkRecord>> {
    let blob_mode = crate::archive::store::BlobMode::from(mode);
    let rows: Vec<i64> = listed.iter().map(|session| session.row_id).collect();
    let (groups, failed_rows) = crate::archive::store::load_records_batch(conn, &rows, blob_mode)?;
    let failed: HashSet<i64> = failed_rows.into_iter().collect();
    let mut by_row: HashMap<i64, Vec<WorkRecord>> = groups.into_iter().collect();
    let mut records = Vec::new();
    for session in listed {
        if failed.contains(&session.row_id) {
            skipped.push(SkippedSession {
                namespace: session.provider.clone(),
                path: PathBuf::from(&session.source_path),
                error: "failed to decode archived records".to_string(),
            });
            continue;
        }
        if let Some(session_records) = by_row.remove(&session.row_id) {
            records.extend(session_records);
        }
    }
    Ok(records)
}

/// Load one concrete ref or selector from a workspace.
///
/// `source` is the local-shaped body (`terminal/...`, `agent`, `pi/...`).
/// Remote aliases are attached by the client after the response arrives.
pub fn load_workspace_source(
    cwd: &Path,
    source: &str,
    mode: LoadMode,
) -> Result<SourceQueryResult> {
    load_workspace_source_window(cwd, source, mode, None)
}

/// Rank a whole-source query from the postings projection and hydrate only
/// the top-k records. Returns `None` when the index cannot answer it (for
/// example an archive that predates the projection), so callers fall back to
/// the corpus path.
pub fn load_ranked_workspace(
    cwd: &Path,
    source: &str,
    query: &str,
    limit: usize,
    mode: LoadMode,
) -> Result<Option<SourceQueryResult>> {
    let selector: WorkRefSelector = source.parse()?;
    if !selector.unconstrained() {
        return Ok(None);
    }
    let providers = selector.providers();
    let mut namespaces = Vec::with_capacity(providers.len() + 1);
    if selector.includes_terminal() {
        namespaces.push("terminal".to_string());
    }
    namespaces.extend(
        providers
            .iter()
            .map(|provider| provider.command_name().to_string()),
    );
    let namespace_refs: Vec<&str> = namespaces.iter().map(String::as_str).collect();
    let conn = crate::archive::open()?;
    // Refresh on the plain connection: sync upserts open their own write
    // transactions, and a transaction started here would reject them.
    let sync_skipped = crate::archive::sync::ensure_fresh_with_conn(&conn)?;
    let tx = conn
        .unchecked_transaction()
        .context("Failed to start the ranked query")?;
    let mut ranked = crate::search::indexed::rank(
        &tx,
        &namespace_refs,
        Some(cwd),
        query,
        limit.saturating_add(1),
    )?;
    let mut seen = HashSet::new();
    ranked.retain(|hit| seen.insert(hit.reference.to_string()));
    let truncated = ranked.len() > limit;
    ranked.truncate(limit);
    if ranked.is_empty() {
        let built: bool = conn
            .query_row("SELECT EXISTS(SELECT 1 FROM postings)", [], |row| {
                row.get(0)
            })
            .context("Failed to check the postings projection")?;
        if !built {
            return Ok(None);
        }
    }
    let ids: Vec<i64> = ranked.iter().map(|hit| hit.record_id).collect();
    let ranked_ids: std::collections::HashSet<i64> = ids.iter().copied().collect();
    let loaded = crate::archive::store::load_records_by_ids(&tx, &ids, mode.into())?;
    let mut records = Vec::with_capacity(loaded.len());
    let mut scores: Vec<Option<f32>> = Vec::with_capacity(loaded.len());
    for hit in ranked {
        if let Some(record) = loaded.get(&hit.record_id) {
            records.push(record.clone());
            scores.push(Some(hit.score as f32));
        }
    }
    normalize_session_display_ids_from_archive(&tx, &mut records, &namespaces, Some(cwd))?;
    if records.len() < limit {
        let filler = crate::archive::store::list_scope_record_ids(
            &tx,
            &namespace_refs,
            Some(cwd),
            limit - records.len(),
            &ranked_ids,
        )?;
        let filler_records = crate::archive::store::load_records_by_ids(&tx, &filler, mode.into())?;
        let mut fillers: Vec<WorkRecord> = filler
            .iter()
            .filter_map(|id| filler_records.get(id).cloned())
            .collect();
        normalize_session_display_ids_from_archive(&tx, &mut fillers, &namespaces, Some(cwd))?;
        scores.extend(std::iter::repeat_n(None, fillers.len()));
        records.extend(fillers);
    }
    let matches = records
        .iter()
        .zip(scores)
        .map(|(record, score)| crate::workset::HitMeta {
            reference: record.work_ref.whole(),
            score,
            matched_part: score.and_then(|_| {
                crate::search::best_matching_part(record, query, crate::search::Field::Content)
            }),
        })
        .collect();
    let anchors = records
        .iter()
        .map(|record| record.work_ref.whole())
        .collect();
    let skipped = sync_skipped;
    tx.commit().context("Failed to finish the ranked query")?;
    Ok(Some(SourceQueryResult {
        records,
        anchors,
        skipped,
        matches,
        truncated,
    }))
}

/// Answer a pattern/exclude filter from the part-text projection: scan text
/// rows, keep the matching record ids, then hydrate just those records for the
/// caller's final Searcher pass. `None` means the archive or filter is not
/// eligible and the corpus path must run.
pub fn load_workspace_source_projected(
    cwd: &Path,
    source: &str,
    filter: &crate::search::Filter,
) -> Result<Option<SourceQueryResult>> {
    if !filter.projected_text_scan() {
        return Ok(None);
    }
    let selector: WorkRefSelector = source.parse()?;
    if !selector.unconstrained() {
        return Ok(None);
    }
    let mut namespaces = Vec::new();
    if selector.includes_terminal() {
        namespaces.push("terminal".to_string());
    }
    namespaces.extend(
        selector
            .providers()
            .iter()
            .map(|provider| provider.command_name().to_string()),
    );
    let conn = crate::archive::open()?;
    let sync_skipped = crate::archive::sync::ensure_fresh_with_conn(&conn)?;
    let projected: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_meta WHERE key = 'part_text_backfill')",
            [],
            |row| row.get(0),
        )
        .context("Failed to read the part text marker")?;
    if !projected {
        return Ok(None);
    }
    let pattern = compile_ci_line(filter.pattern.as_deref())?;
    let exclude = compile_ci_line(filter.exclude_regex.as_deref())?;
    let placeholders = (0..namespaces.len())
        .map(|offset| format!("?{}", offset + 4))
        .collect::<Vec<_>>()
        .join(",");
    let browsing_key = crate::workspace::repo_identity(cwd).unwrap_or_default();
    let cwd_norm = crate::agents::normalize_path_for_match(cwd);
    let sql = format!(
        "SELECT pt.record_id, pt.role, pt.target, pt.text
         FROM part_text pt
         JOIN sessions s ON s.id = pt.session_row
         WHERE s.provider IN ({placeholders})
           AND (?1 = 1 OR s.cwd_norm = ?2 OR (?3 != '' AND s.workspace_key = ?3))"
    );
    let mut values = vec![
        rusqlite::types::Value::Integer(0),
        rusqlite::types::Value::Text(cwd_norm),
        rusqlite::types::Value::Text(browsing_key),
    ];
    values.extend(
        namespaces
            .iter()
            .map(|namespace| rusqlite::types::Value::Text(namespace.clone())),
    );
    let mut matched = HashSet::new();
    let mut excluded = HashSet::new();
    {
        let mut stmt = conn
            .prepare(&sql)
            .context("Failed to prepare the part text scan")?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                ))
            })
            .context("Failed to read the part text scan")?;
        for row in rows {
            let (record_id, role, target, blob) =
                row.context("Failed to read the part text scan")?;
            let text = crate::archive::store::decompress_text(&blob)
                .context("Failed to decompress part text")?;
            if let Some(exclude) = &exclude {
                if line_matches(&text, exclude) {
                    excluded.insert(record_id);
                }
            }
            let kind_matches = filter
                .kind
                .is_none_or(|kind| kind.matches_parts(&role, &target));
            match &pattern {
                Some(pattern) => {
                    if kind_matches && line_matches(&text, pattern) {
                        matched.insert(record_id);
                    }
                }
                None => {
                    if kind_matches {
                        matched.insert(record_id);
                    }
                }
            }
        }
    }
    matched.retain(|id| !excluded.contains(id));
    let ids: Vec<i64> = matched.into_iter().collect();
    if ids.is_empty() {
        return Ok(Some(SourceQueryResult {
            skipped: sync_skipped,
            ..SourceQueryResult::default()
        }));
    }
    let loaded = crate::archive::store::load_records_by_ids(&conn, &ids, LoadMode::Full.into())?;
    let mut records: Vec<WorkRecord> = ids
        .iter()
        .filter_map(|id| loaded.get(id).cloned())
        .collect();
    normalize_session_display_ids_from_archive(&conn, &mut records, &namespaces, Some(cwd))?;
    let anchors = records
        .iter()
        .map(|record| record.work_ref.whole())
        .collect();
    Ok(Some(SourceQueryResult {
        records,
        anchors,
        skipped: sync_skipped,
        matches: Vec::new(),
        truncated: false,
    }))
}

fn compile_ci_line(value: Option<&str>) -> Result<Option<regex::Regex>> {
    value
        .map(|pattern| regex::Regex::new(&format!("(?i){pattern}")))
        .transpose()
        .context("Invalid filter regex")
}

fn line_matches(text: &str, pattern: &regex::Regex) -> bool {
    text.lines().any(|line| pattern.is_match(line))
}

/// [`load_workspace_source`] with an optional newest-record window. Only an
/// unconstrained selector may use it: a session/record selector needs the
/// archive's full index to resolve its target.
pub fn load_workspace_source_window(
    cwd: &Path,
    source: &str,
    mode: LoadMode,
    window: Option<crate::search::RecordWindow>,
) -> Result<SourceQueryResult> {
    if let Ok(reference) = source.parse::<WorkRef>() {
        if !reference.is_local() {
            anyhow::bail!("remote aliases are not valid inside a served source");
        }
        if let Some(provider) = reference.provider() {
            match load_exact_record(cwd, &provider, reference.session(), reference.index(), mode)? {
                ExactRecord::Record(record) => {
                    let record = *record;
                    let anchor = record.work_ref.with_at(reference.at);
                    return Ok(SourceQueryResult {
                        records: vec![record],
                        anchors: vec![anchor],
                        skipped: Vec::new(),
                        matches: Vec::new(),
                        truncated: false,
                    });
                }
                ExactRecord::OutsideWorkspace => {
                    anyhow::bail!("No record found for ref `{source}`");
                }
                ExactRecord::NoArchiveRow => {}
            }
        }
        let providers = reference
            .provider()
            .map(|provider| vec![provider])
            .unwrap_or_else(all_agent_providers);
        let result = load_workspace_records(&providers, cwd, None, mode)?;
        let index = WorkRecordIndex::new(result.records);
        let record = index
            .resolve(&reference)
            .cloned()
            .with_context(|| format!("No record found for ref `{source}`"))?;
        return Ok(SourceQueryResult {
            records: vec![record],
            anchors: vec![reference],
            skipped: result.skipped,
            matches: Vec::new(),
            truncated: false,
        });
    }

    let selector: WorkRefSelector = source.parse()?;
    if let WorkRefSelector::Agent {
        provider: Some(provider),
        session: Some(session),
        records: selected_indexes,
    } = &selector
    {
        if let Some(mut records) = load_exact_records(cwd, provider.clone(), session, mode)? {
            if let Some(indexes) = selected_indexes {
                records.retain(|record| indexes.contains(&record.work_ref.index()));
            }
            anyhow::ensure!(!records.is_empty(), "{NO_RECORD_FOR_SELECTOR} `{source}`");
            let anchors = records
                .iter()
                .map(|record| record.work_ref.whole())
                .collect();
            return Ok(SourceQueryResult {
                records,
                anchors,
                skipped: Vec::new(),
                matches: Vec::new(),
                truncated: false,
            });
        }
    }
    let providers = selector.providers();
    let effective_window = if selector.unconstrained() {
        window
    } else {
        None
    };
    let result = load_workspace_records_window_scoped(
        &providers,
        selector.includes_terminal(),
        cwd,
        None,
        mode,
        effective_window,
    )?;
    let mut exact = match &selector {
        WorkRefSelector::Terminal { session, .. } | WorkRefSelector::Agent { session, .. } => {
            session.as_deref()
        }
        WorkRefSelector::Memory => None,
    };
    let mut loaded = result.records;
    if let Some(exact_session) = exact.take() {
        // Exact precedence applies per provider: a canonical match beats a
        // display-id match, and providers without an exact match keep their
        // prefix expansion.
        let mut canonical_exact = HashSet::new();
        let mut display_exact = HashSet::new();
        for record in &loaded {
            let namespace = record.work_ref.path.namespace().to_string();
            if record.session.canonical_id.as_deref() == Some(exact_session) {
                canonical_exact.insert(namespace);
            } else if record.session.id == exact_session {
                display_exact.insert(namespace);
            }
        }
        loaded.retain(|record| {
            let namespace = record.work_ref.path.namespace();
            if canonical_exact.contains(namespace) {
                record.session.canonical_id.as_deref() == Some(exact_session)
            } else if display_exact.contains(namespace) {
                record.session.id == exact_session
            } else {
                true
            }
        });
    }
    let mut records = Vec::new();
    let mut anchors = Vec::new();

    for record in loaded {
        if !selector.matches_work_ref(&record.work_ref) {
            continue;
        }
        anchors.push(record.work_ref.whole());
        records.push(record);
    }

    if records.is_empty() {
        anyhow::bail!("{NO_RECORD_FOR_SELECTOR} `{source}`");
    }

    Ok(SourceQueryResult {
        records,
        anchors,
        skipped: result.skipped,
        matches: Vec::new(),
        truncated: false,
    })
}

/// Refresh the live session when present, then read the workspace's retained
/// copy. `None` means the archive has no row for that exact id either, so the
/// caller keeps its selector path; a row with no records returns `Some(empty)`.
/// Refresh and decode failures propagate.
fn load_exact_records(
    cwd: &Path,
    provider: AgentProvider,
    session_id: &str,
    mode: LoadMode,
) -> Result<Option<Vec<WorkRecord>>> {
    let connection = crate::archive::open()?;
    crate::archive::sync::refresh_session(&connection, &provider, session_id, cwd)?;
    let Some(meta) = crate::archive::store::session_meta_by_key(
        &connection,
        provider.command_name(),
        session_id,
    )?
    else {
        return Ok(None);
    };
    let target = crate::agents::model::WorkspaceMatchTarget::new(cwd);
    if !meta
        .cwd
        .as_deref()
        .is_some_and(|path| target.matches(Path::new(path)))
    {
        return Ok(Some(Vec::new()));
    }
    let mut records = crate::archive::store::load_records_by_key(
        &connection,
        provider.command_name(),
        session_id,
        mode.into(),
    )?
    .unwrap_or_default();
    normalize_session_display_ids_from_archive(
        &connection,
        &mut records,
        &[provider.command_name().to_string()],
        Some(cwd),
    )?;
    Ok(Some(records))
}

enum ExactRecord {
    Record(Box<WorkRecord>),
    OutsideWorkspace,
    NoArchiveRow,
}

/// Refresh one session and decode only the requested record.
fn load_exact_record(
    cwd: &Path,
    provider: &AgentProvider,
    session_id: &str,
    index: usize,
    mode: LoadMode,
) -> Result<ExactRecord> {
    let connection = crate::archive::open()?;
    crate::archive::sync::refresh_session(&connection, provider, session_id, cwd)?;
    // Resolve within the requested workspace, and only when exactly one row
    // matches. Prefix collisions keep the selector fallback path.
    let matches = crate::archive::store::session_ids_matching_in_workspace(
        &connection,
        provider.command_name(),
        session_id,
        Some(cwd),
    )?;
    let [full_id] = matches.as_slice() else {
        return Ok(ExactRecord::NoArchiveRow);
    };
    let Some(meta) =
        crate::archive::store::session_meta_by_key(&connection, provider.command_name(), full_id)?
    else {
        return Ok(ExactRecord::NoArchiveRow);
    };
    let target = crate::agents::model::WorkspaceMatchTarget::new(cwd);
    if !meta
        .cwd
        .as_deref()
        .is_some_and(|path| target.matches(Path::new(path)))
    {
        return Ok(ExactRecord::OutsideWorkspace);
    }
    Ok(
        match crate::archive::store::load_record_at(
            &connection,
            provider.command_name(),
            full_id,
            index,
            mode.into(),
        )? {
            Some(mut record) => {
                normalize_session_display_ids_from_archive(
                    &connection,
                    std::slice::from_mut(&mut record),
                    &[provider.command_name().to_string()],
                    Some(cwd),
                )?;
                ExactRecord::Record(Box::new(record))
            }
            None => ExactRecord::OutsideWorkspace,
        },
    )
}

fn all_agent_providers() -> Vec<AgentProvider> {
    AgentProvider::all()
        .iter()
        .map(|spec| spec.provider.clone())
        .collect()
}

/// Load one session file's records from the archive (either view). A missing
/// or stale archive row is an explicit error: native transcripts are ingested
/// only by the sync engine, never as a hidden query-time fallback.
pub fn load_session_records(
    namespace: &str,
    path: &Path,
    mode: LoadMode,
) -> Result<Vec<WorkRecord>> {
    let conn = crate::archive::open()?;
    crate::archive::store::load_records_by_path(&conn, namespace, path, mode.into())?
        .with_context(|| {
            format!(
                "session `{namespace}:{}` is not present or is stale in the archive; run `sivtr sync`",
                path.display()
            )
        })
}

/// Serial single-source parse path, kept for tests that drive a mocked
/// `SessionSource` (the production path decodes archived sessions).
#[cfg(test)]
fn records_from_source(
    source: &dyn SessionSource,
    cwd: &Path,
    recent_sessions: Option<usize>,
    skipped: &mut Vec<SkippedSession>,
) -> Result<Vec<WorkRecord>> {
    let mut records = Vec::new();
    let mut sessions = source.list_sessions(Some(cwd))?;
    if let Some(limit) = recent_sessions {
        sessions.truncate(limit);
    }

    for info in sessions {
        match source.parse_file(&info.path) {
            Ok(session_records) => records.extend(session_records),
            Err(error) => {
                skipped.push(SkippedSession {
                    namespace: source.namespace().to_string(),
                    path: info.path,
                    error: format!("{error:#}"),
                });
                continue;
            }
        }
    }

    Ok(records)
}

fn dedup_records(records: &mut Vec<WorkRecord>) {
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut deduped = Vec::with_capacity(records.len());

    for record in records.drain(..) {
        let key = crate::record::record_identity(&record);
        if let Some(position) = positions.get(&key).copied() {
            if record_is_better(&record, &deduped[position]) {
                deduped[position] = record;
            }
            continue;
        }

        positions.insert(key, deduped.len());
        deduped.push(record);
    }

    *records = deduped;
}

fn record_is_better(candidate: &WorkRecord, existing: &WorkRecord) -> bool {
    candidate
        .parts
        .len()
        .cmp(&existing.parts.len())
        .then_with(|| {
            candidate
                .combined_text()
                .len()
                .cmp(&existing.combined_text().len())
        })
        .then_with(|| candidate.time.primary_at().cmp(&existing.time.primary_at()))
        .is_gt()
}

#[cfg(test)]
fn normalize_session_display_ids(records: &mut [WorkRecord]) {
    let mut source_sessions: HashMap<String, Vec<String>> = HashMap::new();
    for record in records.iter() {
        let Some(canonical_id) = record.session.canonical_id.as_deref() else {
            continue;
        };
        source_sessions
            .entry(session_source_key(&record.work_ref))
            .or_default()
            .push(canonical_id.to_string());
    }
    apply_session_display_ids(records, source_sessions);
}

/// Display ids must be unique across the whole workspace, not just the
/// decoded window. Archive metadata supplies the canonical ids; record ids
/// that have not synced yet are folded in as well.
fn normalize_session_display_ids_from_archive(
    conn: &rusqlite::Connection,
    records: &mut [WorkRecord],
    namespaces: &[String],
    cwd: Option<&Path>,
) -> Result<()> {
    let namespace_refs: Vec<&str> = namespaces.iter().map(String::as_str).collect();
    // Fast path: fetch display ids only for the canonical sessions this result
    // touches. Falls back to the full workspace map when an unsynced record has
    // no frozen id yet (its prefix must not collide with every workspace id).
    let mut needed_pairs: HashSet<(String, String)> = HashSet::new();
    for record in records.iter() {
        if let Some(canonical_id) = record.session.canonical_id.as_deref() {
            needed_pairs.insert((
                session_source_key(&record.work_ref),
                canonical_id.to_string(),
            ));
        }
    }
    let canonical_ids: Vec<String> = needed_pairs
        .iter()
        .map(|(_, canonical_id)| canonical_id.clone())
        .collect();
    let relevant: HashMap<(String, String), String> =
        crate::archive::store::display_ids_for_canonical_ids(
            conn,
            &namespace_refs,
            cwd,
            &canonical_ids,
        )?
        .into_iter()
        .map(|(provider, canonical_id, display_id)| ((provider, canonical_id), display_id))
        .collect();
    if needed_pairs.iter().all(|pair| relevant.contains_key(pair)) {
        apply_display_ids(records, &relevant);
        return Ok(());
    }

    let mut display_ids: HashMap<(String, String), String> = HashMap::new();
    let mut used: HashMap<String, Vec<String>> = HashMap::new();
    for (provider, canonical_id, display_id) in
        crate::archive::store::display_ids_for_workspace(conn, &namespace_refs, cwd)?
    {
        used.entry(provider.clone())
            .or_default()
            .push(display_id.clone());
        display_ids.insert((provider, canonical_id), display_id);
    }
    // Records that have not synced yet have no frozen id; derive one that does
    // not collide with the stored prefixes.
    let mut missing: HashMap<String, Vec<String>> = HashMap::new();
    for record in records.iter() {
        let Some(canonical_id) = record.session.canonical_id.as_deref() else {
            continue;
        };
        let namespace = session_source_key(&record.work_ref);
        if display_ids.contains_key(&(namespace.clone(), canonical_id.to_string())) {
            continue;
        }
        let ids = missing.entry(namespace).or_default();
        if !ids.iter().any(|existing| existing == canonical_id) {
            ids.push(canonical_id.to_string());
        }
    }
    for (namespace, mut canonicals) in missing {
        canonicals.sort_unstable();
        canonicals.dedup();
        let mut taken = used.remove(&namespace).unwrap_or_default();
        for canonical_id in canonicals {
            let display = unique_prefix_against(&canonical_id, &taken)?;
            taken.push(display.clone());
            display_ids.insert((namespace.clone(), canonical_id), display);
        }
    }
    apply_display_ids(records, &display_ids);
    Ok(())
}

fn apply_display_ids(records: &mut [WorkRecord], display_ids: &HashMap<(String, String), String>) {
    for record in records.iter_mut() {
        let Some(canonical_id) = record.session.canonical_id.as_deref() else {
            continue;
        };
        let source_key = session_source_key(&record.work_ref);
        let Some(display_id) = display_ids.get(&(source_key, canonical_id.to_string())) else {
            continue;
        };
        if record.session.id != *display_id {
            rewrite_record_session_display_id(record, display_id);
        }
    }
}

/// Shortest prefix not already used by a frozen display id.
fn unique_prefix_against(canonical_id: &str, taken: &[String]) -> Result<String> {
    crate::workspace::unique_session_prefix(canonical_id, |candidate| {
        Ok(taken.iter().any(|existing| existing == candidate))
    })
}

#[cfg(test)]
fn apply_session_display_ids(
    records: &mut [WorkRecord],
    mut source_sessions: HashMap<String, Vec<String>>,
) {
    let mut display_ids: HashMap<(String, String), String> = HashMap::new();
    for (source_key, mut sessions) in source_sessions.drain() {
        sessions.sort_unstable();
        sessions.dedup();
        for (position, canonical_id) in sessions.iter().enumerate() {
            let display_id = compact_unique_session_id(
                canonical_id,
                sessions.get(position.wrapping_sub(1)).map(String::as_str),
                sessions.get(position + 1).map(String::as_str),
            );
            display_ids.insert((source_key.clone(), canonical_id.clone()), display_id);
        }
    }

    for record in records.iter_mut() {
        let Some(canonical_id) = record.session.canonical_id.as_deref() else {
            continue;
        };
        let source_key = session_source_key(&record.work_ref);
        let Some(display_id) = display_ids.get(&(source_key, canonical_id.to_string())) else {
            continue;
        };
        if record.session.id != *display_id {
            rewrite_record_session_display_id(record, display_id);
        }
    }
}

fn session_source_key(reference: &WorkRef) -> String {
    reference.path.namespace().to_string()
}

/// Shortest prefix that is unique among the sorted neighbours. A prefix can
/// only collide with the ids immediately before or after in sorted order, so
/// two comparisons per length replace a scan over every session.
#[cfg(test)]
fn compact_unique_session_id(
    canonical_id: &str,
    previous: Option<&str>,
    next: Option<&str>,
) -> String {
    let canonical_len = canonical_id.chars().count();
    if canonical_len <= 8 {
        return canonical_id.to_string();
    }

    for prefix_len in 8..=canonical_len {
        let candidate = prefix_chars(canonical_id, prefix_len);
        let collides = [previous, next]
            .into_iter()
            .flatten()
            .any(|other| other != canonical_id && prefix_chars(other, prefix_len) == candidate);
        if !collides {
            return candidate;
        }
    }

    canonical_id.to_string()
}

#[cfg(test)]
fn prefix_chars(value: &str, len: usize) -> String {
    value.chars().take(len).collect()
}

fn rewrite_record_session_display_id(record: &mut WorkRecord, display_id: &str) {
    record.session.id = display_id.to_string();
    // Preserve scope; only the session id in the path changes.
    record.work_ref = record.work_ref.with_session(display_id);
}

/// Query one share root for the live peer transport. Records are always
/// loaded in full because the peer renders the response; redaction is applied
/// after filtering and before the records leave the owner.
fn select_share_records(
    records: Vec<WorkRecord>,
    selection: &[WorkRef],
) -> (Vec<WorkRecord>, Vec<WorkRef>) {
    use std::collections::{HashMap, HashSet};
    let mut whole = HashSet::new();
    let mut parts: HashMap<String, HashSet<usize>> = HashMap::new();
    for anchor in selection {
        match anchor.at {
            WorkAt::Whole => {
                whole.insert(anchor.whole().to_string());
            }
            WorkAt::Part(seq) => {
                parts
                    .entry(anchor.whole().to_string())
                    .or_default()
                    .insert(seq);
            }
        }
    }
    let mut kept = Vec::new();
    let mut kept_whole = HashSet::new();
    let mut kept_parts: HashMap<String, HashSet<usize>> = HashMap::new();
    for mut record in records {
        let key = record.work_ref.whole().to_string();
        if whole.contains(&key) {
            kept_whole.insert(key);
            kept.push(record);
            continue;
        }
        if let Some(seqs) = parts.get(&key) {
            record.parts.retain(|part| seqs.contains(&part.seq));
            if !record.parts.is_empty() {
                kept_parts
                    .entry(key)
                    .or_default()
                    .extend(record.parts.iter().map(|part| part.seq));
                kept.push(record);
            }
        }
    }
    let anchors = selection
        .iter()
        .filter(|anchor| match anchor.at {
            WorkAt::Whole => kept_whole.contains(&anchor.whole().to_string()),
            WorkAt::Part(seq) => kept_parts
                .get(&anchor.whole().to_string())
                .is_some_and(|seqs| seqs.contains(&seq)),
        })
        .cloned()
        .collect();
    (kept, anchors)
}

pub fn run_on_share(
    root: &Path,
    source: &str,
    filter: crate::search::Filter,
    redact: bool,
    selection: Option<&[WorkRef]>,
) -> Result<(Vec<WorkRecord>, Vec<WorkRef>)> {
    let result = match load_workspace_source(root, source, LoadMode::Full) {
        Ok(result) => result,
        // An empty workspace has no sessions and reports an empty result
        // instead of erroring, so one empty contribution cannot abort a
        // group fan-out.
        Err(error) if error.to_string().starts_with(NO_RECORD_FOR_SELECTOR) => {
            return Ok((Vec::new(), Vec::new()));
        }
        Err(error) => return Err(error),
    };
    let (records, anchors) = match selection {
        Some(selection) => select_share_records(result.records, selection),
        None => (result.records, result.anchors),
    };
    let set = crate::workset::apply_filter(
        root.to_path_buf(),
        records,
        anchors,
        filter.for_remote_peer(),
    )?;
    let (mut records, anchors) = set.into_parts();
    if redact {
        for record in &mut records {
            *record = crate::privacy::redact_record(record)?;
        }
    }
    Ok((records, anchors))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{AgentBlock, AgentBlockKind, AgentSession};
    use crate::record::{
        MessageRole, Projection, WorkActionStatus, WorkActor, WorkContent, WorkContentBlock,
        WorkPart, WorkPartBody, WorkSessionRef, WorkTarget, WorkTime,
    };
    use crate::session_source::SessionInfo;
    use crate::test_fixtures::message_part;
    use anyhow::Result;
    use serde::Serialize;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    fn message(seq: usize, role: MessageRole, content: &str) -> WorkPart {
        message_part(seq, role, content)
    }

    /// Browse callers classify this exact error as an empty selection in either load mode.
    #[test]
    fn display_ids_use_archive_wide_prefixes() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", directory.path().join("archive"));
        let connection = crate::archive::open().unwrap();
        let mut first = crate::test_fixtures::terminal_record("copy-a", 1, "first", "x");
        first.session.canonical_id = Some("abcdef1234567890".into());
        let mut second = crate::test_fixtures::terminal_record("copy-b", 1, "second", "y");
        second.session.canonical_id = Some("abcdef1299999999".into());
        for (session, path, record) in [
            ("copy-a", "/repo/copy-a.jsonl", &first),
            ("copy-b", "/repo/copy-b.jsonl", &second),
        ] {
            let records = std::slice::from_ref(record);
            let up = crate::archive::store::SessionUpsert {
                provider: "terminal",
                session_id: session,
                source_path: Path::new(path),
                cwd: Some("/repo"),
                workspace_key: "repo-key",
                title: None,
                stamp: (1, 0, 0),
                fingerprint: 0,
                records,
                usage_events: &[],
            };
            crate::archive::store::upsert_session(&connection, &up).unwrap();
        }
        let mut records = vec![first, second];
        normalize_session_display_ids_from_archive(
            &connection,
            &mut records,
            &["terminal".to_string()],
            Some(Path::new("/repo")),
        )
        .unwrap();
        assert_eq!(records[0].session.id, "abcdef12");
        assert_eq!(records[1].session.id, "abcdef129");
    }

    #[test]
    fn exact_codex_missing_and_empty_sessions_use_selector_not_found() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("codex");
        let sessions = home.join("sessions");
        let workspace = directory.path().join("workspace");
        std::fs::create_dir_all(&sessions).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::env::set_var("CODEX_HOME", &home);
        std::env::set_var("SIVTR_HOME", directory.path().join("archive"));
        let empty = "01234567-1234-5678-9012-345678901234";
        let missing = "01234567-1234-5678-9012-345678901235";
        std::fs::write(
            sessions.join("empty.jsonl"),
            serde_json::json!({"type":"session_meta","payload":{"id":empty,"cwd":workspace}})
                .to_string()
                + "\n",
        )
        .unwrap();
        for id in [missing, empty] {
            for mode in [LoadMode::Full, LoadMode::Light] {
                let source = format!("codex/{id}");
                let error = load_workspace_source(&workspace, &source, mode).unwrap_err();
                assert_eq!(
                    error.to_string(),
                    format!("{NO_RECORD_FOR_SELECTOR} `{source}`")
                );
            }
        }
    }

    #[test]
    fn exact_codex_parse_errors_are_not_selector_not_found() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("codex");
        let sessions = home.join("sessions");
        let workspace = directory.path().join("workspace");
        std::fs::create_dir_all(&sessions).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::env::set_var("CODEX_HOME", &home);
        std::env::set_var("SIVTR_HOME", directory.path().join("archive"));
        let id = "01234567-1234-5678-9012-345678901234";
        let path = sessions.join("broken.jsonl");
        let metadata =
            serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":workspace}});
        std::fs::write(&path, format!("{metadata}\n{{broken json\n")).unwrap();
        let error =
            load_workspace_source(&workspace, &format!("codex/{id}"), LoadMode::Full).unwrap_err();
        assert!(!error.to_string().starts_with(NO_RECORD_FOR_SELECTOR));
        assert!(format!("{error:#}").contains("Failed to parse Codex session line 2"));
        assert!(format!("{error:#}").contains(&path.display().to_string()));
    }

    /// A warm global freshness stamp must not hide appends from any exact-UUID selector.
    #[test]
    fn exact_codex_session_refreshes_all_segments_without_global_sync() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("codex");
        let archive = directory.path().join("sivtr");
        let workspace = directory.path().join("workspace");
        let sessions = home.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        std::fs::create_dir_all(&archive).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::env::set_var("CODEX_HOME", &home);
        std::env::set_var("SIVTR_HOME", &archive);
        std::fs::write(archive.join("config.toml"), "[sync]\nmax_age_secs = 3600\n").unwrap();
        let canonical = "01234567-1234-5678-9012-345678901234";
        for (filename, question, answer, minute) in [
            ("first", "first question", "first answer", "01"),
            ("resumed", "second question", "latest answer", "02"),
        ] {
            let events = [
                serde_json::json!({"type":"session_meta","payload":{"id":canonical,"cwd":workspace}}),
                serde_json::json!({"timestamp":format!("2026-11-07T00:{minute}:01Z"),"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":question}]}}),
                serde_json::json!({"timestamp":format!("2026-11-07T00:{minute}:02Z"),"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":answer}]}}),
            ];
            let text = events
                .iter()
                .map(serde_json::Value::to_string)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            std::fs::write(
                sessions.join(format!("rollout-{canonical}-{filename}.jsonl")),
                text,
            )
            .unwrap();
        }
        let connection = crate::archive::open().unwrap();
        crate::archive::store::mark_all_sources_synced(&connection, 3600).unwrap();
        let result =
            load_workspace_source(&workspace, &format!("codex/{canonical}"), LoadMode::Full)
                .unwrap();
        assert_eq!(result.records.len(), 2);
        assert!(result
            .records
            .iter()
            .flat_map(|record| &record.parts)
            .any(|part| part.text() == "first answer"));
        assert!(result
            .records
            .iter()
            .flat_map(|record| &record.parts)
            .any(|part| part.text() == "latest answer"));

        let resumed = sessions.join(format!("rollout-{canonical}-resumed.jsonl"));
        use std::io::Write;
        let mut transcript = std::fs::OpenOptions::new()
            .append(true)
            .open(resumed)
            .unwrap();
        for event in [
            serde_json::json!({"timestamp":"2026-11-07T00:03:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"new question"}]}}),
            serde_json::json!({"timestamp":"2026-11-07T00:03:02Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"just appended"}]}}),
        ] {
            writeln!(transcript, "{event}").unwrap();
        }
        drop(transcript);
        for suffix in ["/3", "/3/p1", "/1,3", "/2-3"] {
            let selected = load_workspace_source(
                &workspace,
                &format!("codex/{canonical}{suffix}"),
                LoadMode::Full,
            )
            .unwrap();
            assert_eq!(
                selected.records.len(),
                if suffix.contains(',') || suffix.contains('-') {
                    2
                } else {
                    1
                }
            );
            assert!(selected
                .records
                .iter()
                .any(|record| record.work_ref.index() == 3));
            assert!(selected
                .records
                .iter()
                .flat_map(|record| &record.parts)
                .any(|part| part.text() == "just appended"));
            if suffix == "/3/p1" {
                assert_eq!(
                    selected.anchors[0].at,
                    format!("codex/{canonical}{suffix}")
                        .parse::<WorkRef>()
                        .unwrap()
                        .at
                );
            }
        }
        let updated =
            load_workspace_source(&workspace, &format!("codex/{canonical}"), LoadMode::Full)
                .unwrap();
        assert_eq!(updated.records.len(), 3);
        assert!(updated
            .records
            .iter()
            .flat_map(|record| &record.parts)
            .any(|part| part.text() == "just appended"));
        assert!(updated.skipped.is_empty());

        for entry in std::fs::read_dir(&sessions).unwrap() {
            std::fs::remove_file(entry.unwrap().path()).unwrap();
        }
        let archived =
            load_workspace_source(&workspace, &format!("codex/{canonical}"), LoadMode::Full)
                .unwrap();
        assert_eq!(
            archived.records, updated.records,
            "deleted live segments retain their archived records"
        );
        let other_workspace = directory.path().join("other-workspace");
        std::fs::create_dir_all(&other_workspace).unwrap();
        let error = load_workspace_source(
            &other_workspace,
            &format!("codex/{canonical}"),
            LoadMode::Full,
        )
        .unwrap_err();
        assert!(error.to_string().starts_with(NO_RECORD_FOR_SELECTOR));
    }

    /// A short prefix remains a multi-session selector rather than an exact-ID refresh.
    #[test]
    fn codex_session_prefix_keeps_matching_multiple_sessions() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("codex");
        let archive = directory.path().join("sivtr");
        let workspace = directory.path().join("workspace");
        let sessions = home.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        std::fs::create_dir_all(&archive).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::env::set_var("CODEX_HOME", &home);
        std::env::set_var("SIVTR_HOME", &archive);
        std::fs::write(archive.join("config.toml"), "[sync]\nmax_age_secs = 3600\n").unwrap();
        for canonical in [
            "01234567-1234-5678-9012-345678901234",
            "01234567-1234-5678-9012-345678901235",
        ] {
            let events = [
                serde_json::json!({"type":"session_meta","payload":{"id":canonical,"cwd":workspace}}),
                serde_json::json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"question"}]}}),
                serde_json::json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"answer"}]}}),
            ];
            let text = events
                .iter()
                .map(serde_json::Value::to_string)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            std::fs::write(sessions.join(format!("rollout-{canonical}.jsonl")), text).unwrap();
            load_workspace_source(&workspace, &format!("codex/{canonical}"), LoadMode::Full)
                .unwrap();
        }
        let connection = crate::archive::open().unwrap();
        crate::archive::store::mark_all_sources_synced(&connection, 3600).unwrap();
        // An exact frozen display id wins over prefix expansion.
        let exact = load_workspace_source(&workspace, "codex/01234567", LoadMode::Full).unwrap();
        assert_eq!(exact.records.len(), 1);
        // A prefix with no exact display id still selects every sibling.
        let result = load_workspace_source(&workspace, "codex/0123456", LoadMode::Full).unwrap();
        assert_eq!(result.records.len(), 2);
        assert_ne!(
            result.records[0].session.canonical_id,
            result.records[1].session.canonical_id
        );
    }

    #[test]
    fn keeps_short_session_ids_when_already_unique() {
        let mut records = vec![test_record(
            WorkRef::agent(AgentProvider::Codex, "abcdef12", 1),
            "abcdef12",
            Some("abcdef1234567890"),
        )];

        normalize_session_display_ids(&mut records);

        assert_eq!(records[0].session.id, "abcdef12");
        assert_eq!(records[0].work_ref.to_string(), "codex/abcdef12/1");
    }

    #[test]
    fn extends_display_ids_to_break_canonical_prefix_collisions() {
        let mut records = vec![
            test_record(
                WorkRef::agent(AgentProvider::Codex, "abcdef12", 1),
                "abcdef12",
                Some("abcdef1234567890"),
            ),
            test_record(
                WorkRef::agent(AgentProvider::Codex, "abcdef12", 2),
                "abcdef12",
                Some("abcdef1299999999"),
            ),
        ];

        normalize_session_display_ids(&mut records);

        assert_eq!(records[0].session.id, "abcdef123");
        assert_eq!(records[0].work_ref.to_string(), "codex/abcdef123/1");
        assert_eq!(records[1].session.id, "abcdef129");
        assert_eq!(records[1].work_ref.to_string(), "codex/abcdef129/2");
    }

    #[test]
    fn keeps_provider_namespaces_independent_for_compaction() {
        let mut records = vec![
            test_record(
                WorkRef::agent(AgentProvider::Codex, "abcdef12", 1),
                "abcdef12",
                Some("abcdef1234567890"),
            ),
            test_record(
                WorkRef::agent(AgentProvider::Claude, "abcdef12", 1),
                "abcdef12",
                Some("abcdef1299999999"),
            ),
        ];

        normalize_session_display_ids(&mut records);

        assert_eq!(records[0].session.id, "abcdef12");
        assert_eq!(records[1].session.id, "abcdef12");
    }

    #[test]
    fn deduplicates_canonical_records_and_keeps_more_complete_copy() {
        let mut records = vec![
            test_record(
                WorkRef::agent(AgentProvider::Codex, "abcdef12", 1),
                "abcdef12",
                Some("session-0123456789abcdef"),
            ),
            test_record(
                WorkRef::agent(AgentProvider::Codex, "session-01234567", 1),
                "session-01234567",
                Some("session-0123456789abcdef"),
            ),
        ];
        records[1].parts.push(message(
            3,
            MessageRole::Assistant,
            "assistant with more detail",
        ));

        dedup_records(&mut records);

        assert_eq!(records.len(), 1);
        assert!(records[0]
            .parts
            .iter()
            .any(|part| part.text() == "assistant with more detail"));
        assert_eq!(records[0].session.id, "session-01234567");
    }

    #[test]
    fn agent_records_skips_malformed_session_files_and_reports_them() {
        let cwd = PathBuf::from("/repo");
        let source = BrokenAgentSource {
            infos: vec![
                SessionInfo {
                    path: PathBuf::from("broken.jsonl"),
                    physical_path: None,
                    id: Some("broken".to_string()),
                    cwd: Some("/repo".to_string()),
                    title: Some("broken".to_string()),
                    modified: SystemTime::UNIX_EPOCH + Duration::from_secs(2),
                },
                SessionInfo {
                    path: PathBuf::from("good.jsonl"),
                    physical_path: None,
                    id: Some("good".to_string()),
                    cwd: Some("/repo".to_string()),
                    title: Some("good".to_string()),
                    modified: SystemTime::UNIX_EPOCH + Duration::from_secs(1),
                },
            ],
        };
        let mut skipped = Vec::new();
        let records =
            records_from_source(&source, &cwd, Some(10), &mut skipped).expect("load records");

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].session.id, "good");
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].path, PathBuf::from("broken.jsonl"));
        assert_eq!(skipped[0].namespace, "claude");
    }

    struct BrokenAgentSource {
        infos: Vec<SessionInfo>,
    }

    impl SessionSource for BrokenAgentSource {
        fn namespace(&self) -> &'static str {
            "claude"
        }

        fn list_sessions(&self, _cwd: Option<&Path>) -> Result<Vec<SessionInfo>> {
            Ok(self.infos.clone())
        }

        fn parse_file(&self, path: &Path) -> Result<Vec<WorkRecord>> {
            if path == Path::new("broken.jsonl") {
                anyhow::bail!("synthetic parse error")
            }

            let session = AgentSession {
                path: path.to_path_buf(),
                id: Some("good".to_string()),
                cwd: Some("/repo".to_string()),
                title: Some("good".to_string()),
                blocks: vec![
                    AgentBlock {
                        kind: AgentBlockKind::User,
                        timestamp: None,
                        label: None,
                        call_id: None,
                        text: "question".to_string(),
                        start_line: None,
                    },
                    AgentBlock {
                        kind: AgentBlockKind::Assistant,
                        timestamp: None,
                        label: None,
                        call_id: None,
                        text: "assistant".to_string(),
                        start_line: None,
                    },
                ],
            };
            Ok(WorkRecord::chat_turns(AgentProvider::Claude, &session))
        }
    }

    fn test_record(work_ref: WorkRef, display_id: &str, canonical_id: Option<&str>) -> WorkRecord {
        WorkRecord {
            schema_version: 1,
            work_ref: work_ref.clone(),
            session: WorkSessionRef {
                id: display_id.to_string(),
                canonical_id: canonical_id.map(str::to_string),
                path: None,
            },
            cwd: None,
            time: WorkTime::default(),
            status: None,
            title: "title".to_string(),
            parts: vec![
                message(1, MessageRole::User, "user"),
                message(2, MessageRole::Assistant, "assistant"),
            ],
        }
    }

    #[test]
    fn cache_record_round_trips_through_bincode() {
        let mut record = test_record(
            WorkRef::agent(AgentProvider::Codex, "abcdef12", 1),
            "abcdef12",
            Some("abcdef1234567890"),
        );
        record.parts.extend([
            WorkPart {
                seq: 3,
                occurred_at: Some("2026-01-01T00:00:00Z".to_string()),
                body: WorkPartBody::Message {
                    role: MessageRole::System,
                    label: Some("prompt".to_string()),
                    content: WorkContent::Text {
                        content: "prompt".to_string(),
                        ansi: Some("\x1b[31mred\x1b[0m".to_string()),
                    },
                },
            },
            WorkPart {
                seq: 4,
                occurred_at: None,
                body: WorkPartBody::Action {
                    id: "shell-4".to_string(),
                    actor: WorkActor::User,
                    target: WorkTarget::Shell,
                    title: Some("repo>".to_string()),
                    input: Some(WorkContent::Text {
                        content: "ls -la".to_string(),
                        ansi: None,
                    }),
                    output: vec![
                        WorkContentBlock {
                            content: WorkContent::Text {
                                content: "out".to_string(),
                                ansi: None,
                            },
                            start_line: None,
                        },
                        WorkContentBlock {
                            content: WorkContent::Text {
                                content: "err".to_string(),
                                ansi: None,
                            },
                            start_line: None,
                        },
                    ],
                    status: WorkActionStatus::Failed,
                    exit_code: Some(1),
                },
            },
            WorkPart {
                seq: 5,
                occurred_at: None,
                body: WorkPartBody::Action {
                    id: "call-1".to_string(),
                    actor: WorkActor::Agent,
                    target: WorkTarget::Tool {
                        name: Some("Read".to_string()),
                    },
                    title: None,
                    input: Some(WorkContent::Json(serde_json::json!({
                        "command": "ls",
                        "nested": {"list": [1, 2, 3], "flag": true, "none": null},
                        "big": 18446744073709551615u64,
                        "float": 1.5,
                    }))),
                    output: vec![WorkContentBlock {
                        content: WorkContent::Json(serde_json::json!({"stdout": "hi"})),
                        start_line: Some(7),
                    }],
                    status: WorkActionStatus::Completed,
                    exit_code: None,
                },
            },
            WorkPart {
                seq: 6,
                occurred_at: None,
                body: WorkPartBody::Action {
                    id: "mcp-6".to_string(),
                    actor: WorkActor::Agent,
                    target: WorkTarget::Mcp {
                        server: "sivtr".to_string(),
                        tool: "search".to_string(),
                    },
                    title: None,
                    input: Some(WorkContent::Json(serde_json::json!({"query": "x"}))),
                    output: Vec::new(),
                    status: WorkActionStatus::InProgress,
                    exit_code: None,
                },
            },
            WorkPart {
                seq: 7,
                occurred_at: None,
                body: WorkPartBody::Action {
                    id: "agent-7".to_string(),
                    actor: WorkActor::Agent,
                    target: WorkTarget::Agent {
                        name: "Explore".to_string(),
                    },
                    title: None,
                    input: None,
                    output: vec![WorkContentBlock {
                        content: WorkContent::Text {
                            content: "\u{1}binary".to_string(),
                            ansi: None,
                        },
                        start_line: None,
                    }],
                    status: WorkActionStatus::Cancelled,
                    exit_code: None,
                },
            },
            message(8, MessageRole::Reasoning, "think"),
        ]);

        // MessagePack (rmp-serde) is map-driven, so it natively supports the
        // flattened `WorkPart.body`, the internally-tagged `WorkPartBody`, and
        // `serde_json::Value` tool payloads. `with_struct_map` is required:
        // rmp's default struct-as-array encoding breaks `skip_serializing_if`
        // fields (missing trailing fields shift the array layout).
        let mut serializer = rmp_serde::encode::Serializer::new(Vec::new()).with_struct_map();
        record
            .serialize(&mut serializer)
            .expect("rmp serializes WorkRecord");
        let mp_bytes = serializer.into_inner();
        let mp_restored: WorkRecord =
            rmp_serde::from_slice(&mp_bytes).expect("rmp deserializes WorkRecord");
        assert_eq!(
            record, mp_restored,
            "rmp round-trip must preserve WorkRecord"
        );
        assert_eq!(record.project(Projection::Input).len(), 3);
        assert_eq!(record.project(Projection::Commands).len(), 1);
    }

    /// A due source must be ingested before the ranked read snapshot starts:
    /// sync opens its own write transactions, so running it inside the read
    /// transaction made every new session fail to upsert and stay invisible.
    #[test]
    fn ranked_query_ingests_due_sources_before_snapshot() {
        let _environment =
            crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME", "CLAUDE_CONFIG_DIR"]);
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("claude");
        let archive = directory.path().join("archive");
        let workspace = directory.path().join("workspace");
        let projects = home.join("projects").join("workspace");
        std::fs::create_dir_all(&projects).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::env::set_var("CLAUDE_CONFIG_DIR", &home);
        std::env::set_var("SIVTR_HOME", &archive);

        let write_session = |name: &str, marker: &str| {
            let events = [
                serde_json::json!({"type":"user","sessionId":name,"cwd":workspace,"message":{"role":"user","content":format!("{marker} question")}}),
                serde_json::json!({"type":"assistant","sessionId":name,"cwd":workspace,"message":{"role":"assistant","content":[{"type":"text","text":format!("{marker} answer")}]}}),
            ];
            let text = events
                .iter()
                .map(serde_json::Value::to_string)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            std::fs::write(projects.join(format!("{name}.jsonl")), text).unwrap();
        };
        let make_claude_due = || {
            let conn = crate::archive::open().unwrap();
            crate::archive::store::mark_all_sources_synced(&conn, 3600).unwrap();
            conn.execute(
                "INSERT INTO source_sync (source, synced_at, next_sync_at, failures)
                 VALUES ('claude', '2000-01-01T00:00:00Z', '2000-01-01T00:00:00Z', 0)
                 ON CONFLICT(source) DO UPDATE SET synced_at = excluded.synced_at,
                     next_sync_at = excluded.next_sync_at, failures = 0",
                [],
            )
            .unwrap();
        };

        write_session("first", "onemarker");
        make_claude_due();
        let first = load_ranked_workspace(&workspace, "claude", "onemarker", 5, LoadMode::Full)
            .unwrap()
            .expect("postings path");
        assert!(first
            .records
            .iter()
            .any(|record| record.combined_text().contains("onemarker")));

        write_session("second", "secondmarker");
        make_claude_due();
        let second = load_ranked_workspace(&workspace, "claude", "secondmarker", 5, LoadMode::Full)
            .unwrap()
            .expect("postings path");
        assert!(
            second
                .records
                .iter()
                .any(|record| record.combined_text().contains("secondmarker")),
            "a due source must be ingested before the read snapshot"
        );
    }

    #[test]
    fn projected_text_scan_matches_the_corpus_filter() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", directory.path().join("archive"));
        let workspace = directory.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let conn = crate::archive::open().unwrap();
        crate::archive::store::mark_all_sources_synced(&conn, 3600).unwrap();

        let mut shell = crate::test_fixtures::terminal_record("s1", 1, "one", "alpha one");
        shell.cwd = Some(workspace.display().to_string());
        let mut chat = crate::test_fixtures::terminal_record("s1", 2, "two", "beta needle");
        chat.cwd = Some(workspace.display().to_string());
        chat.parts = vec![crate::test_fixtures::message_part(
            1,
            crate::record::MessageRole::Assistant,
            "beta needle dialogue",
        )];
        let mut clean = crate::test_fixtures::terminal_record("s1", 3, "three", "clean only");
        clean.cwd = Some(workspace.display().to_string());
        clean.parts = vec![crate::test_fixtures::shell_part(
            1,
            Some("echo clean"),
            Some("clean output"),
        )];
        let records = vec![shell, chat, clean];
        let cwd_text = workspace.display().to_string();
        let up = crate::archive::store::SessionUpsert {
            provider: "terminal",
            session_id: "s1",
            source_path: Path::new("/repo/s1.jsonl"),
            cwd: Some(cwd_text.as_str()),
            workspace_key: "repo-key",
            title: None,
            stamp: (1, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        };
        crate::archive::store::upsert_session(&conn, &up).unwrap();

        let filtered = |records: Vec<WorkRecord>, filter: &crate::search::Filter| {
            let anchors = records
                .iter()
                .map(|record| record.work_ref.whole())
                .collect();
            let set =
                crate::workset::apply_filter(workspace.clone(), records, anchors, filter.clone())
                    .unwrap();
            let mut refs: Vec<String> = set.anchors().iter().map(ToString::to_string).collect();
            refs.sort();
            refs
        };
        let corpus = || {
            load_workspace_source_window(&workspace, "terminal", LoadMode::Full, None)
                .unwrap()
                .records
        };
        let filters = [
            crate::search::Filter {
                pattern: Some("needle".into()),
                limit: Some(5),
                ..crate::search::Filter::default()
            },
            crate::search::Filter {
                exclude_regex: Some("clean".into()),
                limit: Some(5),
                ..crate::search::Filter::default()
            },
            crate::search::Filter {
                pattern: Some("needle".into()),
                kind: Some(crate::search::PartKind::Assistant),
                ..crate::search::Filter::default()
            },
            crate::search::Filter {
                pattern: Some("needle".into()),
                kind: Some(crate::search::PartKind::Shell),
                ..crate::search::Filter::default()
            },
        ];
        for filter in filters {
            let projected = load_workspace_source_projected(&workspace, "terminal", &filter)
                .unwrap()
                .expect("projection path");
            assert_eq!(
                filtered(projected.records, &filter),
                filtered(corpus(), &filter),
                "projected scan must match the corpus filter"
            );
        }
    }
}

#[cfg(test)]
mod share_selection_tests {
    use super::select_share_records;
    use crate::record::{MessageRole, WorkRef};
    use crate::test_fixtures::{message_part, terminal_record};

    #[test]
    fn part_selection_keeps_only_selected_parts() {
        let mut record = terminal_record("sel", 1, "sel", "payload");
        record
            .parts
            .push(message_part(2, MessageRole::Assistant, "second part"));
        let part: WorkRef = "terminal/sel/1/p2".parse().expect("part ref");
        let (records, anchors) = select_share_records(vec![record], &[part]);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].parts.len(), 1);
        assert_eq!(records[0].parts[0].seq, 2);
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchors[0].to_string(), "terminal/sel/1/p2");
    }

    #[test]
    fn whole_selection_keeps_every_part() {
        let record = terminal_record("sel", 1, "sel", "payload");
        let whole: WorkRef = "terminal/sel/1".parse().expect("whole ref");
        let (records, _) = select_share_records(vec![record], &[whole]);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].parts.len(), 1);
    }
}
