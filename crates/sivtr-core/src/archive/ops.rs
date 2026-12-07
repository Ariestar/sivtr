//! Local archive use cases shared by the CLI and the daemon web adapter:
//! session labels, cloud offload/restore, quality findings, and export/import.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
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
}

#[derive(Debug, Clone, Default)]
pub struct SessionListFilter<'a> {
    pub provider: Option<&'a str>,
    pub workspace: Option<&'a str>,
    pub project: Option<&'a str>,
    pub query: Option<&'a str>,
    pub since: Option<&'a str>,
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
                .with_context(|| format!("invalid --since timestamp `{value}`"))?,
        ),
        None => None,
    };
    let workspace_key = filter.workspace.map(|value| {
        crate::workspace::repo_identity(Path::new(value)).unwrap_or_else(|| value.to_string())
    });
    let query = filter.query.map(str::to_lowercase);
    let rows = store::list_session_rows(conn, None, None, filter.starred.then_some(true))?;
    let mut entries = rows
        .into_iter()
        .filter(|row| {
            filter
                .provider
                .is_none_or(|provider| row.provider.eq_ignore_ascii_case(provider))
                && workspace_key.as_deref().is_none_or(|expected| {
                    row.workspace_key == expected || row.cwd.as_deref() == filter.workspace
                })
                && filter
                    .project
                    .is_none_or(|project| row.project.eq_ignore_ascii_case(project))
                && query.as_deref().is_none_or(|needle| {
                    row.session_id.to_lowercase().contains(needle)
                        || row
                            .title
                            .as_deref()
                            .is_some_and(|title| title.to_lowercase().contains(needle))
                        || row.project.to_lowercase().contains(needle)
                        || row
                            .cwd
                            .as_deref()
                            .is_some_and(|cwd| cwd.to_lowercase().contains(needle))
                })
                && since.is_none_or(|since| {
                    row.ended_at
                        .as_deref()
                        .or(row.started_at.as_deref())
                        .and_then(crate::time::parse_timestamp)
                        .is_some_and(|at| at >= since)
                })
        })
        .map(|row| SessionListEntry {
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
        })
        .collect::<Vec<_>>();
    entries.truncate(filter.limit.max(1));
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
        sessions.push(ExportSession {
            session,
            records,
            usage_events,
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
        store::upsert_session(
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
        if session.session.starred {
            store::set_session_starred(
                conn,
                &session.session.provider,
                &session.session.session_id,
                true,
            )?;
        }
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
    use crate::usage::UsageEvent;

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
        };

        let report = import_archive_with_conn(&conn, &[exported]).expect("import archive");
        assert_eq!(report.imported, 1);
        assert_eq!(report.skipped, 0);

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

        let removed = store::remove_missing_sessions(&conn, "terminal", &[])
            .expect("reconcile terminal sessions");
        assert_eq!(
            removed, 0,
            "imported sessions are protected from source reconcile"
        );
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
