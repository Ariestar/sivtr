//! Generic ACP capture.
//!
//! `sivtr acp proxy` records every `session/update` notification into
//! `<SIVTR_HOME>/acp/<session>/updates.jsonl` plus a small `summary.json`.
//! This module owns the one ACP decoder used by that store and by Grok's
//! `updates.jsonl` envelope.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::Value;

use crate::agents::events::NormalizedEvent;
use crate::agents::{
    filter_sessions_by_workspace, AgentBlockKind, AgentProvider, SessionInfo, SessionListing,
};

const UPDATES_FILE: &str = "updates.jsonl";
const SUMMARY_FILE: &str = "summary.json";

pub fn store_dir() -> PathBuf {
    crate::workspace::home_dir().join("acp")
}

fn session_dir(session_id: &str) -> PathBuf {
    store_dir().join(encode_session_id(session_id))
}

fn updates_path(session_id: &str) -> PathBuf {
    session_dir(session_id).join(UPDATES_FILE)
}

/// Persist one raw ACP `session/update` notification.
pub fn record_update(
    session_id: &str,
    line: &str,
    cwd: Option<&str>,
    title: Option<&str>,
) -> Result<()> {
    let directory = session_dir(session_id);
    fs::create_dir_all(&directory)
        .with_context(|| format!("failed to create {}", directory.display()))?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(updates_path(session_id))
        .with_context(|| format!("failed to open {}", updates_path(session_id).display()))?;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")?;
    if !directory.join(SUMMARY_FILE).exists() {
        write_summary(session_id, title, cwd)?;
    }
    Ok(())
}

/// Create or update the session summary. Missing fields keep their old value.
pub fn write_summary(session_id: &str, title: Option<&str>, cwd: Option<&str>) -> Result<()> {
    let directory = session_dir(session_id);
    fs::create_dir_all(&directory)
        .with_context(|| format!("failed to create {}", directory.display()))?;
    let path = directory.join(SUMMARY_FILE);
    let mut value = fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_else(|| {
            serde_json::json!({
                "session_id": session_id,
                "title": null,
                "cwd": null,
            })
        });
    if let Some(title) = title.filter(|value| !value.trim().is_empty()) {
        value["title"] = Value::String(title.to_string());
    }
    if let Some(cwd) = cwd.filter(|value| !value.trim().is_empty()) {
        value["cwd"] = Value::String(cwd.to_string());
    }
    value["updated_at"] = Value::String(chrono::Utc::now().to_rfc3339());
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(&value)?)?;
    fs::rename(&temporary, &path).with_context(|| format!("failed to replace {}", path.display()))
}

fn encode_session_id(session_id: &str) -> String {
    session_id
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
        .replace('\\', "%5C")
}

fn decode_session_id(value: &str) -> Result<String> {
    let bytes = value.as_bytes();
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            output.push(bytes[index] as char);
            index += 1;
            continue;
        }
        let hex = value
            .get(index + 1..index + 3)
            .with_context(|| format!("invalid ACP session id escape in `{value}`"))?;
        let byte = u8::from_str_radix(hex, 16)
            .with_context(|| format!("invalid ACP session id escape in `{value}`"))?;
        output.push(match byte {
            b':' => ':',
            b'/' => '/',
            b'\\' => '\\',
            b'%' => '%',
            _ => anyhow::bail!("unsupported ACP session id escape `%{hex}`"),
        });
        index += 3;
    }
    Ok(output)
}

fn read_summary(path: &Path) -> (Option<String>, Option<String>) {
    let Some(text) = fs::read_to_string(path.join(SUMMARY_FILE)).ok() else {
        return (None, None);
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return (None, None);
    };
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string);
    let cwd = value
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string);
    (title, cwd)
}

pub(crate) fn list_transcripts(
    _provider: AgentProvider,
    cwd: Option<&Path>,
) -> Result<SessionListing> {
    list_at(&store_dir(), cwd)
}

pub(crate) fn list_at(root: &Path, cwd: Option<&Path>) -> Result<SessionListing> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), Vec::new()));
        }
        Err(error) => {
            return Err(error).with_context(|| format!("failed to read {}", root.display()))
        }
    };
    let mut sessions = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("failed to read {}", root.display()))?;
        let directory = entry.path();
        if !directory.is_dir() {
            continue;
        }
        let updates = directory.join(UPDATES_FILE);
        if !updates.exists() {
            continue;
        }
        let Some(name) = directory.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        let Ok(session_id) = decode_session_id(name) else {
            continue;
        };
        let (title, session_cwd) = read_summary(&directory);
        let modified = updates
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .unwrap_or(UNIX_EPOCH);
        sessions.push(SessionInfo {
            path: updates.clone(),
            physical_path: Some(updates),
            id: Some(session_id),
            cwd: session_cwd,
            title,
            modified,
        });
    }
    Ok((filter_sessions_by_workspace(sessions, cwd), Vec::new()))
}

/// Decode only complete lines after `offset`, leaving a trailing partial line
/// for the next pass. Returns the draft and the last byte offset that completed
/// a WorkRecord turn; events after that boundary stay pending for the next
/// sync instead of being skipped by the cursor.
pub(crate) fn decode_updates_from(
    path: &Path,
    offset: u64,
) -> Result<(crate::agents::AgentDraft, u64)> {
    let bytes = fs::read(path).with_context(|| format!("failed to read {}", path.display()))?;
    let start = if offset as usize <= bytes.len() {
        offset as usize
    } else {
        0
    };
    let slice = &bytes[start..];
    let consumed = slice
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let Some(directory) = path.parent() else {
        anyhow::bail!("ACP update path `{}` has no parent", path.display());
    };
    let Some(name) = directory.file_name().and_then(|value| value.to_str()) else {
        anyhow::bail!("ACP update path `{}` has no session id", path.display());
    };
    let session_id = decode_session_id(name)?;
    let (title, cwd) = read_summary(directory);
    let text = std::str::from_utf8(&slice[..consumed]).context("ACP updates are not UTF-8")?;
    let mut decoder = AcpDecoder::new(path.to_path_buf());
    decoder.set_meta(Some(session_id), title, cwd);
    let mut line_offset = start as u64;
    let mut event_spans: Vec<(u64, u64)> = Vec::new();
    for line in text.split_inclusive('\n') {
        if !line.ends_with('\n') {
            break;
        }
        let line_start = line_offset;
        line_offset += line.len() as u64;
        let line = line.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(line)
            .with_context(|| format!("invalid ACP update in {}", path.display()))?;
        let before = decoder.draft.events.len();
        decoder.apply(&value);
        for _ in before..decoder.draft.events.len() {
            event_spans.push((line_start, line_offset));
        }
    }
    let (committed, boundary) = committed_prefix(&decoder.draft.events, &event_spans, start as u64);
    decoder.draft.events.truncate(committed);
    Ok((decoder.finish(), boundary))
}

/// Split the decoded events into a committed prefix and a pending tail. The
/// committed prefix is the part of the transcript whose complete turns are
/// stored by sync; the returned boundary is the byte offset sync persists as
/// the cursor, so records and cursor always describe the same prefix.
fn committed_prefix(events: &[NormalizedEvent], spans: &[(u64, u64)], start: u64) -> (usize, u64) {
    let Some(last_real) = events
        .iter()
        .rposition(|event| !matches!(event, NormalizedEvent::TurnEnd { .. }))
    else {
        return (0, start);
    };
    let marker_start = last_real + 1;
    let trailing_markers = marker_start < events.len();
    if matches!(events[last_real], NormalizedEvent::UserText { .. }) {
        let mut run_start = last_real;
        while run_start > 0 && matches!(events[run_start - 1], NormalizedEvent::UserText { .. }) {
            run_start -= 1;
        }
        // A trailing user run is pending when no assistant reply closed an
        // earlier turn; a new user after a reply starts the next pending turn.
        if events[..run_start]
            .iter()
            .any(|event| matches!(event, NormalizedEvent::AssistantText { .. }))
        {
            return (run_start, spans[run_start].0);
        }
        return (0, start);
    }
    let last_assistant = events[..=last_real]
        .iter()
        .rposition(|event| matches!(event, NormalizedEvent::AssistantText { .. }));
    if let Some(assistant) = last_assistant {
        if let Some(next_user) = events[assistant + 1..=last_real]
            .iter()
            .position(|event| matches!(event, NormalizedEvent::UserText { .. }))
        {
            let pending = assistant + 1 + next_user;
            return (pending, spans[pending].0);
        }
        if trailing_markers {
            return (marker_start, spans[marker_start].0);
        }
        return (events.len(), spans[last_real].1);
    }
    if trailing_markers {
        // A turn marker closes the preceding tool/thinking-only turn, but the
        // marker itself stays pending so it is re-read with the next turn.
        return (marker_start, spans[marker_start].0);
    }
    (0, start)
}

pub(crate) fn decode_transcript(
    _provider: AgentProvider,
    path: &Path,
) -> Result<crate::agents::AgentDraft> {
    let Some(directory) = path.parent() else {
        anyhow::bail!("ACP update path `{}` has no parent", path.display());
    };
    let Some(name) = directory.file_name().and_then(|value| value.to_str()) else {
        anyhow::bail!("ACP update path `{}` has no session id", path.display());
    };
    let session_id = decode_session_id(name)?;
    let (title, cwd) = read_summary(directory);
    let text =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    parse_updates_text(path, &session_id, title, cwd, &text)
}

/// Decode one ACP update stream (raw JSON-RPC lines or Grok's envelope lines).
pub(crate) fn parse_updates_text(
    path: &Path,
    session_id: &str,
    title: Option<String>,
    cwd: Option<String>,
    text: &str,
) -> Result<crate::agents::AgentDraft> {
    let mut decoder = AcpDecoder::new(path.to_path_buf());
    decoder.set_meta(Some(session_id.to_string()), title, cwd);
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: Value = serde_json::from_str(line)
            .with_context(|| format!("invalid ACP update in {}", path.display()))?;
        decoder.apply(&value);
    }
    Ok(decoder.finish())
}

/// The single ACP decoder. It accepts a raw `session/update` notification or
/// the same object wrapped in Grok's `{"params": {"update": ...}}` envelope.
pub(crate) struct AcpDecoder {
    draft: crate::agents::AgentDraft,
    tool_names: HashMap<String, String>,
    timestamp: Option<String>,
}

impl AcpDecoder {
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            draft: crate::agents::AgentDraft::at(path),
            tool_names: HashMap::new(),
            timestamp: None,
        }
    }

    pub(crate) fn set_meta(
        &mut self,
        id: Option<String>,
        title: Option<String>,
        cwd: Option<String>,
    ) {
        if id.is_some() {
            self.draft.id = id;
        }
        if title.is_some() {
            self.draft.title = title;
        }
        if cwd.is_some() {
            self.draft.cwd = cwd;
        }
    }

    pub(crate) fn apply(&mut self, value: &Value) {
        let Some(update) = value.get("params").and_then(|params| params.get("update")) else {
            return;
        };
        self.timestamp = event_timestamp(value);
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("user_message_chunk") => self.text(AgentBlockKind::User, update),
            Some("agent_message_chunk") => self.text(AgentBlockKind::Assistant, update),
            Some("agent_thought_chunk") => self.text(AgentBlockKind::Thinking, update),
            Some("tool_call") => self.tool_call(update),
            Some("tool_call_update") => self.tool_update(update),
            Some("turn_completed") => self
                .draft
                .events
                .push(NormalizedEvent::TurnEnd { timestamp: None }),
            _ => {}
        }
    }

    pub(crate) fn finish(self) -> crate::agents::AgentDraft {
        self.draft
    }

    fn text(&mut self, kind: AgentBlockKind, update: &Value) {
        let text = chunk_text(update);
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let timestamp = self.timestamp.clone();
        let event = match kind {
            AgentBlockKind::User => NormalizedEvent::UserText {
                text: text.to_string(),
                timestamp,
            },
            AgentBlockKind::Assistant => NormalizedEvent::AssistantText {
                text: text.to_string(),
                timestamp,
            },
            AgentBlockKind::Thinking => NormalizedEvent::Thinking {
                text: text.to_string(),
                timestamp,
            },
            _ => return,
        };
        self.draft.events.push(event);
    }

    fn tool_call(&mut self, update: &Value) {
        let tool_call_id = update.get("toolCallId").and_then(Value::as_str);
        let name = update
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                update
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .or_else(|| {
                update
                    .get("_meta")
                    .and_then(|meta| meta.get("x.ai/tool"))
                    .and_then(|tool| tool.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "tool".to_string());
        if let Some(id) = tool_call_id {
            self.tool_names.insert(id.to_string(), name.clone());
        }
        let arguments = update
            .get("rawInput")
            .map(pretty_json)
            .unwrap_or_else(|| pretty_json(update));
        self.draft.events.push(NormalizedEvent::ToolCall {
            id: tool_call_id.map(str::to_string),
            label: Some(name),
            input: arguments,
            timestamp: self.timestamp.clone(),
        });
    }

    fn tool_update(&mut self, update: &Value) {
        if !matches!(
            update.get("status").and_then(Value::as_str),
            Some("completed" | "failed")
        ) {
            return;
        }
        let text = tool_result_text(update);
        if text.trim().is_empty() {
            return;
        }
        let raw_type = update
            .get("rawOutput")
            .and_then(|raw| raw.get("type"))
            .and_then(Value::as_str);
        let (text, start_line) = match raw_type {
            Some("ReadFile") => match strip_read_gutter(&text) {
                Some((start, clean)) => (clean, Some(start)),
                None => (text, None),
            },
            Some("GrepSearch") => (strip_workspace_envelope(&text), None),
            _ => (text, None),
        };
        let tool_call_id = update.get("toolCallId").and_then(Value::as_str);
        let name = tool_call_id.and_then(|id| self.tool_names.get(id)).cloned();
        self.draft.events.push(NormalizedEvent::ToolResult {
            id: tool_call_id.map(str::to_string),
            label: name,
            output: text,
            timestamp: self.timestamp.clone(),
            start_line,
        });
    }
}
/// Text of a message/thought chunk: `content.text` (or array of text items).
fn chunk_text(update: &Value) -> String {
    match update.get("content").unwrap_or(&Value::Null) {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| {
                item.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("Text").and_then(Value::as_str))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other
            .get("text")
            .and_then(Value::as_str)
            .or_else(|| other.get("Text").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string(),
    }
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// Text of a tool result: the raw output body per the tool's own shape
/// (`rawOutput.type` dispatches to the field grok build wrote), byte arrays
/// decoded as UTF-8, unknown shapes kept verbatim. `content[].content.text`
/// only backs up events without a `rawOutput`.
fn tool_result_text(update: &Value) -> String {
    if let Some(text) = update
        .get("rawOutput")
        .map(tool_raw_output_text)
        .filter(|text| !text.trim().is_empty())
    {
        return text;
    }
    if let Some(items) = update.get("content").and_then(Value::as_array) {
        let text = items
            .iter()
            .filter_map(|item| {
                item.get("content")
                    .and_then(|content| content.get("text"))
                    .and_then(Value::as_str)
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !text.trim().is_empty() {
            return text;
        }
    }
    update
        .get("content")
        .map(crate::agents::extract_content_text)
        .unwrap_or_default()
}

fn tool_raw_output_text(raw: &Value) -> String {
    let body = match raw.get("type").and_then(Value::as_str) {
        Some("GrepSearch") => raw.get("stdout"),
        Some("Bash") => raw.get("output"),
        Some("ReadFile") => raw.get("FileContent").and_then(|v| v.get("content")),
        Some("ListDir") => raw.get("Content").and_then(|v| v.get("content")),
        Some("TaskOutput") => raw.get("Result").and_then(|v| v.get("output")),
        _ => None,
    };
    if let Some(body) = body {
        return match body {
            Value::String(text) => text.trim().to_string(),
            Value::Array(bytes) => String::from_utf8_lossy(
                &bytes
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|byte| byte as u8)
                    .collect::<Vec<_>>(),
            )
            .trim()
            .to_string(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        };
    }
    serde_json::to_string_pretty(raw).unwrap_or_default()
}

fn strip_read_gutter(text: &str) -> Option<(u64, String)> {
    let mut lines = text.lines();
    let first = lines.next()?;
    let (num, rest) = first.split_once('→')?;
    let start = num.trim().parse::<u64>().ok()?;
    let mut out = vec![strip_gutter_space(rest)];
    for line in lines {
        match line.split_once('→') {
            Some((num, rest)) if num.trim().parse::<u64>().is_ok() => {
                out.push(strip_gutter_space(rest));
            }
            _ => out.push(line.to_string()),
        }
    }
    Some((start, out.join("\n")))
}

fn strip_gutter_space(rest: &str) -> String {
    rest.strip_prefix(' ').unwrap_or(rest).to_string()
}

fn strip_workspace_envelope(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("<workspace_result"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn event_timestamp(value: &Value) -> Option<String> {
    let millis = value
        .get("params")
        .and_then(|params| params.get("_meta"))
        .and_then(|meta| meta.get("agentTimestampMs"))
        .and_then(Value::as_i64);
    if let Some(millis) = millis {
        return Some(rfc3339_from_millis(millis));
    }
    if let Some(timestamp) = value.get("timestamp").and_then(Value::as_i64) {
        return Some(rfc3339_from_millis(timestamp.saturating_mul(1000)));
    }
    value
        .get("params")
        .and_then(|params| params.get("update"))
        .and_then(|update| update.get("timestamp"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn rfc3339_from_millis(millis: i64) -> String {
    let time = UNIX_EPOCH + Duration::from_millis(millis.max(0) as u64);
    let dt: chrono::DateTime<chrono::Utc> = time.into();
    dt.to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::AcpDecoder;
    use crate::agents::AgentBlockKind;
    use serde_json::Value;
    use std::io::Write;

    fn update(session_update: &str, text: &str) -> Value {
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "s1",
                "_meta": { "agentTimestampMs": 1_000_000 },
                "update": {
                    "sessionUpdate": session_update,
                    "content": { "type": "text", "text": text }
                }
            }
        })
    }

    #[test]
    fn raw_and_grok_envelopes_produce_the_same_blocks() {
        let raw = format!(
            "{}\n{}\n",
            update("user_message_chunk", "hi"),
            update("agent_message_chunk", "hello")
        );
        // Grok's updates.jsonl wraps the same notification in params.update
        // without the jsonrpc/method fields.
        let grok = format!(
            "{}\n{}\n",
            serde_json::json!({"params": update("user_message_chunk", "hi")["params"].clone()}),
            serde_json::json!({"params": update("agent_message_chunk", "hello")["params"].clone()})
        );
        let a = crate::agents::test_parse_updates("updates.jsonl".as_ref(), "s1", None, None, &raw)
            .unwrap();
        let b =
            crate::agents::test_parse_updates("updates.jsonl".as_ref(), "s1", None, None, &grok)
                .unwrap();
        let kinds: Vec<_> = crate::agents::test_session(a.clone())
            .blocks
            .iter()
            .map(|block| block.kind)
            .collect();
        assert_eq!(kinds, vec![AgentBlockKind::User, AgentBlockKind::Assistant]);
        assert_eq!(
            crate::agents::test_session(a.clone()).blocks,
            crate::agents::test_session(b.clone()).blocks
        );
        assert_eq!(a.title, b.title);
        assert_eq!(a.cwd, b.cwd);
        let expected = chrono::DateTime::<chrono::Utc>::from(
            std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_000_000),
        )
        .to_rfc3339();
        assert_eq!(a.blocks[0].timestamp.as_deref(), Some(expected.as_str()));
        assert_eq!(a.blocks[1].timestamp.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn assembles_text_and_tool_updates() {
        let lines = [
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"hi"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"bash","rawInput":{"cmd":"ls"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","content":[{"type":"text","text":"file"}]}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"done"}}}}"#,
        ];
        let mut decoder = AcpDecoder::new("updates.jsonl");
        for line in lines {
            decoder.apply(&serde_json::from_str(line).unwrap());
        }
        let session = decoder.finish();
        let kinds: Vec<_> = crate::agents::test_session(session.clone())
            .blocks
            .iter()
            .map(|block| block.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                AgentBlockKind::User,
                AgentBlockKind::Assistant,
                AgentBlockKind::ToolCall,
                AgentBlockKind::ToolOutput,
                AgentBlockKind::Assistant,
            ]
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "hi"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "hello"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[3].text,
            "file"
        );
    }

    fn write_updates(lines: &[String]) -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().expect("create temporary directory");
        let session = directory.path().join("acp").join("s1");
        std::fs::create_dir_all(&session).expect("create ACP session directory");
        let path = session.join("updates.jsonl");
        std::fs::write(&path, format!("{}\n", lines.join("\n"))).expect("write updates");
        (directory, path)
    }

    fn update_line(kind: &str, text: &str) -> String {
        serde_json::to_string(&update(kind, text)).expect("serialize update")
    }

    #[test]
    fn incremental_decode_keeps_records_and_cursor_on_the_same_prefix() {
        let lines = vec![
            update_line("user_message_chunk", "first"),
            String::new(),
            update_line("agent_thought_chunk", "wait"),
            update_line("user_message_chunk", "second"),
            update_line("agent_message_chunk", "reply"),
        ];
        let (_directory, path) = write_updates(&lines);
        let length = std::fs::metadata(&path).expect("stat updates").len();

        let (draft, boundary) = super::decode_updates_from(&path, 0).expect("decode updates");
        assert_eq!(
            boundary, length,
            "a completed turn commits the whole prefix"
        );
        let session = draft.assemble();
        let records =
            crate::record::WorkRecord::chat_turns(crate::agents::AgentProvider::Acp, &session);
        assert_eq!(records.len(), 1);
        let input = records[0].input_text().unwrap_or_default();
        assert!(input.contains("first"), "{input}");
        assert!(input.contains("second"), "{input}");
        let output = records[0].output_text().unwrap_or_default();
        assert!(output.contains("reply"), "{output}");

        let (draft, next_boundary) =
            super::decode_updates_from(&path, boundary).expect("decode after boundary");
        assert!(draft.events.is_empty(), "the cursor consumed every event");
        assert_eq!(next_boundary, boundary);
    }

    #[test]
    fn pending_trailing_user_stays_pending_for_the_next_pass() {
        let first = update_line("user_message_chunk", "first");
        let reply = update_line("agent_message_chunk", "reply");
        let second = update_line("user_message_chunk", "second");
        let reply2 = update_line("agent_message_chunk", "reply2");
        let (_directory, path) = write_updates(&[first.clone(), reply.clone(), second.clone()]);
        let committed = (first.len() + reply.len() + 2) as u64;

        let (draft, boundary) = super::decode_updates_from(&path, 0).expect("decode pending user");
        assert_eq!(boundary, committed);
        let records = crate::record::WorkRecord::chat_turns(
            crate::agents::AgentProvider::Acp,
            &draft.assemble(),
        );
        assert_eq!(records.len(), 1);
        assert!(records[0]
            .input_text()
            .unwrap_or_default()
            .contains("first"));
        assert!(!records[0]
            .input_text()
            .unwrap_or_default()
            .contains("second"));

        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open updates for append")
            .write_all(format!("{reply2}\n").as_bytes())
            .expect("append reply");
        let (draft, boundary) =
            super::decode_updates_from(&path, boundary).expect("decode completed turn");
        let records = crate::record::WorkRecord::chat_turns(
            crate::agents::AgentProvider::Acp,
            &draft.assemble(),
        );
        assert_eq!(records.len(), 1);
        assert!(records[0]
            .input_text()
            .unwrap_or_default()
            .contains("second"));
        assert!(records[0]
            .output_text()
            .unwrap_or_default()
            .contains("reply2"));
        assert_eq!(
            boundary,
            std::fs::metadata(&path).expect("stat updates").len()
        );
    }
}
