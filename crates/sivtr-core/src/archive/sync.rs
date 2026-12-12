//! Archive sync: keep the unified store fresh from every conversation source.
//!
//! One incremental pass lists every agent provider and every workspace's
//! terminal logs, compares each source file's `(mtime, size)` stamp against
//! the archive, and re-parses only changed files. Sync failures are
//! per-source and reported — one broken provider never hides the rest.
//! Query paths call [`ensure_fresh`], which rate-limits passes with the
//! `[sync] max_age_secs` config so rapid successive searches skip the sweep.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;
use std::sync::{Mutex, TryLockError};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use fs2::FileExt;
use rusqlite::Connection;
use serde::Serialize;

use crate::agents::AgentProvider;
use crate::config::SivtrConfig;
use crate::query::SkippedSession;
use crate::record::WorkRecord;
use crate::session_source::{SessionSource, TerminalSource};
use crate::workspace;

use super::schema;
use super::store::{self, SessionUpsert, Stamp};

/// The archive namespace for terminal captures.
pub const TERMINAL_NAMESPACE: &str = "terminal";

/// Per-source sync counts.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncCounts {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub failed: usize,
}

impl SyncCounts {
    pub fn changed(&self) -> usize {
        self.added + self.updated + self.removed
    }
}

/// Outcome for one sync source (a provider, or the terminal aggregate).
#[derive(Debug, Clone, Serialize)]
pub struct SourceSyncReport {
    pub source: String,
    pub counts: SyncCounts,
    /// Source-level failure (listing, workspace scan) that aborted the whole
    /// source.
    pub error: Option<String>,
    /// Per-file parse failures: `(path, reason)`.
    pub failures: Vec<(PathBuf, String)>,
}

/// Full outcome of one sync pass.
#[derive(Debug, Clone, Serialize)]
pub struct SyncReport {
    pub sources: Vec<SourceSyncReport>,
    pub duration_ms: u64,
}

impl SyncReport {
    pub fn changed(&self) -> usize {
        self.sources
            .iter()
            .map(|source| source.counts.changed())
            .sum()
    }

    pub fn failed(&self) -> usize {
        self.sources.iter().map(|source| source.counts.failed).sum()
    }

    /// Sources whose listing or scan failed outright.
    pub fn errors(&self) -> Vec<&SourceSyncReport> {
        self.sources
            .iter()
            .filter(|source| source.error.is_some())
            .collect()
    }
}

/// Sync every source into the archive. `full` re-parses every session and
/// ignores cached stamps (a schema bump or a suspicious archive rebuilds
/// this way).
pub fn sync_all(full: bool) -> Result<SyncReport> {
    let conn = schema::open()?;
    sync_all_with_conn(&conn, full)
}

/// [`sync_all`] on a caller-owned connection, so one process pass reuses a
/// single handle (the query path syncs and reads on the same connection).
/// Background capture and query freshness share [`SYNC_GATE`], so they never
/// write the archive in parallel.
pub fn sync_all_with_conn(conn: &Connection, full: bool) -> Result<SyncReport> {
    let _gate = match SYNC_GATE.lock() {
        Ok(gate) => gate,
        Err(poison) => poison.into_inner(),
    };
    let Some(_file_lock) = acquire_sync_file_lock(true)? else {
        anyhow::bail!("archive sync lock was not acquired");
    };
    let max_age_secs = sync_max_age_secs()?;
    let report = sync_sources_gated(conn, full, max_age_secs)?;
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE)");
    let _ = crate::archive::store::prune_search_cache(conn);
    Ok(report)
}

/// Cross-process single-flight for archive writes. [`SYNC_GATE`] only covers
/// this process; the CLI, MCP server, and daemon each run their own copy, so
/// the cursor read and the upsert must be protected by a shared file lock.
fn sync_lock_path() -> PathBuf {
    workspace::home_dir()
        .join("cache")
        .join("archive.sync.lock")
}

fn acquire_sync_file_lock(blocking: bool) -> Result<Option<File>> {
    let path = sync_lock_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create sync lock directory {}", parent.display())
        })?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .with_context(|| format!("Failed to open sync lock {}", path.display()))?;
    let result = if blocking {
        file.lock_exclusive()
    } else {
        file.try_lock_exclusive()
    };
    match result {
        Ok(()) => Ok(Some(file)),
        // Another process owns the pass: query callers read the archive as-is
        // instead of queuing behind a sweep.
        Err(error) if !blocking && is_lock_contended(&error) => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Failed to lock {}", path.display())),
    }
}

fn is_lock_contended(error: &std::io::Error) -> bool {
    error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
}

fn sync_sources_gated(conn: &Connection, full: bool, max_age_secs: u64) -> Result<SyncReport> {
    let providers: Vec<_> = AgentProvider::all()
        .iter()
        .filter(|spec| spec.provider.has_native_source())
        .map(|spec| spec.provider.clone())
        .collect();
    sync_sources(conn, full, &providers, true, max_age_secs)
}

/// Provider session totals after the same archive freshness pass used by all
/// query surfaces. A failed provider is reported without exposing a second
/// native listing path to callers.
#[derive(Debug, Clone)]
pub struct ProviderArchiveStatus {
    pub name: String,
    pub sessions: usize,
    pub error: Option<String>,
}

pub fn provider_status() -> Result<Vec<ProviderArchiveStatus>> {
    let conn = schema::open()?;
    provider_status_with_conn(&conn)
}

pub fn provider_status_with_conn(conn: &Connection) -> Result<Vec<ProviderArchiveStatus>> {
    let skipped = ensure_fresh_with_conn(conn)?;
    let counts = store::provider_counts(conn)?;
    let counts: HashMap<String, i64> = counts
        .into_iter()
        .map(|count| (count.provider, count.sessions))
        .collect();

    AgentProvider::all()
        .iter()
        .filter(|spec| spec.provider.has_native_source())
        .map(|spec| {
            let provider = spec.provider.command_name();
            let errors: Vec<String> = skipped
                .iter()
                .filter(|entry| entry.namespace == provider)
                .map(|entry| format!("{}: {}", entry.path.display(), entry.error))
                .collect();
            let error = if errors.is_empty() {
                store::source_sync_last_error(conn, provider)?
            } else {
                Some(errors.join("; "))
            };
            let sessions = usize::try_from(counts.get(provider).copied().unwrap_or_default())
                .context("archived provider session count is negative")?;
            Ok(ProviderArchiveStatus {
                name: spec.provider.name().to_string(),
                sessions,
                error,
            })
        })
        .collect()
}

fn sync_sources(
    conn: &Connection,
    full: bool,
    providers: &[AgentProvider],
    include_terminals: bool,
    max_age_secs: u64,
) -> Result<SyncReport> {
    let started = std::time::Instant::now();

    let mut sources = Vec::new();
    for provider in providers {
        sources.push(sync_provider(conn, provider, full));
    }
    if include_terminals {
        sources.push(sync_terminals(conn, full));
    }

    // Freshness is per source: a failing file only backs off its own source,
    // never the whole archive. Reads stay responsive and healthy sources keep
    // advancing.
    for source in &sources {
        let error = source.error.clone().or_else(|| {
            source
                .failures
                .first()
                .map(|(path, reason)| format!("{}: {reason}", path.display()))
        });
        store::record_source_sync(conn, &source.source, max_age_secs, error.as_deref())?;
    }

    Ok(SyncReport {
        sources,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

/// ACP is append-only: decode only the bytes after the persisted cursor and
/// append their WorkRecords to the existing session instead of re-parsing the
/// whole transcript.
fn sync_acp_provider(conn: &Connection, full: bool) -> SourceSyncReport {
    let mut counts = SyncCounts::default();
    let mut failures = Vec::new();
    let listing = match crate::agents::profile::list(&AgentProvider::Acp, None) {
        Ok(listing) => listing,
        Err(error) => {
            return SourceSyncReport {
                source: "acp".to_string(),
                counts,
                error: Some(format!("{error:#}")),
                failures,
            };
        }
    };
    let offloaded_keys = match store::offloaded_keys(conn, Some("acp")) {
        Ok(keys) => keys,
        Err(error) => {
            return SourceSyncReport {
                source: "acp".to_string(),
                counts,
                error: Some(format!(
                    "failed to read offloaded sessions for acp: {error:#}"
                )),
                failures,
            };
        }
    };
    let offloaded_paths = match store::offloaded_source_paths(conn, Some("acp")) {
        Ok(paths) => paths,
        Err(error) => {
            return SourceSyncReport {
                source: "acp".to_string(),
                counts,
                error: Some(format!(
                    "failed to read offloaded sessions for acp: {error:#}"
                )),
                failures,
            };
        }
    };
    let mut source_paths = Vec::new();
    for info in listing.0 {
        let session_id = info.id.clone().unwrap_or_else(|| {
            info.path
                .parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str())
                .unwrap_or("acp-session")
                .to_string()
        });
        let source_path = info.path.to_string_lossy().into_owned();
        source_paths.push(source_path.clone());
        if offloaded_keys.contains(&("acp".to_string(), session_id.clone()))
            || offloaded_paths.contains(&source_path)
        {
            continue;
        }
        let existing = match store::session_row_by_key(conn, "acp", &session_id) {
            Ok(row) => row,
            Err(error) => {
                failures.push((info.path.clone(), format!("{error:#}")));
                counts.failed += 1;
                continue;
            }
        };
        let cursor = match store::get_session_cursor(conn, "acp", &session_id) {
            Ok(cursor) => {
                cursor.filter(|(_, version)| *version == crate::agents::registry::DECODER_VERSION)
            }
            Err(error) => {
                failures.push((info.path.clone(), format!("{error:#}")));
                counts.failed += 1;
                continue;
            }
        };
        let offset = match cursor {
            Some((offset, _)) if !full => offset.max(0) as u64,
            _ => 0,
        };
        let (draft, new_offset) = match crate::agents::acp::decode_updates_from(&info.path, offset)
        {
            Ok(value) => value,
            Err(error) => {
                failures.push((info.path.clone(), format!("{error:#}")));
                counts.failed += 1;
                continue;
            }
        };
        let tail = crate::agents::registry::assemble(draft);
        let old_records = if full || cursor.is_none() {
            Vec::new()
        } else if let Some(row) = &existing {
            match store::load_records_by_row(conn, row.row_id, store::BlobMode::Full) {
                Ok(records) => records,
                Err(error) => {
                    failures.push((info.path.clone(), format!("{error:#}")));
                    counts.failed += 1;
                    continue;
                }
            }
        } else {
            Vec::new()
        };
        let mut new_records =
            WorkRecord::chat_turns_starting_at(AgentProvider::Acp, &tail, old_records.len());
        // A trailing user chunk is an open turn; keep it pending instead of
        // storing a user-only record and advancing past the assistant reply.
        if tail.blocks.last().map(|block| block.kind) == Some(crate::agents::AgentBlockKind::User) {
            new_records.pop();
        }
        let has_new = !new_records.is_empty();
        if !has_new {
            if existing.is_none() {
                // A user-only or turn-marker tail has no record yet; leave the
                // cursor at the previous boundary so the next pass re-reads it.
                continue;
            }
            if old_records.is_empty() {
                // A full rebuild with no complete turn must not replace the
                // archived session with an empty record list.
                counts.unchanged += 1;
                continue;
            }
        }
        let mut records = old_records;
        records.extend(new_records);
        let cwd = info.cwd.as_deref().or(tail.cwd.as_deref());
        let workspace_key = cwd
            .map(Path::new)
            .and_then(workspace::repo_identity)
            .unwrap_or_default();
        let usage_events = match crate::usage::extract::extract("acp", &info.path) {
            Ok(events) => events,
            Err(error) => {
                failures.push((info.path.clone(), format!("{error:#}")));
                counts.failed += 1;
                continue;
            }
        };
        let Some(stamp) = crate::cache::file_stamp(&info.path) else {
            failures.push((info.path.clone(), "session file disappeared".to_string()));
            counts.failed += 1;
            continue;
        };
        match store::skip_ignored_session(conn, "acp", &session_id, stamp, 0) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(error) => {
                failures.push((
                    info.path.clone(),
                    format!("failed to read ignore marker: {error:#}"),
                ));
                counts.failed += 1;
                continue;
            }
        }
        let inserted = match store::upsert_session(
            conn,
            &SessionUpsert {
                provider: "acp",
                session_id: &session_id,
                source_path: &info.path,
                cwd,
                workspace_key: &workspace_key,
                title: info.title.as_deref().or(tail.title.as_deref()),
                stamp,
                fingerprint: 0,
                records: &records,
                usage_events: &usage_events,
            },
        ) {
            Ok(inserted) => inserted,
            Err(error) => {
                failures.push((info.path.clone(), format!("{error:#}")));
                counts.failed += 1;
                continue;
            }
        };
        if has_new {
            if inserted {
                counts.added += 1;
            } else {
                counts.updated += 1;
            }
        } else {
            counts.unchanged += 1;
        }
        if !has_new {
            // Refresh the source stamp but keep the old cursor so a later
            // assistant chunk completes this turn from the same offset.
            continue;
        }
        if let Err(error) = store::set_session_cursor(
            conn,
            "acp",
            &session_id,
            new_offset as i64,
            crate::agents::registry::DECODER_VERSION,
        ) {
            failures.push((info.path, format!("{error:#}")));
            counts.failed += 1;
        }
    }
    // A missing store root keeps the archived ACP history (the volume may be
    // temporarily unavailable). An existing root with no sessions means every
    // session, including the last one, was deleted and must reconcile.
    let store_root_exists = crate::agents::acp::store_dir().is_dir();
    if !source_paths.is_empty() || store_root_exists {
        match store::remove_missing_sessions(conn, "acp", &source_paths) {
            Ok(removed) => counts.removed = removed,
            Err(error) => {
                failures.push((
                    PathBuf::from("<acp>"),
                    format!("failed to reconcile removed sessions: {error:#}"),
                ));
                counts.failed += 1;
            }
        }
    }
    SourceSyncReport {
        source: "acp".to_string(),
        counts,
        error: None,
        failures,
    }
}

/// Sync one agent provider's sessions through the shared discovery engine.
fn sync_provider(conn: &Connection, provider: &AgentProvider, full: bool) -> SourceSyncReport {
    if provider == &AgentProvider::Acp {
        return sync_acp_provider(conn, full);
    }
    let report = |counts: SyncCounts, error: Option<String>, failures: Vec<(PathBuf, String)>| {
        SourceSyncReport {
            source: provider.command_name().to_string(),
            counts,
            error,
            failures,
        }
    };

    let known = match store::provider_fingerprints(conn, provider.command_name()) {
        Ok(known) => known,
        Err(error) => {
            return report(
                SyncCounts::default(),
                Some(format!("{error:#}")),
                Vec::new(),
            )
        }
    };
    let scan = match crate::agents::engine::scan_provider(provider, None, full, &known) {
        Ok(scan) => scan,
        Err(error) => {
            return report(
                SyncCounts::default(),
                Some(format!("{error:#}")),
                Vec::new(),
            )
        }
    };

    let mut counts = SyncCounts {
        unchanged: scan.unchanged,
        failed: scan.failures.len(),
        ..SyncCounts::default()
    };
    let mut failures = scan.failures;
    let offloaded_keys = match store::offloaded_keys(conn, Some(provider.command_name())) {
        Ok(keys) => keys,
        Err(error) => {
            return report(
                counts,
                Some(format!(
                    "failed to read offloaded sessions for {}: {error:#}",
                    provider.command_name()
                )),
                failures,
            )
        }
    };
    let offloaded_paths = match store::offloaded_source_paths(conn, Some(provider.command_name())) {
        Ok(paths) => paths,
        Err(error) => {
            return report(
                counts,
                Some(format!(
                    "failed to read offloaded sessions for {}: {error:#}",
                    provider.command_name()
                )),
                failures,
            )
        }
    };
    let source_paths: Vec<String> = scan
        .present_paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let provider_name = provider.command_name().to_string();
    for session in scan.sessions {
        let source_path = session.path.to_string_lossy().into_owned();
        let archive_id: String = match conn
            .query_row(
                "SELECT session_id FROM sessions_native
                 WHERE provider = ?1 AND (session_id = ?2 OR source_path = ?3) LIMIT 1",
                rusqlite::params![provider_name, session.key, source_path],
                |row| row.get(0),
            )
            .optional()
        {
            Ok(Some(id)) => id,
            Ok(None) => session.key.clone(),
            Err(error) => {
                counts.failed += 1;
                failures.push((
                    session.path.clone(),
                    format!("failed to resolve the source archive identity: {error:#}"),
                ));
                continue;
            }
        };
        if offloaded_keys.contains(&(provider_name.clone(), archive_id.clone()))
            || offloaded_paths.contains(&source_path)
        {
            continue;
        }
        let stamp = crate::agents::engine::ProviderScan::session_stamp(&session);
        let fingerprint = crate::agents::engine::files_fingerprint(&session.files);
        match store::skip_ignored_session(conn, &provider_name, &archive_id, stamp, fingerprint) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(error) => {
                counts.failed += 1;
                failures.push((
                    session.path.clone(),
                    format!("failed to read ignore marker: {error:#}"),
                ));
                continue;
            }
        }
        match sync_engine_session(conn, provider, &session) {
            Ok(was_new) => {
                if was_new {
                    counts.added += 1;
                } else {
                    counts.updated += 1;
                }
            }
            Err(error) => {
                counts.failed += 1;
                failures.push((session.path.clone(), format!("{error:#}")));
            }
        }
    }
    // Reconcile only after a complete scan: a failed root or file must never
    // turn into a deletion.
    if scan.complete {
        match store::remove_missing_sessions(conn, provider.command_name(), &source_paths) {
            Ok(removed) => counts.removed = removed,
            Err(error) => {
                counts.failed += 1;
                failures.push((
                    PathBuf::from(format!("<{}>", provider.command_name())),
                    format!("failed to reconcile removed sessions: {error:#}"),
                ));
            }
        }
    }
    report(counts, None, failures)
}

/// Sync the terminal logs of every known workspace under one report.
fn sync_terminals(conn: &Connection, full: bool) -> SourceSyncReport {
    let mut counts = SyncCounts::default();
    let mut first_error: Option<String> = None;
    let mut failures = Vec::new();
    let offloaded_paths = match store::offloaded_source_paths(conn, Some(TERMINAL_NAMESPACE)) {
        Ok(paths) => paths,
        Err(error) => {
            return SourceSyncReport {
                source: TERMINAL_NAMESPACE.to_string(),
                counts,
                error: Some(format!(
                    "failed to read offloaded terminal sessions: {error:#}"
                )),
                failures,
            };
        }
    };
    let offloaded_keys = match store::offloaded_keys(conn, Some(TERMINAL_NAMESPACE)) {
        Ok(keys) => keys,
        Err(error) => {
            return SourceSyncReport {
                source: TERMINAL_NAMESPACE.to_string(),
                counts,
                error: Some(format!(
                    "failed to read offloaded terminal sessions: {error:#}"
                )),
                failures,
            };
        }
    };

    let workspaces = match workspace::list_workspaces() {
        Ok(workspaces) => workspaces,
        Err(error) => {
            return SourceSyncReport {
                source: TERMINAL_NAMESPACE.to_string(),
                counts,
                error: Some(format!("{error:#}")),
                failures,
            };
        }
    };

    let stamps: HashMap<String, Stamp> = match store::provider_stamps(conn, TERMINAL_NAMESPACE) {
        Ok(stamps) => stamps,
        Err(error) => {
            return SourceSyncReport {
                source: TERMINAL_NAMESPACE.to_string(),
                counts,
                error: Some(format!("{error:#}")),
                failures,
            };
        }
    };
    let mut source_paths = Vec::new();

    for meta in workspaces {
        let root = PathBuf::from(&meta.root);
        let logs = match workspace::terminal_log_paths_for_workspace(&root) {
            Ok(logs) => logs,
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(format!("{error:#}"));
                }
                continue;
            }
        };
        for path in logs {
            let source_path = path.to_string_lossy().into_owned();
            source_paths.push(source_path.clone());
            let session_id = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("current")
                .to_string();
            if offloaded_paths.contains(&source_path)
                || offloaded_keys.contains(&(TERMINAL_NAMESPACE.to_string(), session_id.clone()))
            {
                continue;
            }
            let Some(stamp) = crate::cache::file_stamp(&path) else {
                counts.failed += 1;
                failures.push((path.clone(), "source disappeared before sync".to_string()));
                continue;
            };
            if !full && stamps.get(path.to_string_lossy().as_ref()) == Some(&stamp) {
                counts.unchanged += 1;
                continue;
            }
            match store::skip_ignored_session(conn, TERMINAL_NAMESPACE, &session_id, stamp, 0) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => {
                    counts.failed += 1;
                    failures.push((
                        path.clone(),
                        format!("failed to read ignore marker: {error:#}"),
                    ));
                    continue;
                }
            }
            match sync_session(
                conn,
                &TerminalSource,
                &path,
                Some(&session_id),
                None,
                None,
                stamp,
            ) {
                Ok(was_new) => {
                    if was_new {
                        counts.added += 1;
                    } else {
                        counts.updated += 1;
                    }
                }
                Err(error) => {
                    counts.failed += 1;
                    failures.push((path.clone(), format!("{error:#}")));
                }
            }
        }
    }

    if first_error.is_none() {
        match store::remove_missing_sessions(conn, TERMINAL_NAMESPACE, &source_paths) {
            Ok(removed) => counts.removed = removed,
            Err(error) => {
                counts.failed += 1;
                failures.push((
                    PathBuf::from("<terminal>"),
                    format!("failed to reconcile removed sessions: {error:#}"),
                ));
            }
        }
    }

    SourceSyncReport {
        source: TERMINAL_NAMESPACE.to_string(),
        counts,
        error: first_error,
        failures,
    }
}

fn refreshed_native_link(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    path: &Path,
) -> Result<Option<crate::session::NativeLink>> {
    let Some(link) = super::session_native_link::for_session(
        conn,
        &crate::session::SessionId::new(session_id)?,
        provider,
    )?
    else {
        return Ok(None);
    };
    if link.path.as_deref() == Some(path.to_string_lossy().as_ref()) {
        return Ok(None);
    }
    let mut refreshed = link;
    refreshed.path = Some(path.display().to_string());
    Ok(Some(refreshed))
}

fn upsert_snapshot(
    conn: &Connection,
    up: &SessionUpsert,
    origin: crate::archive::SessionOrigin,
    body: &crate::session::SessionBody,
    attachments: &std::collections::BTreeMap<String, Vec<u8>>,
    link: Option<&crate::session::NativeLink>,
) -> Result<bool> {
    store::write_session(
        conn,
        up,
        store::SessionWrite {
            cloud_backed: false,
            clear_cursor: false,
            origin,
            body: Some(body),
            attachments,
            link,
        },
    )
    .map(|(inserted, _)| inserted)
}

/// Store one engine-assembled session. Returns `true` when a new row was
/// created.
fn sync_engine_session(
    conn: &Connection,
    provider: &AgentProvider,
    session: &crate::agents::engine::EngineSession,
) -> Result<bool> {
    let mut document = crate::agents::session_reader::session_from_agent(
        provider.clone(),
        session.session.clone(),
    )?;
    let decoded_id = document.id.as_str().to_string();
    let session_id =
        super::session_native_link::session_for_native(conn, provider.command_name(), &decoded_id)?
            .map(|id| id.as_str().to_string())
            .unwrap_or_else(|| session.key.clone());
    document.id = crate::session::SessionId::new(session_id.clone())?;
    let records = crate::session::project(&document)?;
    let usage_events = crate::usage::extract::extract(provider.command_name(), &session.path)?;
    let workspace_key = session
        .cwd
        .as_deref()
        .map(Path::new)
        .and_then(workspace::repo_identity)
        .unwrap_or_default();
    let fingerprint = crate::agents::engine::files_fingerprint(&session.files);
    let refreshed =
        refreshed_native_link(conn, provider.command_name(), &session_id, &session.path)?;
    let inserted = upsert_snapshot(
        conn,
        &SessionUpsert {
            provider: provider.command_name(),
            session_id: &session_id,
            source_path: &session.path,
            cwd: session.cwd.as_deref(),
            workspace_key: &workspace_key,
            title: session.title.as_deref(),
            stamp: crate::agents::engine::ProviderScan::session_stamp(session),
            fingerprint,
            records: &records,
            usage_events: &usage_events,
        },
        crate::archive::SessionOrigin::Native,
        &document.body,
        &document.attachments,
        refreshed.as_ref(),
    )?;
    let cursor = if session.path.extension().and_then(|value| value.to_str()) == Some("jsonl")
        && session.path.file_name().and_then(|value| value.to_str()) == Some("updates.jsonl")
    {
        std::fs::metadata(&session.path)
            .map(|meta| meta.len() as i64)
            .unwrap_or(records.len() as i64)
    } else {
        records.len() as i64
    };
    store::set_session_cursor(
        conn,
        provider.command_name(),
        &session_id,
        cursor,
        crate::agents::registry::DECODER_VERSION,
    )?;
    Ok(inserted)
}

/// Refresh one provider now, ignoring its freshness deadline. Used by exact
/// reads whose source path is virtual (no file to parse directly) and by ACP,
/// whose committed-turn cursor must stay on the sync path.
pub(crate) fn refresh_provider(
    conn: &Connection,
    provider: &AgentProvider,
    expected_path: Option<&Path>,
) -> Result<()> {
    let _gate = match SYNC_GATE.lock() {
        Ok(gate) => gate,
        Err(poison) => poison.into_inner(),
    };
    let Some(_file_lock) = acquire_sync_file_lock(true)? else {
        anyhow::bail!("archive sync lock was not acquired");
    };
    let max_age_secs = sync_max_age_secs()?;
    let report = sync_provider(conn, provider, false);
    let session_failure = expected_path.and_then(|expected| {
        report
            .failures
            .iter()
            .find(|(path, _)| path_matches_source(path, expected))
            .map(|(path, reason)| format!("{}: {reason}", path.display()))
    });
    // Persist every provider failure so status and backoff stay accurate,
    // even when the requested session itself is healthy.
    let persisted = report.error.clone().or_else(|| {
        report
            .failures
            .first()
            .map(|(path, reason)| format!("{}: {reason}", path.display()))
    });
    // Record the backoff first, then tell the exact-read caller why its
    // session is missing instead of serving the stale archived copy.
    store::record_source_sync(conn, &report.source, max_age_secs, persisted.as_deref())?;
    if let Some(error) = report.error {
        anyhow::bail!("{error}");
    }
    if let Some(error) = session_failure {
        anyhow::bail!("{error}");
    }
    Ok(())
}

/// A virtual source path can share the physical database path as a prefix.
fn path_matches_source(candidate: &Path, expected: &Path) -> bool {
    if candidate == expected {
        return true;
    }
    let candidate = candidate.to_string_lossy();
    let expected = expected.to_string_lossy();
    expected
        .strip_prefix(candidate.as_ref())
        .is_some_and(|rest| {
            rest.starts_with('#') || rest.starts_with('/') || rest.starts_with('\\')
        })
}

/// Refresh one session for an exact ref read without the global freshness TTL.
/// A missing live session leaves the archive untouched; parse and storage
/// errors propagate.
pub(crate) fn refresh_session(
    conn: &Connection,
    provider: &AgentProvider,
    session_id: &str,
    cwd: &Path,
) -> Result<()> {
    if store::is_offloaded(conn, provider.command_name(), session_id)? {
        return Ok(());
    }
    // Exact refs resolve through the archive: the stored source path opens one
    // file instead of listing every session of the provider. An unchanged file
    // needs no parse at all. Sibling-merging providers still need their scan
    // because one logical session spans files.
    if provider == &AgentProvider::Acp {
        let expected = store::session_ids_matching_in_workspace(
            conn,
            provider.command_name(),
            session_id,
            Some(cwd),
        )?
        .first()
        .and_then(|full_id| {
            store::session_source_state(conn, provider.command_name(), full_id)
                .ok()
                .flatten()
                .map(|(path, _)| PathBuf::from(path))
        });
        refresh_provider(conn, provider, expected.as_deref())?;
        return Ok(());
    }
    if !crate::agents::profile::merges_siblings(provider) {
        let matches = store::session_ids_matching_in_workspace(
            conn,
            provider.command_name(),
            session_id,
            Some(cwd),
        )?;
        if let [full_id] = matches.as_slice() {
            if let Some((path, stamp)) =
                store::session_source_state(conn, provider.command_name(), full_id)?
            {
                let path = PathBuf::from(path);
                // Virtual paths (for example Zed's threads.db#id) have no file
                // to stat or parse; run the provider sync that owns them.
                if !path.exists() {
                    refresh_provider(conn, provider, Some(&path))?;
                    return Ok(());
                }
                // Directory-backed sessions can change below the directory
                // stamp, so only single files may skip the parse.
                if path.is_file() && crate::cache::file_stamp(&path) == Some(stamp) {
                    return Ok(());
                }
                if let Some(session) =
                    crate::agents::engine::load_session_file(provider, full_id.clone(), &path)?
                {
                    sync_engine_session(conn, provider, &session)?;
                    return Ok(());
                }
            }
        }
    }
    let Some(session) = crate::agents::engine::scan_session(provider, session_id, Some(cwd))?
    else {
        return Ok(());
    };
    sync_engine_session(conn, provider, &session).map(|_| ())
}

/// Parse one source file and store its records. Returns `true` when a new
/// session row was created.
///
/// The session id is derived from the parsed records' canonical session id
/// when available, otherwise from the provider's listing id. Sources without
/// either stable identity are rejected instead of being assigned a guess.
///
/// Usage extraction runs in the same source transaction boundary: providers
/// whose transcripts carry per-call token usage contribute `usage_events`
/// rows, and an extraction/storage error fails this source rather than
/// publishing a session with incomplete accounting.
pub fn sync_session(
    conn: &Connection,
    source: &dyn SessionSource,
    path: &Path,
    listing_id: Option<&str>,
    listing_title: Option<&str>,
    listing_cwd: Option<&str>,
    stamp: Stamp,
) -> Result<bool> {
    let provider = source.namespace();
    let agent_provider = AgentProvider::parse(provider);
    let mut document = agent_provider
        .as_ref()
        .map(|provider| crate::agents::session_reader::read_session(provider.clone(), path))
        .transpose()?;
    let (records, body, attachments, origin, session_id) = match document.take() {
        Some(mut document) => {
            let native_session_id = document.id.as_str().to_string();
            let session_id =
                super::session_native_link::session_for_native(conn, provider, &native_session_id)?
                    .map(|id| id.as_str().to_string())
                    .unwrap_or(native_session_id);
            document.id = crate::session::SessionId::new(session_id.clone())?;
            let records = crate::session::project(&document)?;
            (
                records,
                document.body,
                document.attachments,
                crate::archive::SessionOrigin::Native,
                session_id,
            )
        }
        None => {
            let records = SessionSource::parse_file(source, path)?;
            let session_id = derive_session_id(&records, listing_id)?;
            let body = crate::session::SessionBody::captured(records.clone());
            (
                records,
                body,
                std::collections::BTreeMap::new(),
                crate::archive::SessionOrigin::Capture,
                session_id,
            )
        }
    };
    let usage_events = crate::usage::extract::extract(provider, path)?;
    let cwd = records
        .iter()
        .find_map(|record| record.cwd.clone())
        .or_else(|| listing_cwd.map(str::to_string));
    let workspace_key = cwd
        .as_deref()
        .map(Path::new)
        .and_then(workspace::repo_identity)
        .unwrap_or_default();

    let refreshed = refreshed_native_link(conn, provider, &session_id, path)?;
    let inserted = upsert_snapshot(
        conn,
        &SessionUpsert {
            provider,
            session_id: &session_id,
            source_path: path,
            cwd: cwd.as_deref(),
            workspace_key: &workspace_key,
            title: listing_title,
            stamp,
            fingerprint: 0,
            records: &records,
            usage_events: &usage_events,
        },
        origin,
        &body,
        &attachments,
        refreshed.as_ref(),
    )?;
    Ok(inserted)
}

/// Prefer the canonical session id the records themselves carry, then use the
/// stable id supplied by the provider listing.
fn derive_session_id(records: &[WorkRecord], listing_id: Option<&str>) -> Result<String> {
    records
        .iter()
        .find_map(|record| {
            record
                .session
                .canonical_id
                .clone()
                .filter(|id| !id.trim().is_empty())
        })
        .or_else(|| {
            listing_id
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
        })
        .ok_or_else(|| anyhow::anyhow!("source session has no stable session id"))
}

/// Rate-limited freshness pass for query paths: re-sync only when the last
/// pass is older than `[sync] max_age_secs`. Returns per-source failures so
/// callers can surface skipped sources instead of silently missing records.
pub fn ensure_fresh() -> Result<Vec<SkippedSession>> {
    let conn = schema::open()?;
    ensure_fresh_with_conn(&conn)
}

/// [`ensure_fresh`] on a caller-owned connection.
///
/// One archive write pass at a time per process: concurrent readers (the
/// browse TUI spawns one loader per source) and background capture
/// single-flight on [`SYNC_GATE`]. The first caller runs the pass; everyone
/// else fails open and reads the archive as-is (stale-while-revalidate: WAL
/// readers never block, and any later query re-checks the stamp). Without the
/// gate, N concurrent readers each run a full sweep and race each other's
/// SQLite writes.
static SYNC_GATE: Mutex<()> = Mutex::new(());

pub fn ensure_fresh_with_conn(conn: &Connection) -> Result<Vec<SkippedSession>> {
    let _gate = match SYNC_GATE.try_lock() {
        Ok(gate) => gate,
        // Another pass is already running in this process: read the current
        // archive instead of queuing behind it.
        Err(TryLockError::WouldBlock) => return Ok(Vec::new()),
        // A panicked pass leaves the gate poisoned; keep syncing.
        Err(TryLockError::Poisoned(poison)) => poison.into_inner(),
    };
    let Some(_file_lock) = acquire_sync_file_lock(false)? else {
        return Ok(Vec::new());
    };

    // Re-check each source's TTL under both gates: a concurrent process may
    // have just scanned a source, making our pass redundant for it.
    let max_age_secs = sync_max_age_secs()?;
    let mut providers = Vec::new();
    for spec in AgentProvider::all() {
        if !spec.provider.has_native_source() {
            continue;
        }
        if max_age_secs == 0 || source_due(conn, spec.provider.command_name(), max_age_secs)? {
            providers.push(spec.provider.clone());
        }
    }
    let terminals_due = max_age_secs == 0 || source_due(conn, TERMINAL_NAMESPACE, max_age_secs)?;
    if providers.is_empty() && !terminals_due {
        return Ok(Vec::new());
    }

    let report = sync_sources(conn, false, &providers, terminals_due, max_age_secs)?;
    // Bound the WAL after a write batch; a busy reader makes this a no-op and
    // the next pass retries, so a failure here must not fail the query.
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE)");
    let _ = crate::archive::store::prune_search_cache(conn);
    let mut skipped = Vec::new();
    for source in &report.sources {
        if let Some(error) = &source.error {
            skipped.push(SkippedSession {
                namespace: source.source.clone(),
                path: PathBuf::from(format!("<{}>", source.source)),
                error: error.clone(),
            });
        }
        for (path, error) in &source.failures {
            skipped.push(SkippedSession {
                namespace: source.source.clone(),
                path: path.clone(),
                error: error.clone(),
            });
        }
    }
    Ok(skipped)
}

/// Whether one source may be scanned now. Successful sources compare their
/// last success against the *current* interval, so a lowered `max_age_secs`
/// takes effect immediately; failures keep their exponential backoff deadline.
fn source_due(conn: &Connection, source: &str, max_age_secs: u64) -> Result<bool> {
    let Some(state) = store::source_sync_state(conn, source)? else {
        return Ok(true);
    };
    let now = Utc::now();
    if state.failures == 0 {
        return match DateTime::parse_from_rfc3339(&state.synced_at) {
            Ok(synced) => {
                let age = now.signed_duration_since(synced.with_timezone(&Utc));
                Ok(age.num_seconds() >= i64::try_from(max_age_secs).unwrap_or(i64::MAX))
            }
            Err(_) => Ok(true),
        };
    }
    match DateTime::parse_from_rfc3339(&state.next_sync_at) {
        Ok(next) => Ok(now >= next.with_timezone(&Utc)),
        Err(_) => Ok(true),
    }
}

/// Read `[sync] max_age_secs`; malformed configuration is an error rather
/// than a reason to silently change query freshness.
fn sync_max_age_secs() -> Result<u64> {
    Ok(SivtrConfig::load()?.sync.max_age_secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn ensure_fresh_never_hard_fails_on_empty_environments() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().expect("create temporary data directory");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", dir.path());
        // With no real agent homes and no workspaces, sync succeeds with
        // empty listings or per-provider errors — never a hard failure.
        // Providers whose homes are missing error their listing, so every
        // skip entry carries a reason; the stamp stays held by the dirty
        // pass (a_failed_source_holds_the_freshness_stamp covers that).
        let skipped = ensure_fresh().expect("sync tolerates empty environments");
        assert!(skipped.iter().all(|entry| !entry.error.is_empty()));
        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn a_failed_source_holds_the_freshness_stamp() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().expect("create temporary data directory");
        let previous_data_dir = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", dir.path());
        // A codex session that lists fine (valid session_meta line) but
        // fails to parse during sync (a broken second line) puts a failure
        // in the codex source's sync report.
        let codex_home = tempfile::tempdir().expect("create temporary CODEX_HOME");
        let sessions = codex_home.path().join("sessions");
        std::fs::create_dir_all(&sessions).expect("create CODEX_HOME sessions directory");
        std::fs::write(
            sessions.join("rollout-broken.jsonl"),
            concat!(
                r#"{"timestamp":"2026-04-27T00:00:00Z","type":"session_meta","payload":{"id":"abc"}}"#,
                "\n",
                "{broken json\n",
            ),
        )
        .expect("write broken Codex session fixture");
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        std::env::set_var("CODEX_HOME", codex_home.path());

        let report = sync_all_with_conn(&schema::open().expect("open the test archive"), false)
            .expect("sync never hard-fails on a broken source");

        let conn = schema::open().expect("reopen the test archive");
        let codex_failed = report.sources.iter().any(|source| {
            source.source == "codex" && (source.error.is_some() || !source.failures.is_empty())
        });
        assert!(codex_failed, "the broken codex file fails its sync");
        let next = store::source_sync_next(&conn, "codex")
            .expect("read codex sync state")
            .expect("a failed source still records its attempt");
        assert!(
            next.parse::<chrono::DateTime<chrono::Utc>>().is_ok(),
            "backoff timestamp is RFC3339"
        );

        match previous_codex_home {
            Some(value) => std::env::set_var("CODEX_HOME", value),
            None => std::env::remove_var("CODEX_HOME"),
        }
        match previous_data_dir {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn sync_stamps_an_empty_source_set() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().expect("create temporary data directory");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = schema::open().expect("open the test archive");
        let report = sync_sources(&conn, false, &[], true, 15).expect("sync an empty source set");
        assert_eq!(report.sources.len(), 1);
        assert!(
            store::source_sync_next(&conn, TERMINAL_NAMESPACE)
                .expect("read terminal sync state")
                .is_some(),
            "sync records per-source freshness"
        );
        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    /// The gate must fail open: while a pass holds it, concurrent readers get
    /// an empty skip list and read the archive as-is instead of queuing.
    #[test]
    fn ensure_fresh_fails_open_while_a_pass_is_running() {
        let _guard = crate::test_env_lock();
        let held = SYNC_GATE.try_lock().expect("gate free in test");
        let dir = tempfile::tempdir().expect("create temporary data directory");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = schema::open().expect("open the test archive");
        let skipped = ensure_fresh_with_conn(&conn).expect("fail-open read succeeds");
        assert!(skipped.is_empty(), "blocked reader reads as-is");
        drop(held);
        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn sync_file_lock_is_exclusive_across_handles() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().expect("create temporary data directory");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", dir.path());
        let first = acquire_sync_file_lock(false)
            .expect("acquire first lock")
            .expect("first lock handle");
        assert!(
            acquire_sync_file_lock(false)
                .expect("try second lock")
                .is_none(),
            "a second handle must not acquire the same pass"
        );
        drop(first);
        let again = acquire_sync_file_lock(false)
            .expect("reacquire lock")
            .expect("lock is released with the handle");
        drop(again);
        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn sync_session_derives_id_from_canonical_records() {
        use crate::record::WorkSessionRef;
        let file = tempfile::NamedTempFile::new().expect("create temporary session file");
        let record = WorkRecord {
            schema_version: crate::record::RECORD_SCHEMA_VERSION,
            work_ref: crate::record::WorkRef::agent(
                crate::agents::AgentProvider::parse("codex").unwrap(),
                "canonical-id",
                1,
            )
            .to_string()
            .parse()
            .expect("parse canonical work ref"),
            session: WorkSessionRef {
                canonical_id: Some("canonical-id".into()),
                path: Some(file.path().display().to_string()),
                provider: Some(crate::agents::AgentProvider::Codex),
            },
            cwd: None,
            time: Default::default(),
            status: None,
            title: "turn".into(),
            parts: vec![],
        };
        // Records carry the canonical id even when the listing id differs.
        let derived = derive_session_id(&[record], Some("listing-id"))
            .expect("derive session id from canonical records");
        assert_eq!(derived, "canonical-id");
    }

    #[test]
    fn incremental_sync_retains_unchanged_sessions() {
        let _env = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let dir = tempfile::tempdir().expect("create temporary test directory");
        let codex_home = dir.path().join("codex");
        let sessions = codex_home.join("sessions");
        std::fs::create_dir_all(&sessions).expect("create CODEX_HOME sessions directory");
        for id in ["keep-a", "keep-b"] {
            std::fs::write(
                sessions.join(format!("rollout-{id}.jsonl")),
                format!(
                    "{{\"timestamp\":\"2026-11-07T00:00:00Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\"}}}}\n\
                     {{\"timestamp\":\"2026-11-07T00:00:01Z\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":[{{\"text\":\"hello {id}\"}}]}}}}\n"
                ),
            )
            .expect("write codex session fixture");
        }
        std::env::set_var("CODEX_HOME", &codex_home);
        std::env::set_var("SIVTR_HOME", dir.path().join("sivtr"));

        let conn = schema::open().expect("open test archive");
        let first = sync_sources(&conn, false, &[AgentProvider::Codex], false, 15)
            .expect("first sync succeeds");
        assert_eq!(first.sources[0].counts.added, 2);
        assert_eq!(first.sources[0].counts.removed, 0);

        let second = sync_sources(&conn, false, &[AgentProvider::Codex], false, 15)
            .expect("second sync succeeds");
        assert_eq!(second.sources[0].counts.added, 0);
        assert_eq!(second.sources[0].counts.updated, 0);
        assert_eq!(second.sources[0].counts.unchanged, 2);
        assert_eq!(second.sources[0].counts.removed, 0);

        let archived = store::list_workspace_sessions(&conn, &["codex"], None, None)
            .expect("list archived codex sessions");
        assert_eq!(archived.len(), 2);
    }

    #[test]
    fn incremental_sync_removes_deleted_session_while_retaining_unchanged() {
        let _env = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let dir = tempfile::tempdir().expect("create temporary test directory");
        let codex_home = dir.path().join("codex");
        let sessions = codex_home.join("sessions");
        std::fs::create_dir_all(&sessions).expect("create CODEX_HOME sessions directory");
        let keep_path = sessions.join("rollout-keep.jsonl");
        let drop_path = sessions.join("rollout-drop.jsonl");
        for (id, path) in [("keep", &keep_path), ("drop", &drop_path)] {
            std::fs::write(
                path,
                format!(
                    "{{\"timestamp\":\"2026-11-07T00:00:00Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\"}}}}\n\
                     {{\"timestamp\":\"2026-11-07T00:00:01Z\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":[{{\"text\":\"hello {id}\"}}]}}}}\n"
                ),
            )
            .expect("write codex session fixture");
        }
        std::env::set_var("CODEX_HOME", &codex_home);
        std::env::set_var("SIVTR_HOME", dir.path().join("sivtr"));

        let conn = schema::open().expect("open test archive");
        let first = sync_sources(&conn, false, &[AgentProvider::Codex], false, 15)
            .expect("first sync succeeds");
        assert_eq!(first.sources[0].counts.added, 2);

        std::fs::remove_file(&drop_path).expect("remove deleted session fixture");
        let second = sync_sources(&conn, false, &[AgentProvider::Codex], false, 15)
            .expect("second sync succeeds");
        assert_eq!(second.sources[0].counts.unchanged, 1);
        assert_eq!(second.sources[0].counts.removed, 1);

        let archived = store::list_workspace_sessions(&conn, &["codex"], None, None)
            .expect("list archived codex sessions");
        assert_eq!(archived.len(), 1);
        assert_eq!(
            archived[0].source_path,
            keep_path.to_string_lossy().as_ref()
        );
    }

    #[test]
    fn acp_append_sync_advances_cursor_and_adds_only_new_records() {
        let _guard = crate::test_env_lock();
        let home = tempfile::tempdir().expect("create temp home");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());

        let session_dir = home.path().join("acp").join("sess-inc");
        std::fs::create_dir_all(&session_dir).expect("create acp session dir");
        std::fs::write(
            session_dir.join("summary.json"),
            r#"{"session_id":"sess-inc","title":"Incremental","cwd":"D:/repo"}"#,
        )
        .expect("write summary");
        let update = |kind: &str, text: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"sess-inc","update":{{"sessionUpdate":"{kind}","content":{{"type":"text","text":"{text}"}}}}}}}}"#
            )
        };
        let updates = session_dir.join("updates.jsonl");
        std::fs::write(
            &updates,
            format!(
                "{}\n{}\n",
                update("user_message_chunk", "first"),
                update("agent_message_chunk", "reply")
            ),
        )
        .expect("write initial updates");

        let conn = schema::open().expect("open test archive");
        let first =
            sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("first acp sync");
        assert_eq!(first.sources[0].counts.added, 1);
        let (row, session_id, first_count): (i64, String, i64) = conn
            .query_row(
                "SELECT id, session_id, record_count FROM sessions_native WHERE provider = 'acp'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("read acp session");
        assert_eq!(first_count, 1);
        let first_cursor = store::get_session_cursor(&conn, "acp", &session_id)
            .expect("read cursor")
            .expect("cursor exists");
        assert_eq!(
            first_cursor.0 as u64,
            std::fs::metadata(&updates).unwrap().len()
        );

        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .expect("open updates for append")
            .write_all(
                format!(
                    "{}\n{}\n",
                    update("user_message_chunk", "second"),
                    update("agent_message_chunk", "reply2")
                )
                .as_bytes(),
            )
            .expect("append updates");

        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("second acp sync");
        let (second_count, second_cursor): (i64, i64) = conn
            .query_row(
                "SELECT record_count, (SELECT cursor FROM session_cursors WHERE provider='acp' AND session_id=sessions_native.session_id)
                 FROM sessions_native WHERE provider = 'acp'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("read updated acp session");
        assert_eq!(second_count, 2);
        assert_eq!(
            second_cursor as u64,
            std::fs::metadata(&updates).unwrap().len()
        );
        assert!(second_cursor > first_cursor.0);

        let records = store::load_records_by_row(&conn, row, store::BlobMode::Full)
            .expect("load acp records");
        assert_eq!(records.len(), 2);
        let texts: String = records
            .iter()
            .flat_map(|record| record.parts.iter())
            .map(|part| part.text().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(texts.contains("first"));
        assert!(texts.contains("reply"));
        assert!(texts.contains("second"));
        assert!(texts.contains("reply2"));
        let full =
            crate::agents::profile::parse(&AgentProvider::Acp, &updates).expect("full acp decode");
        let full_records = crate::record::WorkRecord::chat_turns(AgentProvider::Acp, &full);
        assert_eq!(full_records.len(), 2);
        assert_eq!(records.len(), full_records.len());
        for (archived, fresh) in records.iter().zip(full_records.iter()) {
            assert_eq!(archived.work_ref, fresh.work_ref);
            assert_eq!(archived.parts, fresh.parts);
        }

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    fn acp_update(kind: &str, text: &str) -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"sess-mid","update":{{"sessionUpdate":"{kind}","content":{{"type":"text","text":"{text}"}}}}}}}}"#
        )
    }

    fn acp_fixture(home: &Path) -> PathBuf {
        let session_dir = home.join("acp").join("sess-mid");
        std::fs::create_dir_all(&session_dir).expect("create acp session dir");
        std::fs::write(
            session_dir.join("summary.json"),
            r#"{"session_id":"sess-mid","title":"Mid turn","cwd":"D:/repo"}"#,
        )
        .expect("write summary");
        let updates = session_dir.join("updates.jsonl");
        std::fs::write(
            &updates,
            format!("{}\n", acp_update("user_message_chunk", "first")),
        )
        .expect("write user-only update");
        updates
    }

    #[test]
    fn acp_mid_turn_sync_keeps_partial_events_for_the_next_pass() {
        let _guard = crate::test_env_lock();
        let home = tempfile::tempdir().expect("create temp home");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());
        let updates = acp_fixture(home.path());
        let conn = schema::open().expect("open test archive");

        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("user-only sync");
        let sessions: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(sessions, 0, "a user-only tail has no complete turn yet");
        assert_eq!(
            store::get_session_cursor(&conn, "acp", "sess-mid").unwrap(),
            None
        );

        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .unwrap()
            .write_all(format!("{}\n", acp_update("agent_message_chunk", "reply")).as_bytes())
            .unwrap();
        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("completed-turn sync");

        let records: Vec<crate::record::WorkRecord> = conn
            .query_row(
                "SELECT id FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .map(|row: i64| store::load_records_by_row(&conn, row, store::BlobMode::Full).unwrap())
            .unwrap();
        assert_eq!(records.len(), 1);
        assert!(records[0]
            .input_text()
            .as_deref()
            .unwrap_or("")
            .contains("first"));
        assert!(records[0]
            .output_text()
            .as_deref()
            .unwrap_or("")
            .contains("reply"));
        let cursor = store::get_session_cursor(&conn, "acp", "sess-mid")
            .unwrap()
            .expect("cursor after complete turn");
        assert_eq!(cursor.0 as u64, std::fs::metadata(&updates).unwrap().len());

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn acp_turn_marker_does_not_advance_the_cursor_over_a_pending_turn() {
        let _guard = crate::test_env_lock();
        let home = tempfile::tempdir().expect("create temp home");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());
        let updates = acp_fixture(home.path());
        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .unwrap()
            .write_all(
                format!(
                    "{}\n{}\n",
                    acp_update("agent_message_chunk", "reply"),
                    acp_update("turn_completed", "")
                )
                .as_bytes(),
            )
            .unwrap();
        let conn = schema::open().expect("open test archive");
        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("first complete sync");
        let first_cursor = store::get_session_cursor(&conn, "acp", "sess-mid")
            .unwrap()
            .expect("cursor");
        assert!(first_cursor.0 > 0);
        assert!(
            (first_cursor.0 as u64) < std::fs::metadata(&updates).unwrap().len(),
            "the trailing turn marker stays pending"
        );

        // A bare turn marker adds no record; the cursor must stay put.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .unwrap()
            .write_all(format!("{}\n", acp_update("turn_completed", "")).as_bytes())
            .unwrap();
        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("marker-only sync");
        let marker_cursor = store::get_session_cursor(&conn, "acp", "sess-mid")
            .unwrap()
            .expect("cursor");
        assert_eq!(marker_cursor.0, first_cursor.0);
        let count: i64 = conn
            .query_row(
                "SELECT record_count FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);

        // The pending marker is re-read together with the next turn.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .unwrap()
            .write_all(
                format!(
                    "{}\n{}\n",
                    acp_update("user_message_chunk", "second"),
                    acp_update("agent_message_chunk", "reply2")
                )
                .as_bytes(),
            )
            .unwrap();
        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("next turn sync");
        let count: i64 = conn
            .query_row(
                "SELECT record_count FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        let end_cursor = store::get_session_cursor(&conn, "acp", "sess-mid")
            .unwrap()
            .expect("cursor");
        assert_eq!(
            end_cursor.0 as u64,
            std::fs::metadata(&updates).unwrap().len()
        );

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    /// Losing the whole ACP store must not reconcile the archive down to
    /// nothing: the store may be on a volume that is temporarily unavailable.
    #[test]
    fn acp_missing_store_keeps_archived_sessions() {
        let _guard = crate::test_env_lock();
        let home = tempfile::tempdir().expect("create temp home");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());
        let updates = acp_fixture(home.path());
        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .expect("open updates for append")
            .write_all(format!("{}\n", acp_update("agent_message_chunk", "reply")).as_bytes())
            .expect("append assistant update");
        let conn = schema::open().expect("open test archive");
        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("first acp sync");
        let before: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(before, 1);

        std::fs::remove_dir_all(home.path().join("acp")).expect("remove acp store root");
        let report = sync_sources(&conn, false, &[AgentProvider::Acp], false, 15)
            .expect("sync with a missing store");
        assert_eq!(report.sources[0].counts.removed, 0);
        let after: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(after, before);

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn acp_full_rebuild_without_a_complete_turn_preserves_records() {
        let _guard = crate::test_env_lock();
        let home = tempfile::tempdir().expect("create temp home");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());
        let updates = acp_fixture(home.path());
        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .expect("open updates for append")
            .write_all(format!("{}\n", acp_update("agent_message_chunk", "reply")).as_bytes())
            .expect("append assistant update");
        let conn = schema::open().expect("open test archive");
        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("initial acp sync");

        std::fs::write(&updates, "").expect("empty the transcript");
        let report = sync_sources(&conn, true, &[AgentProvider::Acp], false, 15)
            .expect("full rebuild with an empty transcript");
        assert_eq!(report.sources[0].counts.unchanged, 1);
        let count: i64 = conn
            .query_row(
                "SELECT record_count FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .expect("read record count");
        assert_eq!(count, 1, "an empty rebuild keeps the archived records");
        let records: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM records WHERE session_row = (SELECT id FROM sessions_native WHERE provider='acp')",
                [],
                |row| row.get(0),
            )
            .expect("read archived records");
        assert_eq!(records, 1);

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn acp_existing_empty_store_root_keeps_sessions_until_manual_prune() {
        let _guard = crate::test_env_lock();
        let home = tempfile::tempdir().expect("create temp home");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());
        let updates = acp_fixture(home.path());
        std::fs::OpenOptions::new()
            .append(true)
            .open(&updates)
            .expect("open updates for append")
            .write_all(format!("{}\n", acp_update("agent_message_chunk", "reply")).as_bytes())
            .expect("append assistant update");
        let conn = schema::open().expect("open test archive");
        sync_sources(&conn, false, &[AgentProvider::Acp], false, 15).expect("initial acp sync");

        let session = updates.parent().expect("session directory").to_path_buf();
        std::fs::remove_dir_all(&session).expect("remove the last session");
        assert!(home.path().join("acp").is_dir(), "store root still exists");
        let report = sync_sources(&conn, false, &[AgentProvider::Acp], false, 15)
            .expect("sync with an empty store root");
        assert_eq!(
            report.sources[0].counts.removed, 0,
            "an empty scan must not delete archived sessions"
        );
        let remaining: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions_native WHERE provider='acp'",
                [],
                |row| row.get(0),
            )
            .expect("count archived sessions");
        assert_eq!(remaining, 1);

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }
}
