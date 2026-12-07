//! Local archive use cases shared by the CLI and the daemon web adapter:
//! session labels, cloud offload/restore, quality findings, and export/import.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::agents::{
    extract_content_text, push_block, AgentBlockKind, AgentDraft, AgentProvider, AgentSession,
};
use crate::archive::store::{self, BlobMode, SessionMeta, SessionUpsert};
use crate::archive::sync::ensure_fresh_with_conn;
use crate::cache;
use crate::cloud::{self, CloudBackend, CloudSettings};
use crate::record::WorkRecord;
use crate::usage::UsageWarning;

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
    store::ignore_session(conn, provider, &row.session_id, &row.source_path, stamp)?;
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
}

pub fn session_prune(days: u64, apply: bool, keep_starred: bool) -> Result<PruneReport> {
    if days == 0 {
        bail!("retention days must be positive");
    }
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    prune_with_conn(&conn, days, apply, keep_starred)
}

fn prune_with_conn(
    conn: &rusqlite::Connection,
    days: u64,
    apply: bool,
    keep_starred: bool,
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
    };
    for row in store::list_session_rows(conn, None, None, None)? {
        if keep_starred && row.starred {
            report.skipped_starred += 1;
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

pub fn session_list(starred: bool) -> Result<Vec<SessionMeta>> {
    let conn = crate::archive::open()?;
    ensure_fresh_with_conn(&conn)?;
    let rows = store::list_session_rows(&conn, None, None, starred.then_some(true))?;
    let mut sessions = Vec::new();
    for row in rows {
        if let Some(session) = store::session_meta_by_key(&conn, &row.provider, &row.session_id)? {
            sessions.push(session);
        }
    }
    Ok(sessions)
}

pub fn session_offload(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    provider: &str,
    session_id: &str,
) -> Result<store::OffloadedSession> {
    let key = cloud::load_library_key(&settings.key_file)?;
    let conn = crate::archive::open()?;
    if store::session_row_by_key(&conn, provider, session_id)?.is_none() {
        if let Some(offloaded) = store::offloaded_session(&conn, provider, session_id)? {
            return Ok(offloaded);
        }
    }
    cloud::verify_remote_session(&conn, backend, &key, provider, session_id)?;
    store::offload_session(&conn, provider, session_id)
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
        sessions.push(ExportSession { session, records });
    }
    Ok(sessions)
}

pub fn import_sessions(provider: &str, path: &str) -> Result<ImportReport> {
    let provider = match provider {
        "claude-ai" => AgentProvider::ClaudeAi,
        "chatgpt" => AgentProvider::ChatGpt,
        other => bail!("unsupported import provider `{other}`"),
    };
    let path = Path::new(path);
    let text = read_export(path)?;
    let sessions = parse_export(provider, &text)?;
    let stamp = cache::file_stamp(path)
        .ok_or_else(|| anyhow::anyhow!("cannot stat import file {}", path.display()))?;
    let conn = crate::archive::open()?;
    let mut imported = 0usize;
    for session in sessions {
        let session_id = session
            .id
            .as_deref()
            .context("imported session has no stable id")?;
        let records = WorkRecord::chat_turns(provider, &session);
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

fn parse_export(provider: AgentProvider, text: &str) -> Result<Vec<AgentSession>> {
    let root: serde_json::Value =
        serde_json::from_str(text).context("conversation export is not JSON")?;
    let conversations = root
        .as_array()
        .or_else(|| {
            root.get("conversations")
                .and_then(serde_json::Value::as_array)
        })
        .context("conversation export must contain a conversations array")?;
    match provider {
        AgentProvider::ClaudeAi => parse_claude(conversations),
        AgentProvider::ChatGpt => parse_chatgpt(conversations),
        _ => bail!("unsupported import provider {}", provider.command_name()),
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
                    "UPDATE sessions SET starred = 1 WHERE provider = 'terminal' AND session_id = ?1",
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
        let pruned = prune_with_conn(&conn, 1, true, true).expect("prune");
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
    fn parses_chatgpt_mapping_in_timestamp_order() {
        let sessions = parse_export(
            AgentProvider::ChatGpt,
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
            AgentProvider::ClaudeAi,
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
