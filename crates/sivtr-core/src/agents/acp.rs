//! Generic ACP capture.
//!
//! `sivtr acp proxy` records every `session/update` notification into
//! `<SIVTR_HOME>/acp/<session>/updates.jsonl` plus a small `summary.json`.
//! This provider reads that store, so any ACP agent captured through the proxy
//! appears next to the native providers.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::Value;

use crate::agents::{
    extract_content_text, filter_sessions_by_workspace, pretty_json_value, push_block,
    push_tool_block, AgentBlockKind, AgentProvider, AgentSession, SessionInfo, SessionListing,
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

pub(crate) fn list_outcome(_provider: AgentProvider, cwd: Option<&Path>) -> Result<SessionListing> {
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

pub(crate) fn parse_file(_provider: AgentProvider, path: &Path) -> Result<AgentSession> {
    let Some(directory) = path.parent() else {
        anyhow::bail!("ACP update path `{}` has no parent", path.display());
    };
    let Some(name) = directory.file_name().and_then(|value| value.to_str()) else {
        anyhow::bail!("ACP update path `{}` has no session id", path.display());
    };
    let session_id = decode_session_id(name)?;
    let (title, cwd) = read_summary(directory);
    let mut session = AgentSession {
        path: path.to_path_buf(),
        id: Some(session_id.clone()),
        cwd,
        title,
        blocks: Vec::new(),
    };
    let text =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    let mut parser = AcpParser::default();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: Value = serde_json::from_str(line)
            .with_context(|| format!("invalid ACP update in {}", path.display()))?;
        parser.apply(&mut session, &value);
    }
    parser.flush(&mut session);
    Ok(session)
}

/// Assembles standard `session/update` notifications into blocks.
#[derive(Default)]
struct AcpParser {
    segments: Vec<(AgentBlockKind, String, Option<String>)>,
    tool_names: HashMap<String, String>,
    timestamp: Option<String>,
}

impl AcpParser {
    fn apply(&mut self, session: &mut AgentSession, value: &Value) {
        let Some(params) = value.get("params") else {
            return;
        };
        let Some(update) = params.get("update") else {
            return;
        };
        self.timestamp = update
            .get("timestamp")
            .or_else(|| params.get("timestamp"))
            .and_then(Value::as_str)
            .map(str::to_string);
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("user_message_chunk") => {
                self.flush(session);
                self.append(AgentBlockKind::User, update);
            }
            Some("agent_message_chunk") => {
                self.flush_user(session);
                self.append(AgentBlockKind::Assistant, update);
            }
            Some("agent_thought_chunk") => {
                self.flush_user(session);
                self.append(AgentBlockKind::Thinking, update);
            }
            Some("tool_call") => {
                self.flush(session);
                self.apply_tool_call(session, update);
            }
            Some("tool_call_update") => self.apply_tool_update(session, update),
            Some("turn_completed") => self.flush(session),
            _ => {}
        }
    }

    fn append(&mut self, kind: AgentBlockKind, update: &Value) {
        let text = update
            .get("content")
            .map(extract_content_text)
            .or_else(|| {
                update
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        match self.segments.last_mut() {
            Some((last_kind, last_text, _)) if *last_kind == kind => {
                last_text.push('\n');
                last_text.push_str(text);
            }
            _ => self
                .segments
                .push((kind, text.to_string(), self.timestamp.clone())),
        }
    }

    fn flush_user(&mut self, session: &mut AgentSession) {
        if self
            .segments
            .first()
            .is_some_and(|(kind, _, _)| *kind == AgentBlockKind::User)
        {
            self.flush(session);
        }
    }

    fn flush(&mut self, session: &mut AgentSession) {
        for (kind, text, timestamp) in self.segments.drain(..) {
            push_block(session, kind, timestamp, None, text);
        }
    }

    fn apply_tool_call(&mut self, session: &mut AgentSession, update: &Value) {
        let tool_call_id = update.get("toolCallId").and_then(Value::as_str);
        let name = update
            .get("title")
            .and_then(Value::as_str)
            .or_else(|| update.get("name").and_then(Value::as_str))
            .unwrap_or("tool")
            .to_string();
        if let Some(id) = tool_call_id {
            self.tool_names.insert(id.to_string(), name.clone());
        }
        let arguments = update
            .get("rawInput")
            .map(pretty_json_value)
            .unwrap_or_else(|| pretty_json_value(update));
        push_tool_block(
            session,
            AgentBlockKind::ToolCall,
            self.timestamp.clone(),
            tool_call_id.map(str::to_string),
            Some(name),
            arguments,
            None,
        );
    }

    fn apply_tool_update(&mut self, session: &mut AgentSession, update: &Value) {
        if !matches!(
            update.get("status").and_then(Value::as_str),
            Some("completed" | "failed")
        ) {
            return;
        }
        let text = update
            .get("content")
            .map(extract_content_text)
            .filter(|text| !text.trim().is_empty())
            .or_else(|| update.get("rawOutput").map(pretty_json_value))
            .unwrap_or_default();
        let tool_call_id = update.get("toolCallId").and_then(Value::as_str);
        let name = tool_call_id.and_then(|id| self.tool_names.get(id)).cloned();
        push_tool_block(
            session,
            AgentBlockKind::ToolOutput,
            self.timestamp.clone(),
            tool_call_id.map(str::to_string),
            name,
            text,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::AcpParser;
    use crate::agents::{AgentBlockKind, AgentSession};

    fn session() -> AgentSession {
        AgentSession {
            path: "updates.jsonl".into(),
            id: Some("s1".into()),
            cwd: None,
            title: None,
            blocks: Vec::new(),
        }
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
        let mut session = session();
        let mut parser = AcpParser::default();
        for line in lines {
            parser.apply(&mut session, &serde_json::from_str(line).unwrap());
        }
        parser.flush(&mut session);
        let kinds: Vec<_> = session.blocks.iter().map(|block| block.kind).collect();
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
        assert_eq!(session.blocks[0].text, "hi");
        assert_eq!(session.blocks[1].text, "hello");
        assert_eq!(session.blocks[3].text, "file");
    }
}
