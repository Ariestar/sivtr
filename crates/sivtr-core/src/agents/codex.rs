use anyhow::Result;
use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::agents::{
    extract_content_text, jsonl_files, list_recent_jsonl_sessions_outcome, parse_jsonl_meta,
    parse_jsonl_session, pretty_json_string, pretty_json_value, push_block, push_tool_block,
    AgentBlockKind, AgentDraft, AgentProvider, AgentSessionMeta, SessionInfo, SessionListing,
};

const PROVIDER_NAME: &str = "Codex";

#[derive(Debug, Clone, Copy, Default)]
pub struct CodexProvider;

pub(crate) fn find_session_by_id(id: &str) -> Result<Option<PathBuf>> {
    for path in local_session_files()? {
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.contains(id))
        {
            return Ok(Some(path));
        }

        if parse_session_meta(&path)?.id.as_deref() == Some(id) {
            return Ok(Some(path));
        }
    }

    Ok(None)
}

pub(crate) fn find_current_session(cwd: &Path) -> Result<Option<PathBuf>> {
    if let Some(path) = find_current_thread_session()? {
        return Ok(Some(path));
    }

    Ok(list_recent_local_sessions(Some(cwd))?
        .into_iter()
        .next()
        .map(|session| session.path))
}

pub(crate) fn list_transcripts(
    _provider: AgentProvider,
    cwd: Option<&Path>,
) -> Result<SessionListing> {
    list_recent_jsonl_sessions_outcome(
        PROVIDER_NAME,
        &local_codex_sessions_dir(),
        cwd,
        parse_session_meta,
    )
}

pub(crate) fn decode_transcript(_provider: AgentProvider, path: &Path) -> Result<AgentDraft> {
    parse_codex_segment(path)
}

/// Parse one rollout, preferring response events while retaining unmatched plaintext reasoning.
fn parse_codex_segment(path: &Path) -> Result<AgentDraft> {
    let mut saw_response_item = false;
    let mut event_fallback_indices = Vec::new();
    let mut session = parse_jsonl_session(path, PROVIDER_NAME, |session, value| {
        let timestamp = value
            .get("timestamp")
            .and_then(Value::as_str)
            .map(str::to_string);
        let payload = value.get("payload").unwrap_or(&Value::Null);

        match value.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                session.id = payload
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                session.cwd = payload
                    .get("cwd")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            Some("response_item") => {
                saw_response_item = true;
                apply_response_item(session, payload, timestamp.clone());
            }
            Some("event_msg") => {
                let start = session.events.len();
                apply_event_msg(session, payload, timestamp);
                if session.events.len() > start {
                    event_fallback_indices.extend(start..session.events.len());
                }
            }
            _ => {}
        }
    })?;

    if saw_response_item && !event_fallback_indices.is_empty() {
        use crate::agents::events::NormalizedEvent;
        let mut is_event = vec![false; session.events.len()];
        for &index in &event_fallback_indices {
            is_event[index] = true;
        }
        let thinking_text = |event: &NormalizedEvent| match event {
            NormalizedEvent::Thinking { text, .. } => Some(text.clone()),
            NormalizedEvent::TextBlock { kind, text, .. } if *kind == AgentBlockKind::Thinking => {
                Some(text.clone())
            }
            _ => None,
        };
        let response_reasoning: std::collections::HashSet<_> = session
            .events
            .iter()
            .enumerate()
            .filter(|(index, _)| !is_event[*index])
            .filter_map(|(_, event)| thinking_text(event))
            .collect();
        let mut drop_mask = vec![false; session.events.len()];
        for index in event_fallback_indices {
            let event = &session.events[index];
            drop_mask[index] = thinking_text(event)
                .map(|text| response_reasoning.contains(&text))
                .unwrap_or(true);
        }
        session.events = session
            .events
            .into_iter()
            .enumerate()
            .filter_map(|(index, event)| (!drop_mask[index]).then_some(event))
            .collect();
    }

    if session.title.is_none() {
        session.title = session.events.iter().find_map(|event| match event {
            crate::agents::events::NormalizedEvent::UserText { text, .. } => Some(first_line(text)),
            crate::agents::events::NormalizedEvent::TextBlock { kind, text, .. }
                if *kind == AgentBlockKind::User =>
            {
                Some(first_line(text))
            }
            _ => None,
        });
    }

    Ok(session)
}

fn first_line(text: &str) -> String {
    text.trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect()
}

pub fn codex_home() -> PathBuf {
    if let Ok(path) = std::env::var("CODEX_HOME") {
        return PathBuf::from(path);
    }

    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".codex")
}

pub fn local_codex_sessions_dir() -> PathBuf {
    codex_home().join("sessions")
}

fn parse_session_meta(path: &Path) -> Result<AgentSessionMeta> {
    parse_jsonl_meta(path, PROVIDER_NAME, 1, |meta, value| {
        let payload = value.get("payload").unwrap_or(&Value::Null);
        meta.id = payload
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(cwd) = payload.get("cwd").and_then(Value::as_str) {
            meta.add_cwd(cwd);
        }
    })
}

/// Retain response content and assistant phases so selection can distinguish progress from answers.
fn apply_response_item(session: &mut AgentDraft, payload: &Value, timestamp: Option<String>) {
    match payload.get("type").and_then(Value::as_str) {
        Some("message") => {
            let kind = match payload.get("role").and_then(Value::as_str) {
                Some("user") => AgentBlockKind::User,
                Some("assistant") => AgentBlockKind::Assistant,
                _ => return,
            };
            let text = extract_content_text(payload.get("content").unwrap_or(&Value::Null));
            let label = (kind == AgentBlockKind::Assistant)
                .then(|| {
                    payload
                        .get("phase")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .flatten();
            push_block(
                session,
                kind,
                timestamp,
                label,
                clean_codex_message_text(kind, text),
            );
        }
        Some("reasoning") => {
            let summary = extract_content_text(payload.get("summary").unwrap_or(&Value::Null));
            let content = extract_content_text(payload.get("content").unwrap_or(&Value::Null));
            let text = [summary, content]
                .into_iter()
                .filter(|text| !text.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            push_block(session, AgentBlockKind::Thinking, timestamp, None, text);
        }
        Some("web_search_call") => push_tool_block(
            session,
            AgentBlockKind::ToolCall,
            timestamp,
            payload
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string),
            Some("web_search".to_string()),
            pretty_json_value(payload.get("action").unwrap_or(&Value::Null)),
            None,
        ),
        Some("function_call") => push_tool_block(
            session,
            AgentBlockKind::ToolCall,
            timestamp,
            payload
                .get("call_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            payload
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string),
            extract_tool_call_text(payload),
            None,
        ),
        Some("function_call_output") => push_tool_block(
            session,
            AgentBlockKind::ToolOutput,
            timestamp,
            payload
                .get("call_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            None,
            extract_content_text(payload.get("output").unwrap_or(&Value::Null)),
            None,
        ),
        // Modern codex records shell/apply_patch/read calls as custom tool
        // events with a script `input` and an `output` content array.
        Some("custom_tool_call") => push_tool_block(
            session,
            AgentBlockKind::ToolCall,
            timestamp,
            payload
                .get("call_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            payload
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string),
            payload
                .get("input")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            None,
        ),
        Some("custom_tool_call_output") => push_tool_block(
            session,
            AgentBlockKind::ToolOutput,
            timestamp,
            payload
                .get("call_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            None,
            extract_content_text(payload.get("output").unwrap_or(&Value::Null)),
            None,
        ),
        _ => {}
    }
}

/// Supply plaintext fallback content, retaining the same phase labels as response items.
fn apply_event_msg(session: &mut AgentDraft, payload: &Value, timestamp: Option<String>) {
    match payload.get("type").and_then(Value::as_str) {
        Some("user_message") => push_block(
            session,
            AgentBlockKind::User,
            timestamp,
            None,
            extract_content_text(payload.get("message").unwrap_or(&Value::Null)),
        ),
        Some("agent_message") => {
            push_block(
                session,
                AgentBlockKind::Assistant,
                timestamp,
                payload
                    .get("phase")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                clean_codex_message_text(
                    AgentBlockKind::Assistant,
                    extract_content_text(payload.get("message").unwrap_or(&Value::Null)),
                ),
            );
        }
        Some("agent_reasoning") => push_block(
            session,
            AgentBlockKind::Thinking,
            timestamp,
            None,
            extract_content_text(payload.get("text").unwrap_or(&Value::Null)),
        ),
        _ => {}
    }
}

fn clean_codex_message_text(kind: AgentBlockKind, text: String) -> String {
    if kind == AgentBlockKind::Assistant {
        strip_trailing_oai_memory_citation(text)
    } else {
        text
    }
}

fn strip_trailing_oai_memory_citation(text: String) -> String {
    let trimmed = text.trim_end();
    if !trimmed.ends_with("</oai-mem-citation>") {
        return text;
    }

    let Some(start) = trimmed.rfind("<oai-mem-citation>") else {
        return text;
    };

    text[..start].trim_end().to_string()
}

fn extract_tool_call_text(payload: &Value) -> String {
    match payload.get("arguments") {
        Some(Value::String(arguments)) => pretty_json_string(arguments),
        Some(arguments) => pretty_json_value(arguments),
        None => pretty_json_value(payload),
    }
}

fn local_session_files() -> Result<Vec<PathBuf>> {
    jsonl_files(&local_codex_sessions_dir())
}

fn list_recent_local_sessions(cwd: Option<&Path>) -> Result<Vec<SessionInfo>> {
    list_recent_jsonl_sessions_outcome(
        PROVIDER_NAME,
        &local_codex_sessions_dir(),
        cwd,
        parse_session_meta,
    )
    .map(|(sessions, _)| sessions)
}

fn find_current_thread_session() -> Result<Option<PathBuf>> {
    let Ok(thread_id) = std::env::var("CODEX_THREAD_ID") else {
        return Ok(None);
    };

    let thread_id = thread_id.trim();
    if thread_id.is_empty() {
        return Ok(None);
    }

    find_session_by_id(thread_id)
}

#[cfg(test)]
mod tests {
    use crate::agents::{select_blocks, AgentBlockKind, AgentProvider, AgentSelection};
    use serde_json::json;
    use std::path::Path;
    use std::time::{Duration, UNIX_EPOCH};
    use std::{env, fs};

    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        crate::test_env_lock()
    }

    fn set_mtime(path: &Path, secs: u64) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }

    /// Every resumed rollout of one logical session merges into one record set.
    #[test]
    fn merges_resumed_codex_segments_without_losing_messages() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("codex");
        let sessions = home.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        env::set_var("CODEX_HOME", &home);
        env::set_var("SIVTR_HOME", directory.path().join("sivtr"));
        let first = sessions.join("rollout-session-segments-123456789.jsonl");
        let resumed = sessions.join("rollout-session-segments-123456789_resume.jsonl");
        std::fs::write(&first, concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"session-segments-123456789\"}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:01Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"text\":\"question\"}]}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:02Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"text\":\"first answer\"}]}}\n",
        )).unwrap();
        std::fs::write(&resumed, concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"session-segments-123456789\"}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:01Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"text\":\"question\"}]}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:03Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"text\":\"followup\"}]}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:04Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"phase\":\"commentary\",\"content\":[{\"text\":\"working update\"}]}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:05Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"reasoning\",\"summary\":[{\"type\":\"summary_text\",\"text\":\"visible reasoning\"}]}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:06Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"call_id\":\"call-test\",\"name\":\"shell\",\"arguments\":\"echo evidence\"}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:07Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"call_id\":\"call-test\",\"output\":\"evidence\"}}\n",
            "{\"timestamp\":\"2026-11-07T00:00:08Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"text\":\"latest answer\"}]}}\n",
        )).unwrap();
        let unrelated = sessions.join("rollout-session-segments-123456789_other.jsonl");
        std::fs::write(&unrelated, "{\"type\":\"session_meta\",\"payload\":{\"id\":\"other-session\"}}\n{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"text\":\"unrelated\"}]}}\n").unwrap();

        let scan = crate::agents::engine::scan_provider(
            AgentProvider::Codex,
            None,
            true,
            &Default::default(),
        )
        .unwrap();
        assert!(scan.complete);
        assert_eq!(scan.sessions.len(), 2, "one logical session per id");
        let merged = scan
            .sessions
            .iter()
            .find(|session| session.key == "session-segments-123456789")
            .unwrap();
        assert_eq!(merged.files.len(), 2);
        let texts: Vec<_> = merged
            .session
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(
            texts,
            [
                "question",
                "first answer",
                "followup",
                "working update",
                "visible reasoning",
                "echo evidence",
                "evidence",
                "latest answer"
            ]
        );
    }

    /// A writer racing the reader must not hide healthy siblings, and the scan
    /// reports itself incomplete so the archive keeps its rows.
    #[test]
    fn incomplete_sibling_parses_keep_healthy_segments_and_report_failure() {
        let _environment = crate::test_fixtures::EnvGuard::capture(&["CODEX_HOME", "SIVTR_HOME"]);
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("codex");
        let sessions = home.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        env::set_var("CODEX_HOME", &home);
        env::set_var("SIVTR_HOME", directory.path().join("archive"));
        let representative = sessions.join("representative.jsonl");
        let healthy = sessions.join("healthy.jsonl");
        let metadata = json!({"type":"session_meta","payload":{"id":"sibling-test"}});
        let question = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"question"}]}});
        let answer = json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"healthy answer"}]}});
        std::fs::write(&representative, format!("{metadata}\n{question}\n")).unwrap();
        std::fs::write(&healthy, format!("{metadata}\n{answer}\n")).unwrap();
        set_mtime(&representative, 1_700_000_000);
        set_mtime(&healthy, 1_700_000_100);
        let malformed = sessions.join("malformed.jsonl");
        // A truncated sibling of a different session: its own group fails,
        // the healthy group must still publish.
        let broken = json!({"type":"session_meta","payload":{"id":"broken-sibling"}});
        std::fs::write(&malformed, format!("{broken}\n{{truncated\n")).unwrap();

        let scan = crate::agents::engine::scan_provider(
            AgentProvider::Codex,
            None,
            true,
            &Default::default(),
        )
        .unwrap();
        assert!(!scan.complete, "failed siblings make the scan incomplete");
        let failures: Vec<_> = scan.failures.iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(failures, [malformed]);
        let session = scan
            .sessions
            .iter()
            .find(|session| session.key == "sibling-test")
            .unwrap();
        let texts: Vec<_> = session
            .session
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(texts, ["question", "healthy answer"]);
    }

    /// Event reasoning is the only plaintext copy in some modern rollouts.
    #[test]
    fn retains_event_reasoning_when_response_items_have_no_plaintext_copy() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rollout.jsonl");
        std::fs::write(&path, concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"reasoning-test\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"agent_reasoning\",\"text\":\"event only\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"agent_reasoning\",\"text\":\"shared reasoning\"}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"reasoning\",\"summary\":[{\"text\":\"shared reasoning\"}]}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"text\":\"answer\"}]}}\n"
        )).unwrap();
        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();
        let texts: Vec<_> = session
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(texts, ["event only", "shared reasoning", "answer"]);
    }

    #[test]
    fn retains_array_function_outputs() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rollout.jsonl");
        std::fs::write(&path, concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"array-output-test\"}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"call_id\":\"array-call\",\"output\":[{\"type\":\"input_text\",\"text\":\"Wall time: 1 second\"},{\"type\":\"input_text\",\"text\":\"complete evidence\"}]}}\n"
        )).unwrap();
        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 1);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::ToolOutput
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0]
                .call_id
                .as_deref(),
            Some("array-call")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "Wall time: 1 second\n\ncomplete evidence"
        );
    }

    #[test]
    fn retains_native_web_search_actions() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rollout.jsonl");
        std::fs::write(&path, concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"web-test\"}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"web_search_call\",\"id\":\"ws-test\",\"status\":\"completed\",\"action\":{\"type\":\"search\",\"query\":\"session evidence\"}}}\n"
        )).unwrap();
        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 1);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::ToolCall
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0]
                .label
                .as_deref(),
            Some("web_search")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0]
                .call_id
                .as_deref(),
            Some("ws-test")
        );
        assert!(crate::agents::test_session(session.clone()).blocks[0]
            .text
            .contains("session evidence"));
    }

    #[test]
    fn parses_codex_rollout_messages_and_tools() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"timestamp":"2026-04-27T00:00:00Z","type":"session_meta","payload":{"id":"abc","cwd":"C:\\repo"}}
{"timestamp":"2026-04-27T00:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}}
{"timestamp":"2026-04-27T00:00:02Z","type":"response_item","payload":{"type":"function_call","name":"shell_command","arguments":"{\"command\":\"echo hi\"}"}}
{"timestamp":"2026-04-27T00:00:03Z","type":"response_item","payload":{"type":"function_call_output","output":"hi"}}
{"timestamp":"2026-04-27T00:00:04Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"done"}]}}
"#,
        )
        .unwrap();

        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        assert_eq!(session.id.as_deref(), Some("abc"));
        assert_eq!(session.cwd.as_deref(), Some("C:\\repo"));
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 4);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::User
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].kind,
            AgentBlockKind::ToolCall
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].kind,
            AgentBlockKind::ToolOutput
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[3].kind,
            AgentBlockKind::Assistant
        );
    }

    #[test]
    fn parses_codex_custom_tool_calls() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"timestamp":"2026-04-27T00:00:00Z","type":"session_meta","payload":{"id":"abc","cwd":"C:\\repo"}}
{"timestamp":"2026-04-27T00:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"edit it"}]}}
{"timestamp":"2026-04-27T00:00:02Z","type":"response_item","payload":{"type":"custom_tool_call","id":"ctc_1","status":"completed","call_id":"call_1","name":"apply_patch","input":"*** Begin Patch\n*** Update File: a.rs\n@@\n-old\n+new\n"}}
{"timestamp":"2026-04-27T00:00:03Z","type":"response_item","payload":{"type":"custom_tool_call_output","id":"ctco_1","call_id":"call_1","output":[{"type":"input_text","text":"Patch applied"}]}}
{"timestamp":"2026-04-27T00:00:04Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"done"}]}}
"#,
        )
        .unwrap();

        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 4);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].kind,
            AgentBlockKind::ToolCall
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1]
                .label
                .as_deref(),
            Some("apply_patch")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1]
                .call_id
                .as_deref(),
            Some("call_1")
        );
        assert!(crate::agents::test_session(session.clone()).blocks[1]
            .text
            .contains("*** Begin Patch"));
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].kind,
            AgentBlockKind::ToolOutput
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2]
                .call_id
                .as_deref(),
            Some("call_1")
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].text,
            "Patch applied"
        );
    }

    #[test]
    fn filters_injected_user_envelopes_and_keeps_skill_wrapper() {
        let dir = tempfile::tempdir().expect("test tempdir");
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"timestamp":"2026-04-27T00:00:00Z","type":"session_meta","payload":{"id":"abc","cwd":"C:\\repo"}}
{"timestamp":"2026-04-27T00:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<codex_internal_context source=\"goal\">\n<objective>ship it</objective>\n</codex_internal_context>"}]}}
{"timestamp":"2026-04-27T00:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<turn_aborted/>"}]}}
{"timestamp":"2026-04-27T00:00:03Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<image>"}]}}
{"timestamp":"2026-04-27T00:00:04Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<image name=\"[Image #1]\">"}]}}
{"timestamp":"2026-04-27T00:00:05Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<subagent_notification>\n<task-id>1</task-id>\n</subagent_notification>"}]}}
{"timestamp":"2026-04-27T00:00:06Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<user_action>scrolled</user_action>"}]}}
{"timestamp":"2026-04-27T00:00:07Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<skill>\n<name>skill-installer</name>\n<path>C:\\skills\\SKILL.md</path>\n---\nbody text\n</skill>"}]}}
{"timestamp":"2026-04-27T00:00:08Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"real question"}]}}
{"timestamp":"2026-04-27T00:00:09Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"answer"}]}}
"#,
        )
        .expect("write test session log");

        let session =
            crate::agents::test_parse(AgentProvider::Codex, &path).expect("parse test session");

        // Injected envelopes never become dialogue; the bare `<skill>` wrapper
        // becomes a labeled skill block.
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 3);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::Skill
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0]
                .label
                .as_deref(),
            Some("skill-installer")
        );
        assert!(crate::agents::test_session(session.clone()).blocks[0]
            .text
            .starts_with("---\nbody text"));
        assert!(!crate::agents::test_session(session.clone()).blocks[0]
            .text
            .contains("SKILL.md"));
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "real question"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].text,
            "answer"
        );

        let records = crate::record::WorkRecord::chat_turns(AgentProvider::Codex, &session);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].input_text().as_deref(), Some("real question"));
    }

    #[test]
    fn unclosed_skill_wrapper_stays_user_dialogue() {
        let dir = tempfile::tempdir().expect("test tempdir");
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            concat!(
                r#"{"timestamp":"2026-04-27T00:00:00Z","type":"session_meta","payload":{"id":"abc","cwd":"C:\\repo"}}"#,
                "\n",
                r#"{"timestamp":"2026-04-27T00:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<skill>\n<name>half</name>\nstarted reading the skill doc but never"}]}}"#,
                "\n",
            ),
        )
        .expect("write test session log");

        let session =
            crate::agents::test_parse(AgentProvider::Codex, &path).expect("parse test session");

        // A truncated wrapper is user text, not a Codex skill expansion:
        // reclassifying it would swallow real dialogue into a Skill block.
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 1);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::User
        );
        assert!(crate::agents::test_session(session.clone()).blocks[0]
            .text
            .starts_with("<skill>"));
    }

    #[test]
    fn selects_last_turn_without_tool_noise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"session_meta","payload":{"id":"abc"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"first"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"old"}]}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"second"}]}}
{"type":"response_item","payload":{"type":"function_call_output","output":"debug"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"new"}]}}
"#,
        )
        .unwrap();
        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        let blocks = select_blocks(&session, AgentSelection::LastTurn);

        // Last turn keeps structural blocks (tool output between user and assistant).
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].text, "second");
        assert_eq!(blocks[0].kind, AgentBlockKind::User);
        assert_eq!(blocks[1].kind, AgentBlockKind::ToolOutput);
        assert_eq!(blocks[2].text, "new");
        assert_eq!(blocks[2].kind, AgentBlockKind::Assistant);
        // The tool output block keeps its payload; "unknown result" is the
        // default label the structure marker derives from a bare output.
        assert!(blocks[1].text.contains("debug"));
    }

    #[test]
    fn preserves_commentary_and_selects_latest_assistant_answer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"session_meta","payload":{"id":"abc"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"copy the answer"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","phase":"commentary","content":[{"text":"working update"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"real answer"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","phase":"commentary","content":[{"text":"trailing progress"}]}}
"#,
        )
        .unwrap();
        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        let blocks = select_blocks(&session, AgentSelection::LastAssistant);

        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 4);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "working update"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1]
                .label
                .as_deref(),
            Some("commentary")
        );
        assert_eq!(blocks[0].text, "real answer");
        let records = crate::record::WorkRecord::chat_turns(AgentProvider::Codex, &session);
        assert!(records[0].parts.iter().any(|part| matches!(
            &part.body, crate::record::WorkPartBody::Message { label: Some(label), .. }
            if label == "commentary"
        )));
    }

    /// Both event-only answers and commentary-only sessions need phase-aware selection.
    #[test]
    fn last_assistant_excludes_event_commentary_and_commentary_only_sessions() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rollout.jsonl");
        let progress = json!({"type":"event_msg","payload":{"type":"agent_message","phase":"commentary","message":"still working"}});
        let answer = json!({"type":"event_msg","payload":{"type":"agent_message","phase":"final_answer","message":"final answer"}});
        for events in [format!("{progress}\n"), format!("{answer}\n{progress}\n")] {
            std::fs::write(&path, events).unwrap();
            let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();
            let all = select_blocks(&session, AgentSelection::All);
            assert_eq!(all.last().unwrap().label.as_deref(), Some("commentary"));
            let selected = select_blocks(&session, AgentSelection::LastAssistant);
            if all.len() == 1 {
                assert!(selected.is_empty());
            } else {
                assert_eq!(selected[0].text, "final answer");
                assert_eq!(selected[0].label.as_deref(), Some("final_answer"));
            }
        }
    }

    #[test]
    fn strips_trailing_memory_citation_from_codex_assistant_messages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"session_meta","payload":{"id":"abc"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"real answer\n\n<oai-mem-citation>\n<citation_entries>\nMEMORY.md:1-2|note=[x]\n</citation_entries>\n<rollout_ids>\n019e0390-a9b5-77d3-9a0c-d5993240de06\n</rollout_ids>\n</oai-mem-citation>\n"}]}}
"#,
        )
        .unwrap();

        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 1);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "real answer"
        );
    }

    #[test]
    fn keeps_non_trailing_memory_citation_text_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"session_meta","payload":{"id":"abc"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"example <oai-mem-citation> literal </oai-mem-citation> text"}]}}
"#,
        )
        .unwrap();

        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "example <oai-mem-citation> literal </oai-mem-citation> text"
        );
    }

    #[test]
    fn find_current_session_prefers_codex_thread_id_over_cwd_match() {
        let _guard = env_lock();
        let temp = tempfile::tempdir().unwrap();
        let codex_home = temp.path().join("codex-home");
        let sessions_dir = codex_home
            .join("sessions")
            .join("2026")
            .join("05")
            .join("07");
        std::fs::create_dir_all(&sessions_dir).unwrap();

        let cwd_match = temp.path().join("cwd-match");
        let thread_match = temp.path().join("thread-match");
        std::fs::create_dir_all(&cwd_match).unwrap();
        std::fs::create_dir_all(&thread_match).unwrap();

        let cwd_session = sessions_dir.join("rollout-cwd.jsonl");
        std::fs::write(
            &cwd_session,
            format!(
                "{}\n",
                serde_json::to_string(&json!({
                    "type": "session_meta",
                    "payload": { "id": "cwd-session", "cwd": cwd_match }
                }))
                .unwrap()
            ),
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(5));

        let thread_session = sessions_dir.join("rollout-thread.jsonl");
        std::fs::write(
            &thread_session,
            format!(
                "{}\n",
                serde_json::to_string(&json!({
                    "type": "session_meta",
                    "payload": { "id": "thread-session", "cwd": thread_match }
                }))
                .unwrap()
            ),
        )
        .unwrap();

        let previous_codex_home = env::var_os("CODEX_HOME");
        let previous_thread_id = env::var_os("CODEX_THREAD_ID");
        let previous_data_dir = env::var_os("SIVTR_HOME");
        env::set_var("CODEX_HOME", &codex_home);
        env::set_var("CODEX_THREAD_ID", "thread-session");
        env::set_var("SIVTR_HOME", temp.path().join("data"));

        let resolved =
            crate::agents::profile::find_current_session(AgentProvider::Codex, &cwd_match).unwrap();
        env::remove_var("CODEX_THREAD_ID");
        let inferred =
            crate::agents::profile::find_current_session(AgentProvider::Codex, &cwd_match).unwrap();
        let missing = crate::agents::profile::find_current_session(
            AgentProvider::Codex,
            &temp.path().join("unrelated"),
        )
        .unwrap();

        match previous_codex_home {
            Some(value) => env::set_var("CODEX_HOME", value),
            None => env::remove_var("CODEX_HOME"),
        }
        match previous_thread_id {
            Some(value) => env::set_var("CODEX_THREAD_ID", value),
            None => env::remove_var("CODEX_THREAD_ID"),
        }
        match previous_data_dir {
            Some(value) => env::set_var("SIVTR_HOME", value),
            None => env::remove_var("SIVTR_HOME"),
        }

        assert_eq!(resolved, Some(thread_session));
        assert_eq!(inferred, Some(cwd_session));
        assert_eq!(missing, None);
    }

    #[test]
    fn parses_session_when_last_json_line_is_still_incomplete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"session_meta","payload":{"id":"abc","cwd":"/tmp/repo"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"hello"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"done"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"partial"#,
        )
        .unwrap();

        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        assert_eq!(session.id.as_deref(), Some("abc"));
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 2);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "hello"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "done"
        );
    }

    #[test]
    fn falls_back_to_event_messages_when_response_items_are_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"session_meta","payload":{"id":"abc","cwd":"/tmp/repo"}}
{"type":"event_msg","payload":{"type":"user_message","message":"hello from event"}}
{"type":"event_msg","payload":{"type":"agent_message","phase":"commentary","message":"working"}}
{"type":"event_msg","payload":{"type":"agent_message","phase":"final_answer","message":"done from event"}}
"#,
        )
        .unwrap();

        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        assert_eq!(session.id.as_deref(), Some("abc"));
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 3);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].kind,
            AgentBlockKind::User
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "hello from event"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].kind,
            AgentBlockKind::Assistant
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "working"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[2].text,
            "done from event"
        );
    }

    #[test]
    fn response_items_remain_primary_over_event_messages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"session_meta","payload":{"id":"abc"}}
{"type":"event_msg","payload":{"type":"user_message","message":"event user"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"response user"}]}}
{"type":"event_msg","payload":{"type":"agent_message","phase":"final_answer","message":"event answer"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"response answer"}]}}
"#,
        )
        .unwrap();

        let session = crate::agents::test_parse(AgentProvider::Codex, &path).unwrap();

        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 2);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "response user"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "response answer"
        );
    }
}
