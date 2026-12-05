use anyhow::{Context, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::agents::{
    list_sessions_matching_outcome, pretty_json_value, push_block, push_tool_block, AgentBlockKind,
    AgentProvider, AgentSession, AgentSessionMeta, SessionListing,
};

const PROVIDER_NAME: &str = "Grok";
const UPDATES_FILE: &str = "updates.jsonl";
const SUMMARY_FILE: &str = "summary.json";

/// Grok (xAI) coding agent sessions.
///
/// Layout (`GROK_HOME`, default `~/.grok`):
/// ```text
/// sessions/<url-encoded-cwd>/<session-id>/
///   summary.json    ← id, cwd, title
///   updates.jsonl   ← ACP stream, the session record
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct GrokProvider;

pub(crate) fn list_transcripts(
    _provider: AgentProvider,
    cwd: Option<&Path>,
) -> Result<SessionListing> {
    list_sessions_matching_outcome(
        PROVIDER_NAME,
        &grok_sessions_dir(),
        cwd,
        |path, is_dir| is_dir && path.join(UPDATES_FILE).is_file(),
        |path| vec![path.join(SUMMARY_FILE), path.join(UPDATES_FILE)],
        session_dir_meta,
    )
}

pub(crate) fn decode_transcript(
    _provider: AgentProvider,
    path: &Path,
) -> Result<crate::agents::AgentDraft> {
    let session_dir = resolve_session_dir(path)?;
    let mut session = parse_updates_session(&session_dir)?;
    // Prefer summary.json for stable id/cwd/title; keep path as the session directory.
    session.path = session_dir.clone();
    apply_summary_meta(&mut session, &session_dir)?;
    if session.id.is_none() {
        session.id = session_dir
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string);
    }
    Ok(session)
}

pub fn grok_home() -> PathBuf {
    if let Ok(path) = std::env::var("GROK_HOME") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }

    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".grok")
}

pub fn grok_sessions_dir() -> PathBuf {
    grok_home().join("sessions")
}

pub fn grok_config_path() -> PathBuf {
    grok_home().join("config.toml")
}

struct SummaryMeta {
    id: Option<String>,
    cwd: Option<String>,
    title: Option<String>,
    modified: SystemTime,
}

/// Listing metadata for one session directory: id/cwd/title from
/// `summary.json` when present, else the directory name. Recency is derived
/// from the session directory stamp by the shared listing cache.
fn session_dir_meta(path: &Path) -> Result<AgentSessionMeta> {
    Ok(match read_summary(&path.join(SUMMARY_FILE))? {
        Some(meta) => AgentSessionMeta {
            id: meta.id,
            cwd: meta.cwd,
            cwd_history: Vec::new(),
            title: meta.title,
        },
        None => AgentSessionMeta {
            id: path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string),
            ..AgentSessionMeta::default()
        },
    })
}

fn read_summary(path: &Path) -> Result<Option<SummaryMeta>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)
        .with_context(|| format!("Failed to read Grok summary {}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("Failed to parse Grok summary {}", path.display()))?;

    let info = value.get("info").unwrap_or(&value);
    let id = info
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            path.parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str())
                .map(str::to_string)
        });
    let cwd = info
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|cwd| !cwd.is_empty())
        .map(str::to_string);
    let title = value
        .get("generated_title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_string);

    let modified = parse_rfc3339(value.get("last_active_at").and_then(Value::as_str))
        .or_else(|| fs::metadata(path).and_then(|meta| meta.modified()).ok())
        .unwrap_or(UNIX_EPOCH);

    Ok(Some(SummaryMeta {
        id,
        cwd,
        title,
        modified,
    }))
}

fn resolve_session_dir(path: &Path) -> Result<PathBuf> {
    if path.is_dir() {
        return Ok(path.to_path_buf());
    }
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == UPDATES_FILE || name == SUMMARY_FILE)
    {
        return path
            .parent()
            .map(Path::to_path_buf)
            .with_context(|| format!("Grok session path `{}` has no parent dir", path.display()));
    }
    anyhow::bail!(
        "Grok session path `{}` is not a session directory or {UPDATES_FILE}",
        path.display()
    )
}

/// Fill id/cwd/title from summary.json and give timestamp-less blocks the
/// session's last activity time so records sort by recency like other
/// providers instead of sinking below timestamped records.
fn apply_summary_meta(session: &mut crate::agents::AgentDraft, session_dir: &Path) -> Result<()> {
    if let Some(meta) = read_summary(&session_dir.join(SUMMARY_FILE))? {
        if session.id.is_none() {
            session.id = meta.id;
        }
        if session.cwd.is_none() {
            session.cwd = meta.cwd;
        }
        if session.title.is_none() {
            session.title = meta.title;
        }
        let all_untimed = session
            .events
            .iter()
            .all(|event| event_timestamp_of(event).is_none());
        if all_untimed {
            let stamp = rfc3339_from_system_time(meta.modified);
            for event in &mut session.events {
                set_event_timestamp(event, stamp.clone());
            }
        }
    }
    Ok(())
}

/// Parse the ACP stream (`updates.jsonl`), the session record.
///
/// Text chunks accumulate per kind and flush as blocks at tool events and
/// turn boundaries; `tool_call` / `tool_call_update` events emit tool
/// call/result blocks in stream order. Stream events that carry no record
/// content (`hook_execution`, `plan`, `retry_state`, compaction markers, …)
/// are ignored.
fn parse_updates_session(session_dir: &Path) -> Result<crate::agents::AgentDraft> {
    let updates = session_dir.join(UPDATES_FILE);
    let text = fs::read_to_string(&updates)
        .with_context(|| format!("Failed to read Grok updates {}", updates.display()))?;
    let mut decoder = crate::agents::acp::AcpDecoder::new(session_dir.to_path_buf());
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: Value = serde_json::from_str(line)
            .with_context(|| format!("Failed to parse Grok updates {}", updates.display()))?;
        decoder.apply(&value);
    }
    Ok(decoder.finish())
}

fn event_timestamp_of(event: &crate::agents::events::NormalizedEvent) -> Option<&Option<String>> {
    use crate::agents::events::NormalizedEvent;
    match event {
        NormalizedEvent::UserText { timestamp, .. }
        | NormalizedEvent::AssistantText { timestamp, .. }
        | NormalizedEvent::Thinking { timestamp, .. }
        | NormalizedEvent::Skill { timestamp, .. }
        | NormalizedEvent::TextBlock { timestamp, .. }
        | NormalizedEvent::ToolCall { timestamp, .. }
        | NormalizedEvent::ToolResult { timestamp, .. }
        | NormalizedEvent::TurnEnd { timestamp } => Some(timestamp),
        NormalizedEvent::SessionMeta { .. } => None,
    }
}

fn set_event_timestamp(event: &mut crate::agents::events::NormalizedEvent, stamp: String) {
    use crate::agents::events::NormalizedEvent;
    match event {
        NormalizedEvent::UserText { timestamp, .. }
        | NormalizedEvent::AssistantText { timestamp, .. }
        | NormalizedEvent::Thinking { timestamp, .. }
        | NormalizedEvent::Skill { timestamp, .. }
        | NormalizedEvent::TextBlock { timestamp, .. }
        | NormalizedEvent::ToolCall { timestamp, .. }
        | NormalizedEvent::ToolResult { timestamp, .. }
        | NormalizedEvent::TurnEnd { timestamp } => {
            if timestamp.is_none() {
                *timestamp = Some(stamp);
            }
        }
        NormalizedEvent::SessionMeta { .. } => {}
    }
}

fn parse_rfc3339(value: Option<&str>) -> Option<SystemTime> {
    let value = value?;
    let dt = chrono::DateTime::parse_from_rfc3339(value).ok()?;
    let secs = dt.timestamp();
    let nanos = dt.timestamp_subsec_nanos();
    if secs < 0 {
        return Some(UNIX_EPOCH);
    }
    Some(UNIX_EPOCH + Duration::new(secs as u64, nanos))
}

fn rfc3339_from_system_time(time: SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Utc> = time.into();
    dt.to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentBlockKind;

    fn write_session(home: &Path, cwd_bucket: &str, session_id: &str, summary: &str) {
        let dir = home.join("sessions").join(cwd_bucket).join(session_id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(UPDATES_FILE),
            "{\"params\":{\"update\":{\"sessionUpdate\":\"user_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"hi\"}}}}\n",
        )
        .unwrap();
        fs::write(dir.join(SUMMARY_FILE), summary).unwrap();
    }

    #[test]
    fn parses_updates_stream_with_tool_calls() {
        let home = tempfile::tempdir().unwrap();
        let session_id = "019ff6dd-e8db-7472-b6e8-8b122bc63a3b";
        let dir = home.path().join("sessions").join("bucket").join(session_id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(UPDATES_FILE),
            r#"{"timestamp":1000,"params":{"sessionId":"s1","update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"fix it"}},"_meta":{"agentTimestampMs":1000000}}}
{"timestamp":1001,"params":{"sessionId":"s1","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Plan: inspect a.rs"}},"_meta":{"agentTimestampMs":1001000}}}
{"timestamp":1001,"params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Looking at the file"}},"_meta":{"agentTimestampMs":1002000}}}
{"timestamp":1002,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"call-1","title":"read_file","rawInput":{"target_file":"a.rs","offset":0,"limit":10}},"_meta":{"agentTimestampMs":1003000}}}
{"timestamp":1002,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"call-1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"fn main() {}"}}]},"_meta":{"agentTimestampMs":1004000}}}
{"timestamp":1003,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"call-2","title":"use_tool","rawInput":{"tool_name":"sivtr__sivtr_search","tool_input":{"source":"claude"}}},"_meta":{"agentTimestampMs":1005000}}}
{"timestamp":1003,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"call-2","status":"completed","rawOutput":{"type":"Todo","TodosUpdated":{"summary_for_prompt":"count 3"}}},"_meta":{"agentTimestampMs":1006000}}}
{"timestamp":1004,"params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"done"}},"_meta":{"agentTimestampMs":1007000}}}
{"timestamp":1004,"params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"now"}},"_meta":{"agentTimestampMs":1007001}}}
{"timestamp":1004,"params":{"sessionId":"s1","update":{"sessionUpdate":"turn_completed"},"_meta":{"agentTimestampMs":1008000}}}
{"timestamp":1005,"params":{"sessionId":"s1","update":{"sessionUpdate":"hook_execution"}}}
"#,
        )
        .unwrap();
        fs::write(
            dir.join(SUMMARY_FILE),
            r#"{"info":{"id":"019ff6dd-e8db-7472-b6e8-8b122bc63a3b","cwd":"D:\\Coding\\sivtr-tui-stack"},"generated_title":"tool render","last_active_at":"2026-07-14T15:19:44Z"}"#,
        )
        .unwrap();

        let _guard = EnvGuard::set("GROK_HOME", home.path());
        let session = crate::agents::test_parse(AgentProvider::Grok, &dir).unwrap();

        assert_eq!(session.id.as_deref(), Some(session_id));
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 8);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::User
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "fix it"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0]
                .timestamp
                .as_deref(),
            Some("1970-01-01T00:16:40+00:00")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].kind,
            AgentBlockKind::Thinking
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "Plan: inspect a.rs"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].kind,
            AgentBlockKind::Assistant
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].text,
            "Looking at the file"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[3].kind,
            AgentBlockKind::ToolCall
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[3]
                .label
                .as_deref(),
            Some("read_file")
        );
        assert!(crate::agents::test_session(session.clone()).blocks[3]
            .text
            .contains("a.rs"));
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[4].kind,
            AgentBlockKind::ToolOutput
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[4]
                .label
                .as_deref(),
            Some("read_file")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[4].text,
            "fn main() {}"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[5].kind,
            AgentBlockKind::ToolCall
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[5]
                .label
                .as_deref(),
            Some("use_tool")
        );
        assert!(crate::agents::test_session(session.clone()).blocks[5]
            .text
            .contains("sivtr__sivtr_search"));
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[6].kind,
            AgentBlockKind::ToolOutput
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[6]
                .label
                .as_deref(),
            Some("use_tool")
        );
        // Unknown rawOutput shapes keep the whole event verbatim.
        assert!(crate::agents::test_session(session.clone()).blocks[6]
            .text
            .contains("summary_for_prompt"));
        assert!(crate::agents::test_session(session.clone()).blocks[6]
            .text
            .contains("count 3"));
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[7].kind,
            AgentBlockKind::Assistant
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[7].text,
            "done\nnow"
        );
    }

    #[test]
    fn strips_provider_shapes_read_gutter_and_grep_envelope() {
        let home = tempfile::tempdir().unwrap();
        let session_id = "019ff6dd-clean";
        let dir = home.path().join("sessions").join("bucket").join(session_id);
        fs::create_dir_all(&dir).unwrap();
        let _ = fs::write(
            dir.join(UPDATES_FILE),
            r#"{"timestamp":1000,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"r1","title":"read_file","rawInput":{"target_file":"a.rs"}},"_meta":{"agentTimestampMs":1000000}}}
{"timestamp":1001,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"r1","status":"completed","rawOutput":{"type":"ReadFile","FileContent":{"content":"775→ line one\n776→ line two\n"}}},"_meta":{"agentTimestampMs":1001000}}}
{"timestamp":1002,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"g1","title":"GrepSearch","rawInput":{"pattern":"fn"}},"_meta":{"agentTimestampMs":1002000}}}
{"timestamp":1003,"params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"g1","status":"completed","rawOutput":{"type":"GrepSearch","stdout":[60,119,111,114,107,115,112,97,99,101,95,114,101,115,117,108,116,62,10,70,111,117,110,100,32,49,32,109,97,116,99,104,105,110,103,32,108,105,110,101,115,10,97,46,114,115,10,55,58,102,110,32,109,97,105,110,40,41,10]}},"_meta":{"agentTimestampMs":1003000}}}
"#,
        );
        let _guard = EnvGuard::set("GROK_HOME", home.path());
        let path = home.path().join("sessions").join("bucket").join(session_id);
        let session = crate::agents::test_parse(AgentProvider::Grok, &path).unwrap();

        // Read result: the `N→` gutter is stripped, the start line kept as
        // generic metadata for the display layer.
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].kind,
            AgentBlockKind::ToolOutput
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "line one\nline two"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].start_line,
            Some(775)
        );

        // Grep result: the `<workspace_result …>` envelope drops, matches stay.
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[3].kind,
            AgentBlockKind::ToolOutput
        );
        assert!(!crate::agents::test_session(session.clone()).blocks[3]
            .text
            .contains("<workspace_result"));
        assert!(crate::agents::test_session(session.clone()).blocks[3]
            .text
            .contains("Found 1 matching lines"));
        assert!(crate::agents::test_session(session.clone()).blocks[3]
            .text
            .contains("7:fn main()"));
    }

    #[test]
    fn noise_only_updates_stream_has_no_blocks() {
        let home = tempfile::tempdir().unwrap();
        let dir = home
            .path()
            .join("sessions")
            .join("bucket")
            .join("sess-noise");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(UPDATES_FILE),
            "{\"params\":{\"update\":{\"sessionUpdate\":\"hook_execution\"}}}\n",
        )
        .unwrap();
        fs::write(
            dir.join("chat_history.jsonl"),
            r#"{"type":"user","content":[{"type":"text","text":"hello"}]}"#,
        )
        .unwrap();
        fs::write(
            dir.join(SUMMARY_FILE),
            r#"{"info":{"id":"sess-noise","cwd":"/tmp"}}"#,
        )
        .unwrap();

        let _guard = EnvGuard::set("GROK_HOME", home.path());
        let session = crate::agents::test_parse(AgentProvider::Grok, &dir).unwrap();
        assert!(crate::agents::test_session(session.clone())
            .blocks
            .is_empty());
    }

    #[test]
    fn lists_sessions_and_filters_by_cwd() {
        let home = tempfile::tempdir().unwrap();
        let repo = home.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        write_session(
            home.path(),
            "repo-bucket",
            "sess-match",
            &format!(
                r#"{{"info":{{"id":"sess-match","cwd":{}}},"generated_title":"match","last_active_at":"2026-07-14T15:00:00Z"}}"#,
                serde_json::to_string(&repo).unwrap()
            ),
        );
        write_session(
            home.path(),
            "other-bucket",
            "sess-other",
            r#"{"info":{"id":"sess-other","cwd":"/other"},"generated_title":"other","last_active_at":"2026-07-14T16:00:00Z"}"#,
        );

        let _guard = EnvGuard::set("GROK_HOME", home.path());
        let listed = list_transcripts(AgentProvider::Grok, Some(&repo))
            .expect("list")
            .0;
        let ids: Vec<_> = listed
            .iter()
            .filter_map(|session| session.id.clone())
            .collect();
        assert!(ids.contains(&"sess-match".to_string()));
        assert!(!ids.contains(&"sess-other".to_string()));
        assert_eq!(listed[0].title.as_deref(), Some("match"));
    }

    #[test]
    fn listing_cache_refreshes_summary_metadata_after_same_length_in_place_update() {
        let home = tempfile::tempdir().unwrap();
        write_session(
            home.path(),
            "bucket",
            "sess-same-len",
            r#"{"info":{"id":"sess-same-len","cwd":"/tmp"},"generated_title":"title-A"}"#,
        );
        let _guard = EnvGuard::set("GROK_HOME", home.path());
        let session_dir = home.path().join("sessions/bucket/sess-same-len");

        let first = list_transcripts(AgentProvider::Grok, None).unwrap().0;
        assert_eq!(first[0].title.as_deref(), Some("title-A"));
        let directory_stamp = crate::cache::file_stamp(&session_dir);

        // Overwrite summary.json with an identical-length title ("title-B", 7 chars)
        fs::write(
            session_dir.join(SUMMARY_FILE),
            r#"{"info":{"id":"sess-same-len","cwd":"/tmp"},"generated_title":"title-B"}"#,
        )
        .unwrap();
        assert_eq!(crate::cache::file_stamp(&session_dir), directory_stamp);

        let second = list_transcripts(AgentProvider::Grok, None).unwrap().0;
        assert_eq!(second[0].title.as_deref(), Some("title-B"));
    }

    struct EnvGuard {
        key: &'static str,
        previous: Option<std::ffi::OsString>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl EnvGuard {
        fn set(key: &'static str, value: impl AsRef<Path>) -> Self {
            let _lock = crate::test_env_lock();
            let previous = std::env::var_os(key);
            std::env::set_var(key, value.as_ref());
            Self {
                key,
                previous,
                _lock,
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }
}
