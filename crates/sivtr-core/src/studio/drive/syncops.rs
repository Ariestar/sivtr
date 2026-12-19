//! Policy-aware cloud operations: status, push, pull, retention, offload,
//! restore, and garbage collection.
//!
//! Every per-session decision comes from [`policy::effective`]. Upload,
//! auto-sync, attachment stripping, and local eviction therefore obey one
//! rule set instead of drifting between commands. Push and pull delegate to
//! the real catalog implementation; retention and offload only remove a local
//! row after the remote copy verifies, so unsynced local content is never
//! discarded.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::archive::store::{self, SessionRow};
use crate::cloud::{self, Catalog, GcReport, SessionEntry, SyncPullReport, SyncPushReport};
use crate::record::global_session_id_for;
use crate::studio::replica::{self, ReplicaEnv};

use super::policy::{self, AccountPolicy, EffectivePolicy, Target};
use super::DriveEnv;

/// Which sessions an explicit push or pull touches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PushMode {
    /// Only sessions whose policy enables automatic sync.
    #[default]
    Auto,
    /// Every session that may upload, including auto-sync-off sessions.
    All,
}

/// Cloud catalog summary for status.
#[derive(Debug, Clone, Serialize)]
pub struct CloudStatus {
    pub configured: bool,
    pub remote: Option<String>,
    pub generation: Option<u64>,
    pub created_at: Option<String>,
    pub device_id: Option<String>,
}

/// One session's drive state.
#[derive(Debug, Clone, Serialize)]
pub struct SessionStatus {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub local: bool,
    pub offloaded: bool,
    pub remote: bool,
    /// `synced`, `local_changes`, `local_only`, `not_uploaded`,
    /// `remote_only`, `offloaded`, `missing_remote`, or `unknown`.
    pub state: &'static str,
    pub policy: EffectivePolicy,
    pub stored_revision: Option<u64>,
    pub head: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct StatusCounts {
    pub total: usize,
    pub synced: usize,
    pub local_only: usize,
    pub local_changes: usize,
    pub not_uploaded: usize,
    pub remote_only: usize,
    pub offloaded: usize,
    pub missing_remote: usize,
    pub unknown: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusReport {
    pub cloud: CloudStatus,
    pub sessions: Vec<SessionStatus>,
    pub counts: StatusCounts,
}

/// A local row the selected operation intentionally left alone.
#[derive(Debug, Clone, Serialize)]
pub struct SkippedSession {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub reason: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct PushView {
    pub mode: PushMode,
    pub push: SyncPushReport,
    pub skipped: Vec<SkippedSession>,
    pub versions_published: usize,
    pub versions_reused: usize,
    pub version_errors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_sync: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PullView {
    pub mode: PushMode,
    pub pull: SyncPullReport,
    pub requested: Vec<String>,
    pub restored_offloaded: Vec<String>,
    pub heads_updated: usize,
    pub skipped: Vec<SkippedSession>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_sync: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetentionCandidate {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub age_days: u32,
    pub retention_days: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RetentionView {
    pub apply: bool,
    pub candidates: usize,
    pub offloaded: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub sessions: Vec<RetentionCandidate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OffloadView {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub already_offloaded: bool,
    pub tombstone: store::OffloadedSession,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreView {
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub head: Option<String>,
    pub report: SyncPullReport,
}

fn account_policy(env: &DriveEnv<'_>) -> AccountPolicy {
    AccountPolicy {
        attachments: env.account_attachments,
    }
}

fn replica_env<'a>(env: &'a DriveEnv<'_>) -> ReplicaEnv<'a> {
    ReplicaEnv {
        backend: env.backend,
        key: env.key,
        device_id: env.device_id.clone(),
        remote: env.remote.clone(),
        include_attachments: env.account_attachments == super::policy::Attachments::Include,
    }
}
fn catalog_entry<'a>(
    catalog: &'a Catalog,
    provider: &str,
    session_id: &str,
) -> Option<&'a SessionEntry> {
    catalog
        .sessions
        .iter()
        .find(|entry| entry.provider == provider && entry.session_id == session_id)
}

fn local_hash(
    conn: &Connection,
    cache: &store::CloudHashMap,
    row: &SessionRow,
    include_attachments: bool,
) -> Result<String> {
    match store::cached_cloud_hash(cache, row, include_attachments) {
        Some(hash) => Ok(hash.to_string()),
        None => cloud::session_hash_for_row(conn, row, include_attachments),
    }
}

/// Confirm a local row was actually materialized from one of the candidate
/// catalog entries and return the content hash it matches.
fn verified_materialized_hash(
    conn: &Connection,
    cache: &store::CloudHashMap,
    row: &SessionRow,
    entries: &[&SessionEntry],
) -> Result<Option<String>> {
    for entry in entries {
        if entry.provider != row.provider || entry.session_id != row.session_id {
            continue;
        }
        let include_attachments = !entry.attachments.is_empty();
        if local_hash(conn, cache, row, include_attachments)? == entry.content_hash {
            return Ok(Some(entry.content_hash.clone()));
        }
    }
    Ok(None)
}

fn age_days(row: &SessionRow) -> Result<Option<u32>> {
    let Some(timestamp) = row.ended_at.as_deref().or(row.started_at.as_deref()) else {
        return Ok(None);
    };
    let parsed = chrono::DateTime::parse_from_rfc3339(timestamp)
        .with_context(|| format!("session timestamp `{timestamp}` is not RFC 3339"))?;
    let age = chrono::Utc::now().signed_duration_since(parsed.with_timezone(&chrono::Utc));
    Ok(Some(
        u32::try_from(age.num_days().max(0)).unwrap_or(u32::MAX),
    ))
}

fn has_remote_attachments(catalog: &Catalog, provider: &str, session_id: &str) -> bool {
    catalog_entry(catalog, provider, session_id).is_some_and(|entry| !entry.attachments.is_empty())
}

/// Every local session that may be uploaded, with its effective policy.
///
/// Rows and overrides are read in one immediate transaction so a branch that
/// commits during selection cannot appear with its LocalOnly reservation
/// missing from the policy snapshot.
fn local_policies(
    conn: &Connection,
    account: AccountPolicy,
) -> Result<Vec<(SessionRow, EffectivePolicy)>> {
    policy::ensure_schema(conn)?;
    let transaction =
        rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
            .context("lock archive for drive push selection")?;
    let rows = store::list_session_rows(&transaction, None, None, None)?;
    let snapshot = policy::PolicySnapshot::load_for_rows(&transaction, account, &rows)?;
    let policies = rows
        .into_iter()
        .map(|row| {
            let effective = snapshot.resolve(&row.global_id);
            (row, effective)
        })
        .collect();
    transaction
        .commit()
        .context("release drive push selection snapshot")?;
    Ok(policies)
}

/// Resolve a reference even when the session exists only in the cloud catalog.
pub fn resolve_for_remote(
    conn: &Connection,
    env: &DriveEnv<'_>,
    reference: &str,
) -> Result<Target> {
    let local_error = match policy::resolve(conn, reference) {
        Ok(target) => return Ok(target),
        Err(error) => error,
    };
    let catalog = cloud::read_catalog(env.backend, &env.key)?;
    if let Some((provider, session_id)) = reference.split_once('/') {
        let canonical_id = global_session_id_for(provider, session_id);
        ensure!(
            catalog_entry(&catalog, provider, session_id).is_some(),
            "session `{reference}` is neither local nor in the cloud catalog ({local_error:#})"
        );
        return Ok(Target {
            canonical_id,
            provider: provider.to_string(),
            session_id: session_id.to_string(),
            local: false,
            offloaded: false,
        });
    }
    for entry in &catalog.sessions {
        if global_session_id_for(&entry.provider, &entry.session_id) == reference {
            return Ok(Target {
                canonical_id: reference.to_string(),
                provider: entry.provider.clone(),
                session_id: entry.session_id.clone(),
                local: false,
                offloaded: false,
            });
        }
    }
    bail!("session `{reference}` is neither local nor in the cloud catalog ({local_error:#})")
}

/// Read local, offloaded, policy-only, and remote-only sessions.
pub fn status(
    conn: &Connection,
    env: Option<&DriveEnv<'_>>,
    account: AccountPolicy,
    filter: Option<&Target>,
) -> Result<StatusReport> {
    policy::ensure_schema(conn)?;
    let catalog = match env {
        Some(env) => Some(cloud::read_catalog(env.backend, &env.key)?),
        None => None,
    };

    struct Builder {
        canonical_id: String,
        provider: String,
        session_id: String,
        row: Option<SessionRow>,
        offloaded: bool,
        remote_hash: Option<String>,
        stored_revision: Option<u64>,
    }

    let mut builders: BTreeMap<String, Builder> = BTreeMap::new();
    let rows = store::list_session_rows(conn, None, None, None)?;
    let snapshot = policy::PolicySnapshot::load_for_rows(conn, account, &rows)?;
    for row in rows {
        builders.insert(
            row.global_id.clone(),
            Builder {
                canonical_id: row.global_id.clone(),
                provider: row.provider.clone(),
                session_id: row.session_id.clone(),
                row: Some(row),
                offloaded: false,
                remote_hash: None,
                stored_revision: None,
            },
        );
    }
    for item in store::list_offloaded(conn)? {
        let canonical_id = global_session_id_for(&item.provider, &item.session_id);
        builders
            .entry(canonical_id.clone())
            .and_modify(|builder| builder.offloaded = true)
            .or_insert(Builder {
                canonical_id,
                provider: item.provider,
                session_id: item.session_id,
                row: None,
                offloaded: true,
                remote_hash: None,
                stored_revision: None,
            });
    }
    let stored_policies = policy::load_all_stored(conn)?;
    for stored in &stored_policies {
        builders
            .entry(stored.canonical_id.clone())
            .and_modify(|builder| builder.stored_revision = Some(stored.revision))
            .or_insert(Builder {
                canonical_id: stored.canonical_id.clone(),
                provider: stored.provider.clone(),
                session_id: stored.session_id.clone(),
                row: None,
                offloaded: false,
                remote_hash: None,
                stored_revision: Some(stored.revision),
            });
    }
    if let Some(catalog) = &catalog {
        for entry in &catalog.sessions {
            let canonical_id = global_session_id_for(&entry.provider, &entry.session_id);
            builders
                .entry(canonical_id.clone())
                .and_modify(|builder| builder.remote_hash = Some(entry.content_hash.clone()))
                .or_insert(Builder {
                    canonical_id,
                    provider: entry.provider.clone(),
                    session_id: entry.session_id.clone(),
                    row: None,
                    offloaded: false,
                    remote_hash: Some(entry.content_hash.clone()),
                    stored_revision: None,
                });
        }
    }

    if let Some(filter) = filter {
        builders
            .entry(filter.canonical_id.clone())
            .or_insert(Builder {
                canonical_id: filter.canonical_id.clone(),
                provider: filter.provider.clone(),
                session_id: filter.session_id.clone(),
                row: None,
                offloaded: filter.offloaded,
                remote_hash: None,
                stored_revision: None,
            });
    }

    let cache = store::cloud_hash_map(conn)?;
    let mut sessions = Vec::new();
    let mut counts = StatusCounts::default();
    for builder in builders.into_values() {
        if let Some(filter) = filter {
            if builder.canonical_id != filter.canonical_id {
                continue;
            }
        }
        let effective = snapshot.resolve(&builder.canonical_id);
        let stored_revision = builder.stored_revision;
        let head = policy::head(conn, &builder.canonical_id)?.map(|(hash, _)| hash);
        let state = match (&builder.row, builder.offloaded, &builder.remote_hash) {
            (Some(_), _, Some(_)) if !effective.may_upload() => "local_only",
            (Some(row), _, Some(remote_hash)) => {
                let hash = local_hash(conn, &cache, row, effective.include_attachments())?;
                if hash == *remote_hash {
                    "synced"
                } else {
                    "local_changes"
                }
            }
            (Some(_), _, None) if !effective.may_upload() => "local_only",
            (Some(_), _, None) => "not_uploaded",
            (None, true, Some(_)) => "offloaded",
            (None, true, None) => "missing_remote",
            (None, false, Some(_)) => "remote_only",
            (None, false, None) => "unknown",
        };
        match state {
            "synced" => counts.synced += 1,
            "local_only" => counts.local_only += 1,
            "local_changes" => counts.local_changes += 1,
            "not_uploaded" => counts.not_uploaded += 1,
            "remote_only" => counts.remote_only += 1,
            "offloaded" => counts.offloaded += 1,
            "missing_remote" => counts.missing_remote += 1,
            _ => counts.unknown += 1,
        }
        counts.total += 1;
        sessions.push(SessionStatus {
            canonical_id: builder.canonical_id,
            provider: builder.provider,
            session_id: builder.session_id,
            local: builder.row.is_some(),
            offloaded: builder.offloaded,
            remote: builder.remote_hash.is_some(),
            state,
            policy: effective,
            stored_revision,
            head,
        });
    }
    sessions.sort_by(|left, right| {
        left.provider
            .cmp(&right.provider)
            .then_with(|| left.session_id.cmp(&right.session_id))
            .then_with(|| left.canonical_id.cmp(&right.canonical_id))
    });

    let cloud = match (env, &catalog) {
        (Some(env), Some(catalog)) => CloudStatus {
            configured: true,
            remote: Some(env.remote.clone()),
            generation: Some(catalog.generation),
            created_at: (!catalog.created_at.is_empty()).then(|| catalog.created_at.clone()),
            device_id: (!catalog.device_id.is_empty()).then(|| catalog.device_id.clone()),
        },
        _ => CloudStatus {
            configured: false,
            remote: None,
            generation: None,
            created_at: None,
            device_id: None,
        },
    };

    Ok(StatusReport {
        cloud,
        sessions,
        counts,
    })
}

/// Push the sessions selected by policy and publish versions for them.
pub fn push(conn: &Connection, env: &DriveEnv<'_>, mode: PushMode) -> Result<PushView> {
    policy::ensure_schema(conn)?;
    let account = account_policy(env);
    let policies = local_policies(conn, account)?;
    let include_flags: HashMap<(String, String), bool> = policies
        .iter()
        .map(|(row, effective)| {
            let selected = effective.may_upload()
                && (mode == PushMode::All || effective.auto_sync)
                && !env
                    .excluded_sessions
                    .contains(&(row.provider.clone(), row.session_id.clone()));
            ((row.provider.clone(), row.session_id.clone()), selected)
        })
        .collect();
    let attachment_flags: HashMap<(String, String), bool> = policies
        .iter()
        .map(|(row, effective)| {
            (
                (row.provider.clone(), row.session_id.clone()),
                effective.include_attachments(),
            )
        })
        .collect();

    let (lock, _catalog) = cloud::acquire_library_write_lock(env.backend, &env.key, None)?;
    let push = cloud::sync_push_selected_with_locked(
        conn,
        env.backend,
        &env.key,
        &env.device_id,
        |row| {
            include_flags
                .get(&(row.provider.clone(), row.session_id.clone()))
                .copied()
                .unwrap_or(false)
        },
        |row| {
            attachment_flags
                .get(&(row.provider.clone(), row.session_id.clone()))
                .copied()
                .unwrap_or(false)
        },
        true,
        &lock,
    )?;

    let catalog = cloud::read_catalog(env.backend, &env.key)?;
    let tombstones: BTreeSet<(String, String)> = catalog
        .tombstones
        .iter()
        .map(|tombstone| (tombstone.provider.clone(), tombstone.session_id.clone()))
        .collect();
    let mut skipped = Vec::new();
    let mut versions_published = 0usize;
    let mut versions_reused = 0usize;
    let mut version_errors = Vec::new();
    let cache = store::cloud_hash_map(conn)?;
    for (row, effective) in &policies {
        let map_key = (row.provider.clone(), row.session_id.clone());
        let reason = if tombstones.contains(&map_key) && effective.may_upload() {
            Some("deleted in cloud")
        } else if !effective.may_upload() {
            Some("local-only")
        } else if mode == PushMode::Auto && !effective.auto_sync {
            Some("auto-sync off")
        } else if env.excluded_sessions.contains(&map_key) {
            Some("attached share")
        } else {
            None
        };
        if let Some(reason) = reason {
            skipped.push(SkippedSession {
                canonical_id: row.global_id.clone(),
                provider: row.provider.clone(),
                session_id: row.session_id.clone(),
                reason,
            });
            continue;
        }
        let Some(entry) = catalog_entry(&catalog, &row.provider, &row.session_id) else {
            continue;
        };
        let hash = local_hash(conn, &cache, row, effective.include_attachments())?;
        if hash != entry.content_hash {
            skipped.push(SkippedSession {
                canonical_id: row.global_id.clone(),
                provider: row.provider.clone(),
                session_id: row.session_id.clone(),
                reason: "unpublished local difference",
            });
            continue;
        }
        policy::set_head(conn, &row.global_id, &entry.content_hash)?;
        if !effective.versioning {
            continue;
        }
        match cloud::publish_version_locked(
            env.backend,
            &env.key,
            &env.device_id,
            &row.global_id,
            catalog.generation,
            entry,
            &lock,
        ) {
            Ok((_, written)) => {
                if written {
                    versions_published += 1;
                } else {
                    versions_reused += 1;
                }
            }
            Err(error) => {
                version_errors.push(format!("{}/{}: {error:#}", row.provider, row.session_id))
            }
        }
    }

    drop(lock);
    let org_sync = replica::org_auto_sync(conn, &replica_env(env))
        .context("organization sync failed after the cloud push")?;
    Ok(PushView {
        mode,
        push,
        skipped,
        versions_published,
        versions_reused,
        version_errors,
        org_sync,
    })
}

/// Pull selected sessions, respecting local-only and auto-sync decisions.
pub fn pull(
    conn: &Connection,
    env: &DriveEnv<'_>,
    mode: PushMode,
    sessions: Option<&[String]>,
) -> Result<PullView> {
    policy::ensure_schema(conn)?;
    let account = account_policy(env);
    let catalog = cloud::read_catalog(env.backend, &env.key)?;
    ensure!(
        catalog.generation > 0,
        "no cloud catalog exists at this remote"
    );
    let offloaded = store::offloaded_keys(conn, None)?;
    let ignored = store::ignored_keys(conn)?;
    let snapshot = policy::PolicySnapshot::load(conn, account)?;
    let mut selected = BTreeSet::new();
    let mut requested = Vec::new();
    let mut skipped = Vec::new();
    let mut restore_offloaded = BTreeMap::new();

    match sessions {
        Some(references) => {
            for reference in references {
                let target = resolve_for_remote(conn, env, reference)?;
                let effective = snapshot.resolve(&target.canonical_id);
                ensure!(
                    effective.may_upload(),
                    "session `{}` is local-only and cannot be pulled",
                    target.canonical_id
                );
                catalog_entry(&catalog, &target.provider, &target.session_id).with_context(
                    || {
                        format!(
                            "session `{}` is not in the cloud catalog",
                            target.canonical_id
                        )
                    },
                )?;
                selected.insert((target.provider.clone(), target.session_id.clone()));
                requested.push(target.canonical_id.clone());
                if target.offloaded
                    || offloaded.contains(&(target.provider.clone(), target.session_id.clone()))
                {
                    restore_offloaded.insert(
                        (target.provider.clone(), target.session_id.clone()),
                        target.canonical_id.clone(),
                    );
                }
            }
        }
        None => {
            for entry in &catalog.sessions {
                let canonical_id = global_session_id_for(&entry.provider, &entry.session_id);
                let effective = snapshot.resolve(&canonical_id);
                let map_key = (entry.provider.clone(), entry.session_id.clone());
                let reason = if !effective.may_upload() {
                    Some("local-only")
                } else if mode == PushMode::Auto && !effective.auto_sync {
                    Some("auto-sync off")
                } else if offloaded.contains(&map_key) {
                    Some("offloaded")
                } else if ignored.contains(&map_key) {
                    Some("forgotten locally")
                } else {
                    None
                };
                if let Some(reason) = reason {
                    skipped.push(SkippedSession {
                        canonical_id,
                        provider: entry.provider.clone(),
                        session_id: entry.session_id.clone(),
                        reason,
                    });
                    continue;
                }
                selected.insert(map_key);
                requested.push(canonical_id);
            }
        }
    }

    let pull = cloud::sync_pull_selected(conn, env.backend, &env.key, &selected)?;
    let conflicts: BTreeSet<(String, String)> = pull
        .conflict_details
        .iter()
        .map(|conflict| (conflict.provider.clone(), conflict.session_id.clone()))
        .collect();
    let mut heads_updated = 0usize;
    let mut restored_offloaded = Vec::new();
    let refreshed = cloud::read_catalog(env.backend, &env.key)?;
    let cache = store::cloud_hash_map(conn)?;
    for (provider, session_id) in &selected {
        let key = (provider.clone(), session_id.clone());
        if conflicts.contains(&key) {
            continue;
        }
        let Some(row) = store::session_row_by_key(conn, provider, session_id)? else {
            continue;
        };
        let candidates: Vec<&SessionEntry> = [
            catalog_entry(&catalog, provider, session_id),
            catalog_entry(&refreshed, provider, session_id),
        ]
        .into_iter()
        .flatten()
        .collect();
        let Some(hash) = verified_materialized_hash(conn, &cache, &row, &candidates)? else {
            continue;
        };
        policy::set_head(conn, &row.global_id, &hash)?;
        heads_updated += 1;
        if let Some(canonical_id) = restore_offloaded.get(&key) {
            store::clear_offloaded(conn, provider, session_id)?;
            restored_offloaded.push(canonical_id.clone());
        }
    }

    let org_sync = replica::org_auto_pull(conn, &replica_env(env))
        .context("organization sync failed after the cloud pull")?;
    Ok(PullView {
        mode,
        pull,
        requested,
        restored_offloaded,
        heads_updated,
        skipped,
        org_sync,
    })
}

/// Offload local rows selected by retention. With `apply == false` nothing is
/// modified; candidates and errors are reported for a dry run.
pub fn retention(
    conn: &Connection,
    env: &DriveEnv<'_>,
    days_override: Option<u32>,
    apply: bool,
) -> Result<RetentionView> {
    policy::ensure_schema(conn)?;
    let account = account_policy(env);
    let catalog = cloud::read_catalog(env.backend, &env.key)?;
    ensure!(
        catalog.generation > 0,
        "no cloud catalog exists at this remote"
    );
    let policies = local_policies(conn, account)?;
    let mut report = RetentionView {
        apply,
        ..RetentionView::default()
    };
    for (row, effective) in policies {
        let Some(retention_days) = effective.retention_days(days_override) else {
            report.skipped += 1;
            continue;
        };
        let has_local_attachments =
            crate::archive::session_log::session_has_attachments(conn, row.row_id)?;
        if !effective.may_offload(has_local_attachments) {
            report.skipped += 1;
            continue;
        }
        let age_days = match age_days(&row) {
            Ok(Some(age_days)) => age_days,
            Ok(None) => {
                report.skipped += 1;
                continue;
            }
            Err(error) => {
                report
                    .errors
                    .push(format!("{}/{}: {error:#}", row.provider, row.session_id));
                report.skipped += 1;
                continue;
            }
        };
        if age_days < retention_days {
            report.skipped += 1;
            continue;
        }
        if catalog_entry(&catalog, &row.provider, &row.session_id).is_none() {
            report.errors.push(format!(
                "{}/{}: session is not in the cloud catalog; refusing to offload",
                row.provider, row.session_id
            ));
            report.skipped += 1;
            continue;
        }
        if has_local_attachments {
            if !crate::archive::session_log::session_attachments_complete(conn, row.row_id)? {
                report.errors.push(format!(
                    "{}/{}: attachment references are missing stored payloads; refusing to offload",
                    row.provider, row.session_id
                ));
                report.skipped += 1;
                continue;
            }
            if !has_remote_attachments(&catalog, &row.provider, &row.session_id) {
                report.errors.push(format!(
                    "{}/{}: attachments are not in the cloud copy; refusing to offload",
                    row.provider, row.session_id
                ));
                report.skipped += 1;
                continue;
            }
        }
        report.candidates += 1;
        report.sessions.push(RetentionCandidate {
            canonical_id: row.global_id.clone(),
            provider: row.provider.clone(),
            session_id: row.session_id.clone(),
            age_days,
            retention_days,
        });
        if !apply {
            continue;
        }
        let verified = cloud::verify_remote_session(
            conn,
            env.backend,
            &env.key,
            &row.provider,
            &row.session_id,
        );
        if let Err(error) = verified {
            report
                .errors
                .push(format!("{}/{}: {error:#}", row.provider, row.session_id));
            continue;
        }
        store::mark_cloud_backed(
            conn,
            &[(
                row.provider.clone(),
                row.session_id.clone(),
                row.content_revision,
            )],
        )?;
        let result = store::offload_session(conn, &row.provider, &row.session_id);
        match result {
            Ok(_) => {
                report.offloaded += 1;
            }
            Err(error) => report
                .errors
                .push(format!("{}/{}: {error:#}", row.provider, row.session_id)),
        }
    }
    Ok(report)
}

fn require_offloadable(
    conn: &Connection,
    catalog: &Catalog,
    row: &SessionRow,
    effective: &EffectivePolicy,
) -> Result<()> {
    let has_local_attachments =
        crate::archive::session_log::session_has_attachments(conn, row.row_id)?;
    if let Some(reason) = effective.offload_block(has_local_attachments) {
        bail!("session `{}` {reason}", row.global_id);
    }
    ensure!(
        catalog_entry(catalog, &row.provider, &row.session_id).is_some(),
        "session `{}` is not in the cloud catalog; run a policy push first",
        row.global_id
    );
    if has_local_attachments {
        ensure!(
            crate::archive::session_log::session_attachments_complete(conn, row.row_id)?,
            "session `{}` has attachment references without stored payloads; refusing to offload",
            row.global_id
        );
        ensure!(
            has_remote_attachments(catalog, &row.provider, &row.session_id),
            "session `{}` has attachments that are not in the cloud copy; refusing to offload",
            row.global_id
        );
    }
    Ok(())
}

/// Offload one session after verifying the remote copy matches local content.
pub fn offload(conn: &Connection, env: &DriveEnv<'_>, target: &Target) -> Result<OffloadView> {
    policy::ensure_schema(conn)?;
    if let Some(existing) = store::offloaded_session(conn, &target.provider, &target.session_id)? {
        return Ok(OffloadView {
            canonical_id: target.canonical_id.clone(),
            provider: target.provider.clone(),
            session_id: target.session_id.clone(),
            already_offloaded: true,
            tombstone: existing,
        });
    }
    let row = store::session_row_by_key(conn, &target.provider, &target.session_id)?.with_context(
        || {
            format!(
                "session `{}` is not in the local archive",
                target.canonical_id
            )
        },
    )?;
    let catalog = cloud::read_catalog(env.backend, &env.key)?;
    let account = account_policy(env);
    let (_, effective) = policy::effective(conn, &row.global_id, account)?;
    require_offloadable(conn, &catalog, &row, &effective)?;
    cloud::verify_remote_session(conn, env.backend, &env.key, &row.provider, &row.session_id)?;
    store::mark_cloud_backed(
        conn,
        &[(
            row.provider.clone(),
            row.session_id.clone(),
            row.content_revision,
        )],
    )?;
    let tombstone = store::offload_session(conn, &row.provider, &row.session_id)?;
    Ok(OffloadView {
        canonical_id: target.canonical_id.clone(),
        provider: row.provider,
        session_id: row.session_id,
        already_offloaded: false,
        tombstone,
    })
}

/// Materialize one offloaded session from the cloud catalog.
pub fn restore(conn: &Connection, env: &DriveEnv<'_>, target: &Target) -> Result<RestoreView> {
    policy::ensure_schema(conn)?;
    ensure!(
        store::is_offloaded(conn, &target.provider, &target.session_id)?,
        "session `{}` is not offloaded",
        target.canonical_id
    );
    ensure!(
        store::session_row_by_key(conn, &target.provider, &target.session_id)?.is_none(),
        "session `{}` is already present locally",
        target.canonical_id
    );
    let catalog = cloud::read_catalog(env.backend, &env.key)?;
    let entry =
        catalog_entry(&catalog, &target.provider, &target.session_id).with_context(|| {
            format!(
                "session `{}` is not in the cloud catalog; it cannot be restored",
                target.canonical_id
            )
        })?;
    let report = cloud::sync_pull_session(
        conn,
        env.backend,
        &env.key,
        &target.provider,
        &target.session_id,
    )?;
    if !report.conflicts.is_empty() {
        bail!(
            "session `{}` was not restored: {}; offload tombstone kept",
            target.canonical_id,
            report.conflicts.join("; ")
        );
    }
    let row = store::session_row_by_key(conn, &target.provider, &target.session_id)?.with_context(
        || {
            format!(
                "session `{}` was not materialized from the cloud copy; offload tombstone kept",
                target.canonical_id
            )
        },
    )?;
    let refreshed = cloud::read_catalog(env.backend, &env.key)?;
    let mut candidates = vec![entry];
    if let Some(current) = catalog_entry(&refreshed, &target.provider, &target.session_id) {
        candidates.push(current);
    }
    let cache = store::cloud_hash_map(conn)?;
    let head = verified_materialized_hash(conn, &cache, &row, &candidates)?.with_context(|| {
        format!(
            "session `{}` was not materialized at the cloud head; offload tombstone kept",
            target.canonical_id
        )
    })?;
    store::clear_offloaded(conn, &target.provider, &target.session_id)?;
    policy::set_head(conn, &target.canonical_id, &head)?;
    Ok(RestoreView {
        canonical_id: target.canonical_id.clone(),
        provider: target.provider.clone(),
        session_id: target.session_id.clone(),
        head: Some(head),
        report,
    })
}

/// Garbage collect remote objects while protecting version history. With
/// `apply == false` the report is a dry run.
pub fn gc(env: &DriveEnv<'_>, grace_hours: u64, apply: bool) -> Result<GcReport> {
    cloud::garbage_collect(
        env.backend,
        &env.key,
        Duration::from_secs(grace_hours.saturating_mul(3600)),
        !apply,
    )
}
