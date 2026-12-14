//! Attempt rows: intent, lease, history, crash recovery, and comparison.
//!
//! Attempts live in `studio_runs`, created on demand so the module does not
//! change the shared archive schema. The table records what was asked for
//! (revision, selection, command, cwd, prompt), the lease, the archived child
//! session, and the failure text. It intentionally does not store model output
//! bodies: those live in the archived session.

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::session::SessionId;

use super::super::store;
use super::{resolve_source, AttachmentPolicy, RuntimeMode, SelectionItem};
use crate::studio::parse_request;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunStatus {
    Planned,
    Running,
    Completed,
    Failed,
}

impl RunStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// One attempt to insert before (or instead of) launching.
pub(crate) struct NewRun {
    pub run_id: String,
    pub session_id: String,
    pub retry_of: Option<String>,
    pub runtime: RuntimeMode,
    pub provider: String,
    pub model: Option<String>,
    pub status: RunStatus,
    pub cwd: String,
    pub command: Vec<String>,
    pub prompt: String,
    pub selection: Option<Vec<SelectionItem>>,
    pub budget_tokens: Option<u64>,
    pub attachments: AttachmentPolicy,
    pub allow_truncation: bool,
    pub source_revision: String,
    pub started_at: String,
    pub lease_until: Option<String>,
    pub holder: Option<String>,
    pub loss: Vec<String>,
}

/// A stored attempt, as returned by `runs` and `run_diff`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunRecord {
    pub run_id: String,
    pub session_id: String,
    pub retry_of: Option<String>,
    pub runtime: String,
    pub provider: String,
    pub model: Option<String>,
    pub status: String,
    pub cwd: String,
    pub command: Vec<String>,
    pub prompt: String,
    pub selection: Option<Vec<SelectionItem>>,
    pub budget_tokens: Option<u64>,
    pub attachments: AttachmentPolicy,
    pub allow_truncation: bool,
    pub source_revision: String,
    pub target_session_id: Option<String>,
    pub result_revision: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub lease_until: Option<String>,
    pub holder: Option<String>,
    pub error: Option<String>,
    pub loss: Vec<String>,
}

const RUN_COLUMNS: &str = "run_id, session_id, retry_of, runtime, provider, model, status, cwd, \
     command, prompt, selection, budget_tokens, attachments, allow_truncation, source_revision, \
     target_session_id, result_revision, started_at, ended_at, lease_until, holder, error, loss";

const RUN_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS studio.studio_runs (
    run_id            TEXT PRIMARY KEY,
    session_id        TEXT NOT NULL,
    retry_of          TEXT,
    runtime           TEXT NOT NULL,
    provider          TEXT NOT NULL,
    model             TEXT,
    status            TEXT NOT NULL,
    cwd               TEXT NOT NULL,
    command           TEXT NOT NULL DEFAULT '[]',
    prompt            TEXT NOT NULL DEFAULT '',
    selection         TEXT,
    budget_tokens     INTEGER,
    attachments       TEXT NOT NULL DEFAULT 'manifest',
    allow_truncation  INTEGER NOT NULL DEFAULT 0,
    source_revision   TEXT NOT NULL,
    target_session_id TEXT,
    result_revision   TEXT,
    started_at        TEXT NOT NULL,
    ended_at          TEXT,
    lease_until       TEXT,
    holder            TEXT,
    error             TEXT,
    loss              TEXT NOT NULL DEFAULT '[]',
    created_at        TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS studio.idx_studio_runs_session
    ON studio_runs(session_id, created_at DESC);
CREATE INDEX IF NOT EXISTS studio.idx_studio_runs_status
    ON studio_runs(status, lease_until);
";

pub(crate) fn ensure_schema(conn: &Connection) -> Result<()> {
    crate::studio::store::init(conn)?;
    conn.execute_batch(RUN_SCHEMA)
        .context("failed to initialize the studio run table")
}

/// Insert one attempt. A `running` row is rejected while another running row
/// holds a live lease for the same session unless multi-run is requested.
///
/// # Errors
///
/// Returns an error on a lease conflict or when the row cannot be written.
pub(crate) fn insert_run(conn: &Connection, run: &NewRun, multi_run: bool) -> Result<()> {
    ensure_schema(conn)?;
    let command =
        serde_json::to_string(&run.command).context("failed to encode the run command")?;
    let selection = run
        .selection
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .context("failed to encode the run selection")?;
    let loss = serde_json::to_string(&run.loss).context("failed to encode the run loss list")?;
    let budget = run
        .budget_tokens
        .map(i64::try_from)
        .transpose()
        .context("`budget_tokens` is too large")?;
    let status = run.status.as_str();
    let inserted = conn
        .execute(
            "INSERT INTO studio.studio_runs (
                 run_id, session_id, retry_of, runtime, provider, model, status, cwd, command,
                 prompt, selection, budget_tokens, attachments, allow_truncation,
                 source_revision, started_at, lease_until, holder, loss, created_at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                    ?16, ?17, ?18, ?19, ?16
             WHERE ?7 != 'running' OR ?20 = 1 OR NOT EXISTS (
                 SELECT 1 FROM studio.studio_runs
                  WHERE session_id = ?2 AND status = 'running'
                    AND lease_until IS NOT NULL AND lease_until > ?21
             )",
            params![
                run.run_id,
                run.session_id,
                run.retry_of,
                run.runtime.as_str(),
                run.provider,
                run.model,
                status,
                run.cwd,
                command,
                run.prompt,
                selection,
                budget,
                run.attachments.as_str(),
                if run.allow_truncation { 1_i64 } else { 0_i64 },
                run.source_revision,
                run.started_at,
                run.lease_until,
                run.holder,
                loss,
                if multi_run { 1_i64 } else { 0_i64 },
                run.started_at,
            ],
        )
        .context("failed to record the studio attempt")?;
    if inserted > 0 {
        return Ok(());
    }
    let conflict: Option<(String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT run_id, holder, lease_until FROM studio.studio_runs
              WHERE session_id = ?1 AND status = 'running'
                AND lease_until IS NOT NULL AND lease_until > ?2
              ORDER BY lease_until DESC LIMIT 1",
            params![run.session_id, run.started_at],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .context("failed to read the conflicting studio attempt")?;
    match conflict {
        Some((run_id, holder, lease_until)) => bail!(
            "session `{}` already has a running attempt `{run_id}` (holder: {}, lease until {}); wait for it to finish, use `concurrency: \"multi-run\"`, or let the lease expire",
            run.session_id,
            holder.unwrap_or_else(|| "unknown".to_string()),
            lease_until.unwrap_or_default()
        ),
        None => bail!("the studio attempt was not recorded"),
    }
}

pub(crate) fn mark_completed(
    conn: &Connection,
    run_id: &str,
    ended_at: &str,
    target_session_id: &str,
    result_revision: Option<&str>,
) -> Result<()> {
    let updated = conn
        .execute(
            "UPDATE studio.studio_runs
                SET status = ?2, ended_at = ?3, lease_until = NULL,
                    target_session_id = ?4, result_revision = ?5, error = NULL
              WHERE run_id = ?1",
            params![
                run_id,
                RunStatus::Completed.as_str(),
                ended_at,
                target_session_id,
                result_revision,
            ],
        )
        .context("failed to complete the studio attempt")?;
    if updated != 1 {
        bail!("attempt `{run_id}` is not recorded");
    }
    Ok(())
}

pub(crate) fn mark_failed(
    conn: &Connection,
    run_id: &str,
    ended_at: &str,
    error: &str,
) -> Result<()> {
    let updated = conn
        .execute(
            "UPDATE studio.studio_runs
                SET status = ?2, ended_at = ?3, lease_until = NULL, error = ?4
              WHERE run_id = ?1",
            params![run_id, RunStatus::Failed.as_str(), ended_at, error],
        )
        .context("failed to record the studio attempt failure")?;
    if updated != 1 {
        bail!("attempt `{run_id}` is not recorded");
    }
    Ok(())
}

/// Mark running attempts whose lease has expired as failed. `session`
/// narrows recovery to one session; `None` recovers every expired attempt.
///
/// This is optimistic crash recovery: a live process that finishes later
/// overwrites the recovered state with its real outcome.
///
/// # Errors
///
/// Returns an error when the recovery update fails.
pub(crate) fn recover_expired(
    conn: &Connection,
    now: &str,
    session: Option<&str>,
) -> Result<usize> {
    ensure_schema(conn)?;
    conn.execute(
        "UPDATE studio.studio_runs
            SET status = 'failed', ended_at = ?1, lease_until = NULL,
                error = COALESCE(error, 'lease expired before an outcome was recorded (process crashed or timed out)')
          WHERE status = 'running' AND lease_until IS NOT NULL AND lease_until <= ?1
            AND (?2 IS NULL OR session_id = ?2)",
        params![now, session],
    )
    .context("failed to recover expired studio attempts")
}

pub(crate) fn load_run(conn: &Connection, run_id: &str) -> Result<Option<RunRecord>> {
    ensure_schema(conn)?;
    let sql = format!("SELECT {RUN_COLUMNS} FROM studio.studio_runs WHERE run_id = ?1");
    conn.query_row(&sql, [run_id], row_to_run)
        .optional()
        .context("failed to read the studio attempt")
}

fn list_runs(conn: &Connection, session: &str, limit: u32) -> Result<Vec<RunRecord>> {
    let sql = format!(
        "SELECT {RUN_COLUMNS} FROM studio.studio_runs
          WHERE session_id = ?1
          ORDER BY created_at DESC, run_id DESC
          LIMIT ?2"
    );
    let mut statement = conn
        .prepare(&sql)
        .context("failed to prepare the studio attempt list")?;
    let rows = statement
        .query_map(params![session, i64::from(limit)], row_to_run)
        .context("failed to read the studio attempt list")?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to read the studio attempt list")
}

fn row_to_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRecord> {
    let command: String = row.get(8)?;
    let selection: Option<String> = row.get(10)?;
    let budget: Option<i64> = row.get(11)?;
    let attachments: String = row.get(12)?;
    let loss: String = row.get(22)?;
    let allow_truncation: i64 = row.get(13)?;
    let budget_tokens = budget
        .map(|value| {
            u64::try_from(value).map_err(|_| conversion_error(11, "budget_tokens is negative"))
        })
        .transpose()?;
    let attachments = AttachmentPolicy::parse(&attachments)
        .ok_or_else(|| conversion_error(12, "unknown attachment policy"))?;
    let selection = selection
        .as_deref()
        .map(|text| parse_column(text, 10))
        .transpose()?;
    Ok(RunRecord {
        run_id: row.get(0)?,
        session_id: row.get(1)?,
        retry_of: row.get(2)?,
        runtime: row.get(3)?,
        provider: row.get(4)?,
        model: row.get(5)?,
        status: row.get(6)?,
        cwd: row.get(7)?,
        command: parse_column(&command, 8)?,
        prompt: row.get(9)?,
        selection,
        budget_tokens,
        attachments,
        allow_truncation: allow_truncation != 0,
        source_revision: row.get(14)?,
        target_session_id: row.get(15)?,
        result_revision: row.get(16)?,
        started_at: row.get(17)?,
        ended_at: row.get(18)?,
        lease_until: row.get(19)?,
        holder: row.get(20)?,
        error: row.get(21)?,
        loss: parse_column(&loss, 22)?,
    })
}

fn parse_column<T: serde::de::DeserializeOwned>(text: &str, index: usize) -> rusqlite::Result<T> {
    serde_json::from_str(text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn conversion_error(index: usize, message: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, message.into())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunsRequest {
    #[serde(rename = "op")]
    _op: String,
    session: String,
    limit: Option<u32>,
    recover: Option<bool>,
}

pub(crate) fn runs(conn: &Connection, request: Value) -> Result<Value> {
    let request: RunsRequest = parse_request(request, "runs")?;
    ensure_schema(conn)?;
    let session = resolve_source(conn, &request.session)?;
    let recovered = if request.recover.unwrap_or(true) {
        recover_expired(conn, &super::now_iso(), Some(session.as_str()))?
    } else {
        0
    };
    let limit = request.limit.unwrap_or(100);
    if limit == 0 || limit > 1000 {
        bail!("`limit` must be between 1 and 1000");
    }
    let runs = list_runs(conn, &session, limit)?;
    Ok(json!({
        "op": "runs",
        "session": session,
        "recovered": recovered,
        "runs": runs,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunDiffRequest {
    #[serde(rename = "op")]
    _op: String,
    a: String,
    b: String,
}

pub(crate) fn run_diff(conn: &Connection, request: Value) -> Result<Value> {
    let request: RunDiffRequest = parse_request(request, "run_diff")?;
    let left = load_run(conn, &request.a)?
        .with_context(|| format!("attempt `{}` is not recorded", request.a))?;
    let right = load_run(conn, &request.b)?
        .with_context(|| format!("attempt `{}` is not recorded", request.b))?;
    let left_content = content_stats(conn, &left)?;
    let right_content = content_stats(conn, &right)?;
    let same_revision = match (
        left.result_revision.as_deref(),
        right.result_revision.as_deref(),
    ) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    };
    let divergence = match (&left_content.text, &right_content.text) {
        (Some(left), Some(right)) => first_divergence(left, right),
        _ => None,
    };
    Ok(json!({
        "op": "run_diff",
        "a": left,
        "b": right,
        "changes": changes(&left, &right),
        "content": {
            "a": left_content.value,
            "b": right_content.value,
        },
        "same_revision": same_revision,
        "first_divergence": divergence,
    }))
}

struct ContentStats {
    value: Value,
    text: Option<String>,
}

fn content_stats(conn: &Connection, run: &RunRecord) -> Result<ContentStats> {
    let Some(target) = run.target_session_id.as_deref() else {
        return Ok(ContentStats {
            value: Value::Null,
            text: None,
        });
    };
    let session = crate::archive::session_log::load(conn, &SessionId::new(target.to_string())?)?
        .with_context(|| {
            format!(
                "attempt `{}` points at session `{target}`, which is not archived",
                run.run_id
            )
        })?;
    let text = super::render_session_text(&session);
    let (revision, revision_error) = match store::capture(conn, target) {
        Ok(revision) => (Some(revision), None),
        Err(error) => (None, Some(format!("{error:#}"))),
    };
    let drifted = match (run.result_revision.as_deref(), revision.as_deref()) {
        (Some(recorded), Some(current)) => recorded != current,
        _ => false,
    };
    Ok(ContentStats {
        value: json!({
            "target_session_id": target,
            "revision": revision,
            "recorded_revision": run.result_revision.as_deref(),
            "revision_error": revision_error,
            "drifted": drifted,
            "items": session.body.len(),
            "chars": text.chars().count(),
            "lines": text.lines().count(),
        }),
        text: Some(text),
    })
}

fn changes(left: &RunRecord, right: &RunRecord) -> Vec<Value> {
    let mut changes = Vec::new();
    let mut push = |field: &str, a: Value, b: Value| {
        if a != b {
            changes.push(json!({ "field": field, "a": a, "b": b }));
        }
    };
    push("retry_of", json!(left.retry_of), json!(right.retry_of));
    push("runtime", json!(left.runtime), json!(right.runtime));
    push("provider", json!(left.provider), json!(right.provider));
    push("model", json!(left.model), json!(right.model));
    push("status", json!(left.status), json!(right.status));
    push("cwd", json!(left.cwd), json!(right.cwd));
    push("command", json!(left.command), json!(right.command));
    push("prompt", json!(left.prompt), json!(right.prompt));
    push("selection", json!(left.selection), json!(right.selection));
    push(
        "budget_tokens",
        json!(left.budget_tokens),
        json!(right.budget_tokens),
    );
    push(
        "attachments",
        json!(left.attachments),
        json!(right.attachments),
    );
    push(
        "allow_truncation",
        json!(left.allow_truncation),
        json!(right.allow_truncation),
    );
    push(
        "source_revision",
        json!(left.source_revision),
        json!(right.source_revision),
    );
    push(
        "target_session_id",
        json!(left.target_session_id),
        json!(right.target_session_id),
    );
    push(
        "result_revision",
        json!(left.result_revision),
        json!(right.result_revision),
    );
    push(
        "started_at",
        json!(left.started_at),
        json!(right.started_at),
    );
    push("ended_at", json!(left.ended_at), json!(right.ended_at));
    push("error", json!(left.error), json!(right.error));
    changes
}

fn first_divergence(left: &str, right: &str) -> Option<Value> {
    let mut left_lines = left.lines();
    let mut right_lines = right.lines();
    let mut line = 1usize;
    loop {
        match (left_lines.next(), right_lines.next()) {
            (None, None) => return None,
            (a, b) => {
                if a != b {
                    return Some(json!({
                        "line": line,
                        "a": a.map(super::preview_text),
                        "b": b.map(super::preview_text),
                    }));
                }
            }
        }
        line += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{execute as run_execute, seed_session, test_connection};
    use super::*;
    use crate::studio::run::{lease_until, now_iso};

    fn completed_attempt(
        conn: &Connection,
        source: &str,
        revision: &str,
        target: &str,
        label: &str,
    ) -> String {
        let target_revision = store::capture(conn, target).expect("valid run fixture");
        let run = NewRun {
            run_id: uuid::Uuid::now_v7().to_string(),
            session_id: source.to_string(),
            retry_of: None,
            runtime: RuntimeMode::Rebuild,
            provider: "codex".to_string(),
            model: Some(label.to_string()),
            status: RunStatus::Running,
            cwd: ".".to_string(),
            command: vec!["codex".to_string()],
            prompt: label.to_string(),
            selection: None,
            budget_tokens: None,
            attachments: AttachmentPolicy::Manifest,
            allow_truncation: false,
            source_revision: revision.to_string(),
            started_at: now_iso(),
            lease_until: Some(lease_until(Some(3600)).expect("valid run fixture")),
            holder: Some("device-a".to_string()),
            loss: Vec::new(),
        };
        let run_id = run.run_id.clone();
        insert_run(conn, &run, false).expect("valid run fixture");
        mark_completed(
            conn,
            &run_id,
            &now_iso(),
            target,
            Some(target_revision.as_str()),
        )
        .expect("valid run fixture");
        run_id
    }

    #[test]
    fn runs_recovers_expired_leases() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "expired", &["one"], true);
        let revision = store::capture(&conn, &source).expect("valid run fixture");
        let run = NewRun {
            run_id: uuid::Uuid::now_v7().to_string(),
            session_id: source.clone(),
            retry_of: None,
            runtime: RuntimeMode::Rebuild,
            provider: "codex".to_string(),
            model: None,
            status: RunStatus::Running,
            cwd: ".".to_string(),
            command: vec!["codex".to_string()],
            prompt: "go".to_string(),
            selection: None,
            budget_tokens: None,
            attachments: AttachmentPolicy::Manifest,
            allow_truncation: false,
            source_revision: revision,
            started_at: now_iso(),
            lease_until: Some("2000-01-01T00:00:00.000Z".to_string()),
            holder: Some("device-dead".to_string()),
            loss: Vec::new(),
        };
        insert_run(&conn, &run, false).expect("valid run fixture");

        let runs = run_execute(&conn, json!({ "op": "runs", "session": source }))
            .expect("valid run fixture");
        assert_eq!(runs["recovered"], 1);
        assert_eq!(runs["runs"][0]["status"], "failed");
        assert!(runs["runs"][0]["error"]
            .as_str()
            .expect("valid run fixture")
            .contains("lease expired"));
    }

    #[test]
    fn run_diff_reports_changes_and_content_divergence() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "diff-source", &["source"], true);
        let revision = store::capture(&conn, &source).expect("valid run fixture");
        let left_target = seed_session(&conn, "claude", "diff-left", &["alpha"], true);
        let right_target = seed_session(&conn, "claude", "diff-right", &["beta"], true);
        let left = completed_attempt(&conn, &source, &revision, &left_target, "left");
        let right = completed_attempt(&conn, &source, &revision, &right_target, "right");

        let diff = run_execute(&conn, json!({ "op": "run_diff", "a": left, "b": right }))
            .expect("valid run fixture");
        assert_eq!(diff["same_revision"].as_bool(), Some(false));
        assert!(diff["changes"]
            .as_array()
            .expect("valid run fixture")
            .iter()
            .any(|change| change["field"] == "target_session_id"));
        assert_eq!(diff["first_divergence"]["line"], 1);
        assert_eq!(diff["content"]["a"]["items"], 1);
        assert_eq!(diff["content"]["b"]["items"], 1);
    }

    #[test]
    fn run_diff_rejects_missing_attempts() {
        let conn = test_connection();
        let error = run_execute(
            &conn,
            json!({ "op": "run_diff", "a": "missing-a", "b": "missing-b" }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("not recorded"));
    }

    #[test]
    fn runs_limit_and_session_are_validated() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "runs-limit", &["one"], true);
        let error = run_execute(
            &conn,
            json!({ "op": "runs", "session": source.clone(), "limit": 0 }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("between 1 and 1000"));

        let error = run_execute(&conn, json!({ "op": "runs", "session": "missing" }))
            .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("not archived"));
    }
}
