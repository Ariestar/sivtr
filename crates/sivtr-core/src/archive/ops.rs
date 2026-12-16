//! Local archive use cases shared by the CLI and the daemon web adapter:
//! session labels, cloud offload/restore, quality findings, and export/import.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::agents::{
    extract_content_text, push_block, AgentBlockKind, AgentDraft, AgentProvider, AgentSession,
};
use crate::archive::store::{self, BlobMode, SessionMeta, SessionUpsert};
use crate::archive::sync::ensure_fresh_with_conn;
use crate::cache;
use crate::cloud::{self, CloudBackend, CloudSettings};
use crate::record::WorkRecord;
use crate::usage::{UsageEvent, UsageWarning};

#[derive(Debug, Clone, Serialize)]
pub struct SessionStarReport {
    pub provider: String,
    pub session_id: String,
    pub starred: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreReport {
    pub provider: String,
    pub session_id: String,
    pub restored: usize,
    pub unchanged: usize,
    pub tombstone_cleared: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct QualityReport {
    pub findings: Vec<store::SecretFinding>,
    pub warnings: Vec<UsageWarning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportReport {
    pub provider: String,
    pub imported: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportSession {
    pub session: SessionMeta,
    pub records: Vec<WorkRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usage_events: Vec<UsageEvent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ArchiveImportReport {
    pub imported: usize,
    pub skipped: usize,
}

pub fn session_star(provider: &str, session_id: &str, starred: bool) -> Result<SessionStarReport> {
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    store::set_session_starred(&conn, provider, session_id, starred)?;
    Ok(SessionStarReport {
        provider: provider.to_string(),
        session_id: session_id.to_string(),
        starred,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionHealthReport {
    pub health: store::ArchiveHealth,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair: Option<store::ArchiveRepair>,
}

pub fn session_health(fix: bool) -> Result<SessionHealthReport> {
    // Inspection open: no freshness pass (reconciliation deletes sessions
    // whose source files are gone) and no destructive schema rebuild.
    let conn = crate::archive::open_for_inspection()?;
    let repair = if fix {
        Some(store::repair_archive(&conn)?)
    } else {
        None
    };
    Ok(SessionHealthReport {
        health: store::archive_health(&conn)?,
        repair,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionTagReport {
    pub provider: String,
    pub session_id: String,
    pub tags: Vec<String>,
}

pub(crate) fn normalize_tag(tag: &str) -> Result<String> {
    let tag = tag.trim().trim_start_matches('#').trim().to_lowercase();
    if tag.is_empty() {
        bail!("tag must not be empty");
    }
    if tag.chars().count() > 64 {
        bail!("tag is too long (maximum 64 characters)");
    }
    if tag.chars().any(char::is_control) {
        bail!("tag must not contain control characters");
    }
    Ok(tag)
}

fn tag_report(
    conn: &rusqlite::Connection,
    provider: &str,
    session_id: &str,
) -> Result<SessionTagReport> {
    let session_id = store::resolve_session_id(conn, provider, session_id)?.ok_or_else(|| {
        anyhow::anyhow!("archived session `{provider}/{session_id}` was not found")
    })?;
    Ok(SessionTagReport {
        provider: provider.to_string(),
        session_id: session_id.clone(),
        tags: store::session_tags(conn, provider, &session_id)?,
    })
}

pub fn session_tag(provider: &str, session_id: &str, tag: &str) -> Result<SessionTagReport> {
    let tag = normalize_tag(tag)?;
    let conn = crate::archive::open()?;
    store::add_session_tag(&conn, provider, session_id, &tag)?;
    tag_report(&conn, provider, session_id)
}

pub fn session_untag(provider: &str, session_id: &str, tag: &str) -> Result<SessionTagReport> {
    let tag = normalize_tag(tag)?;
    let conn = crate::archive::open()?;
    store::remove_session_tag(&conn, provider, session_id, &tag)?;
    tag_report(&conn, provider, session_id)
}

pub fn session_tags(provider: &str, session_id: &str) -> Result<SessionTagReport> {
    let conn = crate::archive::open()?;
    tag_report(&conn, provider, session_id)
}

#[derive(Debug, Clone, Serialize)]
pub struct ForgetReport {
    pub provider: String,
    pub session_id: String,
    pub removed: bool,
}

pub fn session_forget(provider: &str, session_id: &str) -> Result<ForgetReport> {
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    forget_with_conn(&conn, provider, session_id)
}

fn forget_with_conn(
    conn: &rusqlite::Connection,
    provider: &str,
    session_id: &str,
) -> Result<ForgetReport> {
    let row = store::session_row_by_key(conn, provider, session_id)?
        .with_context(|| format!("archived session `{provider}/{session_id}` was not found"))?;
    let stamp = (
        u64::try_from(row.mtime_secs).unwrap_or_default(),
        u32::try_from(row.mtime_nanos).unwrap_or_default(),
        u64::try_from(row.size).unwrap_or_default(),
    );
    let fingerprint = u64::try_from(row.files_fingerprint).unwrap_or_default();
    store::ignore_session(
        conn,
        provider,
        &row.session_id,
        &row.source_path,
        stamp,
        fingerprint,
    )?;
    let removed = store::delete_local_session(conn, provider, &row.session_id)?;
    Ok(ForgetReport {
        provider: provider.to_string(),
        session_id: row.session_id,
        removed,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct PruneReport {
    pub days: u64,
    pub apply: bool,
    pub candidates: usize,
    pub removed: usize,
    pub skipped_starred: usize,
    pub skipped_unsynced: usize,
}

/// Explicit local CLI prune: voluntary cleanup keeps its pure-local
/// semantics (native sources and cloud copies stay untouched).
pub fn session_prune(days: u64, apply: bool, keep_starred: bool) -> Result<PruneReport> {
    if days == 0 {
        bail!("retention days must be positive");
    }
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    prune_with_conn(&conn, days, apply, keep_starred, false)
}

/// Apply automatic retention on an existing connection for the legacy daemon
/// entry. When cloud push is configured, only verified identical cloud copies
/// may be pruned; an unconfigured cloud keeps pure-local cleanup semantics.
pub fn session_prune_with_conn(
    conn: &rusqlite::Connection,
    days: u64,
    apply: bool,
    keep_starred: bool,
) -> Result<PruneReport> {
    if days == 0 {
        bail!("retention days must be positive");
    }
    let require_cloud_copy = retention_requires_cloud_copy()?;
    prune_with_conn(conn, days, apply, keep_starred, require_cloud_copy)
}

/// Apply daemon retention with the caller's cloud-push boundary. With
/// `require_cloud_copy`, only rows currently verified identical to the cloud
/// replica (`cloud_backed`) are candidates; skipped or changed local sessions
/// remain local.
pub fn session_prune_with_conn_with_cloud_copy(
    conn: &rusqlite::Connection,
    days: u64,
    apply: bool,
    keep_starred: bool,
    require_cloud_copy: bool,
) -> Result<PruneReport> {
    if days == 0 {
        bail!("retention days must be positive");
    }
    prune_with_conn(conn, days, apply, keep_starred, require_cloud_copy)
}

fn retention_requires_cloud_copy() -> Result<bool> {
    if !crate::config::SivtrConfig::load()?.capture.cloud_push {
        return Ok(false);
    }
    Ok(crate::cloud::load_settings()?.is_some())
}

fn prune_with_conn(
    conn: &rusqlite::Connection,
    days: u64,
    apply: bool,
    keep_starred: bool,
    require_cloud_copy: bool,
) -> Result<PruneReport> {
    let cutoff = Utc::now()
        - Duration::try_days(i64::try_from(days).context("retention days are too large")?)
            .context("retention days are too large")?;
    let mut report = PruneReport {
        days,
        apply,
        candidates: 0,
        removed: 0,
        skipped_starred: 0,
        skipped_unsynced: 0,
    };
    // Archived and trashed sessions are an explicit user decision; retention
    // must not turn that reversible state into a permanent forget.
    use crate::studio::drive::policy;
    let hidden = store::library_hidden_ids(conn)?;
    let policies: BTreeMap<String, policy::EffectivePolicy> = policy::load_all_stored(conn)?
        .into_iter()
        .map(|stored| {
            let effective = policy::resolve_stored(Some(&stored), policy::AccountPolicy::default());
            (stored.canonical_id, effective)
        })
        .collect();
    for row in store::list_session_rows(conn, None, None, None)? {
        if hidden.contains(&row.global_id) {
            continue;
        }
        if let Some(effective) = policies.get(&row.global_id) {
            let has_attachments =
                crate::archive::session_log::session_has_attachments(conn, row.row_id)?;
            if !effective.may_offload(has_attachments) {
                continue;
            }
        }
        if keep_starred && row.starred {
            report.skipped_starred += 1;
            continue;
        }
        if require_cloud_copy && !row.cloud_backed {
            report.skipped_unsynced += 1;
            continue;
        }
        let active = row
            .ended_at
            .as_deref()
            .or(row.started_at.as_deref())
            .and_then(crate::time::parse_timestamp);
        if !active.is_some_and(|at| at < cutoff) {
            continue;
        }
        report.candidates += 1;
        if !apply {
            continue;
        }
        let stamp = (
            u64::try_from(row.mtime_secs).unwrap_or_default(),
            u32::try_from(row.mtime_nanos).unwrap_or_default(),
            u64::try_from(row.size).unwrap_or_default(),
        );
        store::ignore_session(
            conn,
            &row.provider,
            &row.session_id,
            &row.source_path,
            stamp,
            u64::try_from(row.files_fingerprint).unwrap_or_default(),
        )?;
        if store::delete_local_session(conn, &row.provider, &row.session_id)? {
            report.removed += 1;
        }
    }
    Ok(report)
}

pub fn session_recall(provider: &str, session_id: &str) -> Result<bool> {
    let conn = crate::archive::open()?;
    store::clear_ignored_session(&conn, provider, session_id)?;
    crate::archive::sync::sync_all_with_conn(&conn, false)?;
    Ok(store::session_row_by_key(&conn, provider, session_id)?.is_some())
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffRecord {
    pub index: usize,
    pub state: &'static str,
    pub left_ref: Option<String>,
    pub right_ref: Option<String>,
    pub left_title: Option<String>,
    pub right_title: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionDiffReport {
    pub left: String,
    pub right: String,
    pub left_records: usize,
    pub right_records: usize,
    pub added: usize,
    pub removed: usize,
    pub changed: Vec<DiffRecord>,
}

pub fn session_diff(left: (&str, &str), right: (&str, &str)) -> Result<SessionDiffReport> {
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    session_diff_with_conn(&conn, left, right)
}

fn session_diff_with_conn(
    conn: &rusqlite::Connection,
    left: (&str, &str),
    right: (&str, &str),
) -> Result<SessionDiffReport> {
    let (left_provider, left_session) = left;
    let (right_provider, right_session) = right;
    let left_records = load_diff_records(conn, left_provider, left_session)?;
    let right_records = load_diff_records(conn, right_provider, right_session)?;
    let left_by_index: BTreeMap<usize, &WorkRecord> = left_records
        .iter()
        .map(|record| (record.work_ref.index(), record))
        .collect();
    let right_by_index: BTreeMap<usize, &WorkRecord> = right_records
        .iter()
        .map(|record| (record.work_ref.index(), record))
        .collect();
    let mut indices: Vec<usize> = left_by_index
        .keys()
        .chain(right_by_index.keys())
        .copied()
        .collect();
    indices.sort_unstable();
    indices.dedup();
    let mut report = SessionDiffReport {
        left: format!("{left_provider}/{left_session}"),
        right: format!("{right_provider}/{right_session}"),
        left_records: left_records.len(),
        right_records: right_records.len(),
        added: 0,
        removed: 0,
        changed: Vec::new(),
    };
    for index in indices {
        match (left_by_index.get(&index), right_by_index.get(&index)) {
            (Some(left), Some(right)) if records_equal(left, right) => {}
            (Some(left), Some(right)) => report.changed.push(DiffRecord {
                index,
                state: "changed",
                left_ref: Some(left.work_ref.to_string()),
                right_ref: Some(right.work_ref.to_string()),
                left_title: Some(left.title.clone()),
                right_title: Some(right.title.clone()),
            }),
            (None, Some(right)) => {
                report.added += 1;
                report.changed.push(DiffRecord {
                    index,
                    state: "added",
                    left_ref: None,
                    right_ref: Some(right.work_ref.to_string()),
                    left_title: None,
                    right_title: Some(right.title.clone()),
                });
            }
            (Some(left), None) => {
                report.removed += 1;
                report.changed.push(DiffRecord {
                    index,
                    state: "removed",
                    left_ref: Some(left.work_ref.to_string()),
                    right_ref: None,
                    left_title: Some(left.title.clone()),
                    right_title: None,
                });
            }
            (None, None) => {}
        }
    }
    Ok(report)
}

fn load_diff_records(
    conn: &rusqlite::Connection,
    provider: &str,
    session_id: &str,
) -> Result<Vec<WorkRecord>> {
    store::load_records_by_key(conn, provider, session_id, BlobMode::Full)?
        .with_context(|| format!("archived session `{provider}/{session_id}` was not found"))
}

fn records_equal(left: &WorkRecord, right: &WorkRecord) -> bool {
    left.title == right.title
        && left.status == right.status
        && left.parts.len() == right.parts.len()
        && left.combined_text() == right.combined_text()
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionListEntry {
    pub provider: String,
    pub session_id: String,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub workspace_key: String,
    pub project: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub record_count: i64,
    pub starred: bool,
    pub tags: Vec<String>,
    pub parent_session_id: Option<String>,
    pub relation: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SessionListFilter<'a> {
    pub provider: Option<&'a str>,
    pub workspace: Option<&'a str>,
    pub project: Option<&'a str>,
    pub query: Option<&'a str>,
    pub since: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub starred: bool,
    pub limit: usize,
}

pub fn session_list_filtered(filter: SessionListFilter<'_>) -> Result<Vec<SessionListEntry>> {
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    session_list_filtered_with_conn(&conn, filter)
}

pub(crate) fn session_list_filtered_with_conn(
    conn: &rusqlite::Connection,
    filter: SessionListFilter<'_>,
) -> Result<Vec<SessionListEntry>> {
    let since = match filter.since {
        Some(value) => Some(
            crate::time::parse_timestamp(value)
                .with_context(|| format!("invalid --since timestamp `{value}`"))?
                .format("%Y-%m-%d %H:%M:%S%.3f")
                .to_string(),
        ),
        None => None,
    };
    let workspace_key = filter.workspace.map(|value| {
        crate::workspace::repo_identity(Path::new(value)).unwrap_or_else(|| value.to_string())
    });
    let query = filter.query.map(str::to_lowercase);
    let tag = match filter.tag {
        Some(value) => Some(normalize_tag(value)?),
        None => None,
    };
    let rows = store::list_session_rows_matching(
        conn,
        &store::SessionListQuery {
            provider: filter.provider,
            workspace_key: workspace_key.as_deref(),
            workspace_path: filter.workspace,
            project: filter.project,
            query: query.as_deref(),
            starred: filter.starred.then_some(true),
            tag: tag.as_deref(),
            since: since.as_deref(),
            visibility: store::LibraryVisibility::Active,
            limit: filter.limit,
        },
    )?;
    let keys: Vec<(String, String)> = rows
        .iter()
        .map(|row| (row.provider.clone(), row.session_id.clone()))
        .collect();
    let mut tags = store::tags_for_sessions(conn, &keys)?;
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let row_tags = tags
            .remove(&(row.provider.clone(), row.session_id.clone()))
            .unwrap_or_default();
        entries.push(SessionListEntry {
            tags: row_tags,
            provider: row.provider,
            session_id: row.session_id,
            title: row.title,
            cwd: row.cwd,
            workspace_key: row.workspace_key,
            project: row.project,
            started_at: row.started_at,
            ended_at: row.ended_at,
            record_count: row.record_count,
            starred: row.starred,
            parent_session_id: row.parent_session_id,
            relation: row.relation,
        });
    }
    Ok(entries)
}

pub fn session_offload(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    provider: &str,
    session_id: &str,
) -> Result<store::OffloadedSession> {
    let key = cloud::load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    let env = cloud::drive_env(
        backend,
        &key,
        &cloud::device_id()?,
        &settings.remote,
        settings.include_attachments,
        crate::share::attached::load_sessions()?,
    );
    let target = crate::studio::drive::policy::resolve(&conn, &format!("{provider}/{session_id}"))?;
    Ok(crate::studio::drive::syncops::offload(&conn, &env, &target)?.tombstone)
}

pub fn session_restore(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    provider: &str,
    session_id: &str,
) -> Result<RestoreReport> {
    let key = cloud::load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    store::clear_ignored_session(&conn, provider, session_id)?;
    let report = cloud::sync_pull_session(&conn, backend, &key, provider, session_id)?;
    if !report.conflicts.is_empty() {
        bail!(
            "session {provider}/{session_id} was not restored: {}",
            report.conflicts.join("; ")
        );
    }
    let cleared = store::clear_offloaded(&conn, provider, session_id)?;
    crate::cloud::audit::record_best_effort("sync.pull", &format!("{provider}/{session_id}"), None);
    Ok(RestoreReport {
        provider: provider.to_string(),
        session_id: session_id.to_string(),
        restored: report.sessions_added,
        unchanged: report.sessions_unchanged,
        tombstone_cleared: cleared,
    })
}

pub fn quality_secrets() -> Result<QualityReport> {
    let conn = crate::archive::open()?;
    let skipped = ensure_fresh_with_conn(&conn)?;
    Ok(QualityReport {
        findings: store::list_secret_findings(&conn)?,
        warnings: crate::usage::warnings_from_sync(&skipped),
    })
}

pub fn export_sessions(
    provider: Option<&str>,
    session_id: Option<&str>,
    starred: bool,
) -> Result<Vec<ExportSession>> {
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    let rows = store::list_session_rows(&conn, provider, session_id, starred.then_some(true))?;
    if provider.is_some() && rows.is_empty() {
        bail!(
            "no archived session matched `{}`",
            provider.unwrap_or_default()
        );
    }
    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        let session = store::session_meta_by_key(&conn, &row.provider, &row.session_id)?
            .with_context(|| {
                format!(
                    "archived session `{}/{}` disappeared",
                    row.provider, row.session_id
                )
            })?;
        let records = store::load_records_by_row(&conn, row.row_id, BlobMode::Full)?;
        let usage_events = store::load_usage_events(
            &conn,
            Some(&row.provider),
            Some(&row.session_id),
            None,
            None,
        )?
        .into_iter()
        .map(usage_event)
        .collect();
        let tags = store::session_tags(&conn, &row.provider, &row.session_id)?;
        sessions.push(ExportSession {
            session,
            records,
            usage_events,
            tags,
        });
    }
    Ok(sessions)
}

fn usage_event(stored: store::StoredUsageEvent) -> UsageEvent {
    UsageEvent {
        model: stored.model,
        input_tokens: stored.input_tokens,
        output_tokens: stored.output_tokens,
        cache_creation_tokens: stored.cache_creation_tokens,
        cache_read_tokens: stored.cache_read_tokens,
        occurred_at: stored.occurred_at,
        dedup_key: stored.dedup_key,
    }
}

/// Import a JSON archive produced by `sivtr export sessions`.
pub fn import_archive(path: &Path) -> Result<ArchiveImportReport> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read archive export {}", path.display()))?;
    let sessions: Vec<ExportSession> =
        serde_json::from_str(&text).context("failed to parse archive export JSON")?;
    let conn = crate::archive::open()?;
    import_archive_with_conn(&conn, &sessions)
}

pub(crate) fn import_archive_with_conn(
    conn: &rusqlite::Connection,
    sessions: &[ExportSession],
) -> Result<ArchiveImportReport> {
    let mut report = ArchiveImportReport::default();
    for session in sessions {
        if session.session.provider.trim().is_empty()
            || session.session.session_id.trim().is_empty()
            || session.records.is_empty()
        {
            report.skipped += 1;
            continue;
        }
        let source_path =
            imported_source_path(&session.session.provider, &session.session.session_id);
        let workspace_key = session
            .session
            .cwd
            .as_deref()
            .and_then(|cwd| crate::workspace::repo_identity(Path::new(cwd)))
            .unwrap_or_default();
        store::upsert_imported(
            conn,
            &SessionUpsert {
                provider: &session.session.provider,
                session_id: &session.session.session_id,
                source_path: &source_path,
                cwd: session.session.cwd.as_deref(),
                workspace_key: &workspace_key,
                title: session.session.title.as_deref(),
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &session.records,
                usage_events: &session.usage_events,
            },
        )
        .with_context(|| {
            format!(
                "failed to import archived session {}/{}",
                session.session.provider, session.session.session_id
            )
        })?;
        store::set_session_starred(
            conn,
            &session.session.provider,
            &session.session.session_id,
            session.session.starred,
        )?;
        store::replace_session_tags(
            conn,
            &session.session.provider,
            &session.session.session_id,
            &session.tags,
        )?;
        report.imported += 1;
    }
    Ok(report)
}

fn imported_source_path(provider: &str, session_id: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(provider.as_bytes());
    hasher.update([0]);
    hasher.update(session_id.as_bytes());
    let digest = hasher.finalize();
    let mut encoded = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    PathBuf::from(format!("capture://archive/{provider}/{encoded}.jsonl"))
}

pub fn import_sessions(provider: &str, path: &str) -> Result<ImportReport> {
    let provider = match provider {
        "claude-ai" => AgentProvider::ClaudeAi,
        "chatgpt" => AgentProvider::ChatGpt,
        other => bail!("unsupported import provider `{other}`"),
    };
    let path = Path::new(path);
    let text = read_export(path)?;
    let sessions = parse_export(&provider, &text)?;
    let stamp = cache::file_stamp(path)
        .ok_or_else(|| anyhow::anyhow!("cannot stat import file {}", path.display()))?;
    let conn = crate::archive::open()?;
    let mut imported = 0usize;
    for session in sessions {
        let session_id = session
            .id
            .as_deref()
            .context("imported session has no stable id")?;
        let records = WorkRecord::chat_turns(provider.clone(), &session);
        if records.is_empty() {
            continue;
        }
        let source_path = PathBuf::from(format!("{}#{}", path.display(), session_id));
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: provider.command_name(),
                session_id,
                source_path: &source_path,
                cwd: None,
                workspace_key: "",
                title: session.title.as_deref(),
                stamp,
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )?;
        imported += 1;
    }
    Ok(ImportReport {
        provider: provider.command_name().to_string(),
        imported,
    })
}

fn read_export(path: &Path) -> Result<String> {
    if path.extension().and_then(|ext| ext.to_str()) != Some("zip") {
        return std::fs::read_to_string(path)
            .with_context(|| format!("failed to read export {}", path.display()));
    }
    let file =
        File::open(path).with_context(|| format!("failed to open export {}", path.display()))?;
    let mut archive = ZipArchive::new(file).context("invalid export ZIP")?;
    let mut matches = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let name = entry.name()?;
        if Path::new(name.as_ref())
            .file_name()
            .and_then(|name| name.to_str())
            == Some("conversations.json")
        {
            matches.push(index);
        }
    }
    let index = match matches.as_slice() {
        [index] => *index,
        [] => bail!("export ZIP does not contain conversations.json"),
        _ => bail!("export ZIP contains multiple conversations.json files"),
    };
    let mut entry = archive.by_index(index)?;
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .context("export conversations.json is not UTF-8")?;
    Ok(text)
}

fn parse_export(provider: &AgentProvider, text: &str) -> Result<Vec<AgentSession>> {
    let root: serde_json::Value =
        serde_json::from_str(text).context("conversation export is not JSON")?;
    let conversations = root
        .as_array()
        .or_else(|| {
            root.get("conversations")
                .and_then(serde_json::Value::as_array)
        })
        .context("conversation export must contain a conversations array")?;
    if provider == &AgentProvider::ClaudeAi {
        parse_claude(conversations)
    } else if provider == &AgentProvider::ChatGpt {
        parse_chatgpt(conversations)
    } else {
        bail!("unsupported import provider {}", provider.command_name())
    }
}

fn parse_claude(conversations: &[serde_json::Value]) -> Result<Vec<AgentSession>> {
    let mut sessions = Vec::new();
    for conversation in conversations {
        let id = conversation
            .get("uuid")
            .or_else(|| conversation.get("id"))
            .and_then(serde_json::Value::as_str)
            .map(addressable_id)
            .filter(|id| !id.is_empty())
            .context("Claude.ai conversation has no uuid")?;
        let mut session = imported_session(id, conversation.get("name").and_then(|v| v.as_str()));
        if let Some(messages) = conversation
            .get("chat_messages")
            .and_then(serde_json::Value::as_array)
        {
            for message in messages {
                let kind = match message.get("sender").and_then(serde_json::Value::as_str) {
                    Some("human") | Some("user") => AgentBlockKind::User,
                    Some("assistant") => AgentBlockKind::Assistant,
                    _ => continue,
                };
                let content = message.get("text").or_else(|| message.get("content"));
                if let Some(content) = content {
                    push_block(
                        &mut session,
                        kind,
                        timestamp(message),
                        None,
                        extract_content_text(content),
                    );
                }
            }
        }
        sessions.push(session.assemble());
    }
    Ok(sessions)
}

fn parse_chatgpt(conversations: &[serde_json::Value]) -> Result<Vec<AgentSession>> {
    let mut sessions = Vec::new();
    for conversation in conversations {
        let id = conversation
            .get("conversation_id")
            .or_else(|| conversation.get("id"))
            .and_then(serde_json::Value::as_str)
            .map(addressable_id)
            .filter(|id| !id.is_empty())
            .context("ChatGPT conversation has no conversation_id")?;
        let mut session = imported_session(
            id,
            conversation
                .get("title")
                .and_then(serde_json::Value::as_str),
        );
        let mapping = conversation
            .get("mapping")
            .and_then(serde_json::Value::as_object)
            .context("ChatGPT conversation has no mapping object")?;
        let mut messages = mapping
            .values()
            .filter_map(|node| node.get("message"))
            .filter_map(|message| {
                let role = message.pointer("/author/role")?.as_str()?;
                let kind = match role {
                    "user" => AgentBlockKind::User,
                    "assistant" => AgentBlockKind::Assistant,
                    "tool" => AgentBlockKind::ToolOutput,
                    _ => return None,
                };
                let content = message.get("content")?;
                let text = content
                    .get("parts")
                    .map(extract_content_text)
                    .unwrap_or_else(|| extract_content_text(content));
                Some((timestamp(message), kind, text))
            })
            .collect::<Vec<_>>();
        messages.sort_by(|left, right| left.0.cmp(&right.0));
        for (timestamp, kind, text) in messages {
            push_block(&mut session, kind, timestamp, None, text);
        }
        sessions.push(session.assemble());
    }
    Ok(sessions)
}

fn imported_session(id: String, title: Option<&str>) -> AgentDraft {
    AgentDraft {
        path: PathBuf::from(format!("imported#{id}")),
        id: Some(id),
        cwd: None,
        title: title.map(str::to_string),
        events: Vec::new(),
    }
}

fn timestamp(value: &serde_json::Value) -> Option<String> {
    let value = value
        .get("created_at")
        .or_else(|| value.get("create_time"))
        .or_else(|| value.get("timestamp"))?;
    if let Some(text) = value.as_str() {
        return Some(text.to_string());
    }
    let number = value.as_f64()?;
    let millis = if number.abs() >= 1_000_000_000_000.0 {
        number as i64
    } else {
        (number * 1_000.0) as i64
    };
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(millis).map(|time| time.to_rfc3339())
}

fn addressable_id(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_diff_aligns_records_by_index() {
        let conn = rusqlite::Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let seed = |session: &str, records: Vec<WorkRecord>| {
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: session,
                    source_path: Path::new(&format!("/repo/terminals/{session}.jsonl")),
                    cwd: Some("/repo"),
                    workspace_key: "repo-key",
                    title: Some(session),
                    stamp: (1, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("seed session");
        };
        seed(
            "left",
            vec![
                crate::test_fixtures::terminal_record("left", 1, "same", "one"),
                crate::test_fixtures::terminal_record("left", 2, "left", "two"),
            ],
        );
        seed(
            "right",
            vec![
                crate::test_fixtures::terminal_record("right", 1, "same", "one"),
                crate::test_fixtures::terminal_record("right", 2, "right", "two"),
                crate::test_fixtures::terminal_record("right", 3, "extra", "three"),
            ],
        );

        let report = session_diff_with_conn(&conn, ("terminal", "left"), ("terminal", "right"))
            .expect("diff sessions");
        assert_eq!(report.left_records, 2);
        assert_eq!(report.right_records, 3);
        assert_eq!(report.added, 1);
        assert_eq!(report.removed, 0);
        assert_eq!(report.changed.len(), 2);
        assert_eq!(report.changed[0].state, "changed");
        assert_eq!(report.changed[1].state, "added");
    }

    #[test]
    fn forget_and_prune_only_hide_local_archive_rows() {
        let conn = rusqlite::Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let seed = |session: &str, starred: bool| {
            let mut record = crate::test_fixtures::terminal_record(session, 1, session, "output");
            record.time.ended_at = Some("2020-01-01T00:00:00Z".to_string());
            let records = vec![record];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: session,
                    source_path: Path::new(&format!("/repo/terminals/{session}.jsonl")),
                    cwd: Some("/repo"),
                    workspace_key: "repo-key",
                    title: Some(session),
                    stamp: (1, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("seed session");
            if starred {
                conn.execute(
                    "UPDATE sessions SET starred = 1 WHERE id IN
                     (SELECT id FROM sessions_native WHERE provider = 'terminal' AND session_id = ?1)",
                    [session],
                )
                .expect("star");
            }
        };

        seed("forget-me", false);
        let forgotten = forget_with_conn(&conn, "terminal", "forget-me").expect("forget");
        assert!(forgotten.removed);
        assert!(store::session_row_by_key(&conn, "terminal", "forget-me")
            .expect("read row")
            .is_none());
        assert!(store::ignored_stamp(&conn, "terminal", "forget-me")
            .expect("read ignore marker")
            .is_some());

        seed("aged", false);
        seed("kept", true);
        let pruned = prune_with_conn(&conn, 1, true, true, false).expect("prune");
        assert_eq!(pruned.candidates, 1);
        assert_eq!(pruned.removed, 1);
        assert_eq!(pruned.skipped_starred, 1);
        assert!(store::session_row_by_key(&conn, "terminal", "aged")
            .expect("read old")
            .is_none());
        assert!(store::session_row_by_key(&conn, "terminal", "kept")
            .expect("read starred")
            .is_some());
    }

    #[test]
    fn prune_respects_retention_forever_and_cloud_copy_boundary() {
        let conn = rusqlite::Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let seed = |session: &str| {
            let mut record = crate::test_fixtures::terminal_record(session, 1, session, "output");
            record.time.ended_at = Some("2020-01-01T00:00:00Z".to_string());
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: session,
                    source_path: Path::new(&format!("/repo/terminals/{session}.jsonl")),
                    cwd: Some("/repo"),
                    workspace_key: "repo-key",
                    title: Some(session),
                    stamp: (1, 0, 0),
                    fingerprint: 0,
                    records: &[record],
                    usage_events: &[],
                },
            )
            .expect("seed session");
        };
        seed("forever");
        seed("unbacked");
        seed("verified");
        crate::studio::drive::policy::ensure_schema(&conn).expect("drive schema");
        crate::studio::drive::policy::save(
            &conn,
            &crate::studio::drive::policy::Target {
                canonical_id: crate::record::global_session_id_for("terminal", "forever"),
                provider: "terminal".to_string(),
                session_id: "forever".to_string(),
                local: true,
                offloaded: false,
            },
            crate::studio::drive::policy::PolicyFields {
                placement: Some(crate::studio::drive::policy::Placement::Evictable),
                retention: Some(crate::studio::drive::policy::Retention::Forever),
                ..crate::studio::drive::policy::PolicyFields::default()
            },
            0,
        )
        .expect("store forever policy");
        for session in ["forever", "verified"] {
            let row = store::session_row_by_key(&conn, "terminal", session)
                .expect("read row")
                .expect("session row");
            store::mark_cloud_backed(
                &conn,
                &[(
                    "terminal".to_string(),
                    session.to_string(),
                    row.content_revision,
                )],
            )
            .expect("mark verified row");
        }

        let guarded = session_prune_with_conn_with_cloud_copy(&conn, 1, true, false, true)
            .expect("guarded prune");
        assert_eq!(guarded.candidates, 1, "{guarded:?}");
        assert_eq!(guarded.removed, 1, "{guarded:?}");
        assert_eq!(guarded.skipped_unsynced, 1, "{guarded:?}");
        assert!(store::session_row_by_key(&conn, "terminal", "verified")
            .expect("row")
            .is_none());
        assert!(store::session_row_by_key(&conn, "terminal", "unbacked")
            .expect("row")
            .is_some());
        assert!(store::session_row_by_key(&conn, "terminal", "forever")
            .expect("row")
            .is_some());

        let voluntary = session_prune_with_conn_with_cloud_copy(&conn, 1, true, false, false)
            .expect("voluntary local prune");
        assert_eq!(voluntary.removed, 1, "{voluntary:?}");
        assert!(store::session_row_by_key(&conn, "terminal", "unbacked")
            .expect("row")
            .is_none());
        assert!(
            store::session_row_by_key(&conn, "terminal", "forever")
                .expect("row")
                .is_some(),
            "retention forever blocks prune even without cloud push"
        );
    }

    #[test]
    fn legacy_daemon_prune_requires_cloud_copy_only_when_cloud_push_is_configured() {
        let _env = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let home = tempfile::tempdir().expect("temporary home");
        std::env::set_var("SIVTR_HOME", home.path());
        let conn = rusqlite::Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let seed = |session: &str| {
            let mut record = crate::test_fixtures::terminal_record(session, 1, session, "output");
            record.time.ended_at = Some("2020-01-01T00:00:00Z".to_string());
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: session,
                    source_path: Path::new(&format!("/repo/terminals/{session}.jsonl")),
                    cwd: Some("/repo"),
                    workspace_key: "repo-key",
                    title: Some(session),
                    stamp: (1, 0, 0),
                    fingerprint: 0,
                    records: &[record],
                    usage_events: &[],
                },
            )
            .expect("seed session");
        };

        seed("local-only-home");
        let local = session_prune_with_conn(&conn, 1, true, false).expect("local prune");
        assert_eq!(local.removed, 1, "{local:?}");
        assert!(
            store::session_row_by_key(&conn, "terminal", "local-only-home")
                .expect("row")
                .is_none()
        );

        std::fs::write(
            home.path().join("cloud.toml"),
            "remote = \"file:///tmp/sivtr-cloud\"\nkey_file = \"/tmp/cloud.key\"\n",
        )
        .expect("write cloud settings");
        seed("cloud-unbacked");
        let guarded = session_prune_with_conn(&conn, 1, true, false).expect("guarded prune");
        assert_eq!(guarded.removed, 0, "{guarded:?}");
        assert_eq!(guarded.skipped_unsynced, 1, "{guarded:?}");
        assert!(
            store::session_row_by_key(&conn, "terminal", "cloud-unbacked")
                .expect("row")
                .is_some()
        );
    }

    #[test]
    fn imports_exported_session_metadata_records_and_usage() {
        let conn = rusqlite::Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let record = crate::test_fixtures::terminal_record("s1", 1, "cargo test", "ok");
        let exported = ExportSession {
            session: SessionMeta {
                provider: "terminal".to_string(),
                session_id: "s1".to_string(),
                title: Some("imported".to_string()),
                cwd: Some("/tmp/sivtr".to_string()),
                started_at: Some("2026-01-01T00:00:00Z".to_string()),
                ended_at: Some("2026-01-01T00:00:01Z".to_string()),
                record_count: 1,
                project: "sivtr".to_string(),
                starred: true,
            },
            records: vec![record],
            usage_events: vec![UsageEvent {
                model: "test-model".to_string(),
                input_tokens: 10,
                output_tokens: 20,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
                occurred_at: Some("2026-01-01T00:00:00Z".to_string()),
                dedup_key: "import-1".to_string(),
            }],
            tags: vec!["review".to_string()],
        };

        store::set_session_cursor(&conn, "terminal", "s1", 99, 1).expect("seed stale cursor");

        let report = import_archive_with_conn(&conn, std::slice::from_ref(&exported))
            .expect("import archive");
        assert_eq!(report.imported, 1);
        assert_eq!(report.skipped, 0);
        assert!(
            store::get_session_cursor(&conn, "terminal", "s1")
                .expect("read cursor")
                .is_none(),
            "import invalidates the native source cursor"
        );

        let row = store::session_row_by_key(&conn, "terminal", "s1")
            .expect("read row")
            .expect("imported row");
        assert!(row.source_path.starts_with("capture://archive/"));
        assert_eq!(row.title.as_deref(), Some("imported"));
        assert_eq!(row.cwd.as_deref(), Some("/tmp/sivtr"));
        assert!(row.starred);

        let records =
            store::load_records_by_row(&conn, row.row_id, BlobMode::Full).expect("load records");
        assert_eq!(records.len(), 1);
        let usage = store::load_usage_events(&conn, Some("terminal"), Some("s1"), None, None)
            .expect("load usage");
        assert_eq!(usage.len(), 1);
        assert_eq!(
            store::session_tags(&conn, "terminal", "s1").expect("load tags"),
            vec!["review".to_string()]
        );

        let removed = store::remove_missing_sessions(&conn, "terminal", &[])
            .expect("reconcile terminal sessions");
        assert_eq!(
            removed, 0,
            "imported sessions are protected from source reconcile"
        );

        let mut unstarred = exported;
        unstarred.session.starred = false;
        unstarred.usage_events.clear();
        import_archive_with_conn(&conn, &[unstarred]).expect("import unstarred archive");
        let row = store::session_row_by_key(&conn, "terminal", "s1")
            .expect("read row")
            .expect("imported row");
        assert!(!row.starred, "import restores a false starred value");
    }

    #[test]
    fn filters_local_session_lists_without_loading_every_row_into_cli() {
        let conn = rusqlite::Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        for (session, title, content) in [
            ("alpha", "Alpha session", "first"),
            ("beta", "Beta session", "second"),
        ] {
            let records = vec![crate::test_fixtures::terminal_record(
                session, 1, title, content,
            )];
            store::upsert_session(
                &conn,
                &SessionUpsert {
                    provider: "terminal",
                    session_id: session,
                    source_path: Path::new(&format!("/repo/terminals/{session}.jsonl")),
                    cwd: Some("/repo"),
                    workspace_key: "repo-key",
                    title: Some(title),
                    stamp: (1, 0, 0),
                    fingerprint: 0,
                    records: &records,
                    usage_events: &[],
                },
            )
            .expect("seed session");
        }

        let filtered = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                provider: Some("terminal"),
                query: Some("alpha"),
                limit: 50,
                ..SessionListFilter::default()
            },
        )
        .expect("filter sessions");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].session_id, "alpha");

        let limited = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                limit: 1,
                ..SessionListFilter::default()
            },
        )
        .expect("limit sessions");
        assert_eq!(limited.len(), 1);

        let provider_query = "terminal";
        store::add_session_tag(&conn, "terminal", "alpha", "review").expect("tag alpha");
        let tagged = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                tag: Some("review"),
                limit: 50,
                ..SessionListFilter::default()
            },
        )
        .expect("filter by tag");
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].session_id, "alpha");
        assert_eq!(tagged[0].tags, vec!["review".to_string()]);
        let normalized_tag = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                tag: Some(" #Review "),
                limit: 50,
                ..SessionListFilter::default()
            },
        )
        .expect("filter by a raw tag spelling");
        assert_eq!(
            normalized_tag.len(),
            1,
            "the filter normalizes like tagging"
        );
        let empty = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                query: Some(provider_query),
                limit: 0,
                ..SessionListFilter::default()
            },
        )
        .expect("zero limit");
        assert!(empty.is_empty(), "--limit 0 returns no sessions");
        assert_eq!(
            session_list_filtered_with_conn(
                &conn,
                SessionListFilter {
                    query: Some(provider_query),
                    limit: 50,
                    ..SessionListFilter::default()
                },
            )
            .expect("query provider")
            .len(),
            2,
            "--query matches the provider name"
        );

        let future = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                since: Some("2099-01-01"),
                limit: 50,
                ..SessionListFilter::default()
            },
        )
        .expect("filter by future date");
        assert!(future.is_empty());
    }

    #[test]
    fn filters_unicode_titles_and_preserves_subsecond_since() {
        let conn = rusqlite::Connection::open_in_memory().expect("open in-memory archive");
        crate::archive::schema::init_schema(&conn).expect("init schema");
        let mut record = crate::test_fixtures::terminal_record("unicode", 1, "École", "out");
        record.time.ended_at = Some("2026-01-01T10:00:00.200Z".to_string());
        let records = vec![record];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "unicode",
                source_path: Path::new("/repo/terminals/unicode.jsonl"),
                cwd: Some("/repo"),
                workspace_key: "repo-key",
                title: Some("École"),
                stamp: (1, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("seed session");

        let by_query = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                query: Some("école"),
                limit: 50,
                ..SessionListFilter::default()
            },
        )
        .expect("query unicode title");
        assert_eq!(by_query.len(), 1);
        assert_eq!(by_query[0].session_id, "unicode");

        let too_late = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                since: Some("2026-01-01T10:00:00.500Z"),
                limit: 50,
                ..SessionListFilter::default()
            },
        )
        .expect("filter with later cutoff");
        assert!(too_late.is_empty(), "subsecond cutoff is not truncated");

        let in_range = session_list_filtered_with_conn(
            &conn,
            SessionListFilter {
                since: Some("2026-01-01T10:00:00.100Z"),
                limit: 50,
                ..SessionListFilter::default()
            },
        )
        .expect("filter with earlier cutoff");
        assert_eq!(in_range.len(), 1);
    }

    #[test]
    fn parses_chatgpt_mapping_in_timestamp_order() {
        let sessions = parse_export(
            &AgentProvider::ChatGpt,
            r#"[{"conversation_id":"c1","title":"task","mapping":{
                "b":{"message":{"author":{"role":"assistant"},"content":{"parts":["answer"]},"create_time":2}},
                "a":{"message":{"author":{"role":"user"},"content":{"parts":["question"]},"create_time":1}}
            }}]"#,
        )
        .unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].blocks[0].text, "question");
        assert_eq!(sessions[0].blocks[1].text, "answer");
    }

    #[test]
    fn parses_claude_chat_messages() {
        let sessions = parse_export(
            &AgentProvider::ClaudeAi,
            r#"[{"uuid":"c1","name":"task","chat_messages":[
                {"sender":"human","text":"question"},
                {"sender":"assistant","text":"answer"}
            ]}]"#,
        )
        .unwrap();
        assert_eq!(sessions[0].blocks.len(), 2);
        assert_eq!(sessions[0].title.as_deref(), Some("task"));
    }
}
