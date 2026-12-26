use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Provider identity carried by work refs and the archive.
///
/// Known providers keep their registry metadata; any other token is accepted
/// so third-party session formats can round-trip through `provider/session`
/// refs without a new enum variant.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AgentProvider(Cow<'static, str>);

#[allow(non_upper_case_globals)]
impl AgentProvider {
    pub const Acp: Self = Self(Cow::Borrowed("acp"));
    pub const Amp: Self = Self(Cow::Borrowed("amp"));
    pub const Aider: Self = Self(Cow::Borrowed("aider"));
    pub const Antigravity: Self = Self(Cow::Borrowed("antigravity"));
    pub const AntigravityCli: Self = Self(Cow::Borrowed("antigravity-cli"));
    pub const ChatGpt: Self = Self(Cow::Borrowed("chatgpt"));
    pub const Claude: Self = Self(Cow::Borrowed("claude"));
    pub const ClaudeAi: Self = Self(Cow::Borrowed("claude-ai"));
    pub const Codex: Self = Self(Cow::Borrowed("codex"));
    pub const CommandCode: Self = Self(Cow::Borrowed("cmdc"));
    pub const Copilot: Self = Self(Cow::Borrowed("copilot"));
    pub const Cursor: Self = Self(Cow::Borrowed("cursor"));
    pub const Dsh: Self = Self(Cow::Borrowed("dsh"));
    pub const DeepSeekTui: Self = Self(Cow::Borrowed("deepseek-tui"));
    pub const Forge: Self = Self(Cow::Borrowed("forge"));
    pub const Gemini: Self = Self(Cow::Borrowed("gemini"));
    pub const GeminiApps: Self = Self(Cow::Borrowed("gemini-apps"));
    pub const Goose: Self = Self(Cow::Borrowed("goose"));
    pub const Gptme: Self = Self(Cow::Borrowed("gptme"));
    pub const Grok: Self = Self(Cow::Borrowed("grok"));
    pub const Hermes: Self = Self(Cow::Borrowed("hermes"));
    pub const Iflow: Self = Self(Cow::Borrowed("iflow"));
    pub const Kilo: Self = Self(Cow::Borrowed("kilo"));
    pub const Kimi: Self = Self(Cow::Borrowed("kimi"));
    pub const KimiWork: Self = Self(Cow::Borrowed("kimi-work"));
    pub const Kiro: Self = Self(Cow::Borrowed("kiro"));
    pub const OpenClaw: Self = Self(Cow::Borrowed("openclaw"));
    pub const OpenCode: Self = Self(Cow::Borrowed("opencode"));
    pub const OpenHands: Self = Self(Cow::Borrowed("openhands"));
    pub const Pi: Self = Self(Cow::Borrowed("pi"));
    pub const Poolside: Self = Self(Cow::Borrowed("poolside"));
    pub const PositAssistant: Self = Self(Cow::Borrowed("posit-assistant"));
    pub const Qoder: Self = Self(Cow::Borrowed("qoder"));
    pub const QoderCn: Self = Self(Cow::Borrowed("qoder-cn"));
    pub const Qwen: Self = Self(Cow::Borrowed("qwen"));
    pub const QwenPaw: Self = Self(Cow::Borrowed("qwenpaw"));
    pub const Reasonix: Self = Self(Cow::Borrowed("reasonix"));
    pub const RooCode: Self = Self(Cow::Borrowed("roocode"));
    pub const Shelley: Self = Self(Cow::Borrowed("shelley"));
    pub const Trae: Self = Self(Cow::Borrowed("trae"));
    pub const TraeX: Self = Self(Cow::Borrowed("traex"));
    pub const T3Code: Self = Self(Cow::Borrowed("t3code"));
    pub const Vibe: Self = Self(Cow::Borrowed("vibe"));
    pub const VSCodeCopilot: Self = Self(Cow::Borrowed("vscode-copilot"));
    pub const Windsurf: Self = Self(Cow::Borrowed("windsurf"));
    pub const Zcode: Self = Self(Cow::Borrowed("zcode"));
    pub const Zed: Self = Self(Cow::Borrowed("zed"));
    pub const Zencoder: Self = Self(Cow::Borrowed("zencoder"));
}

impl AgentProvider {
    /// Parse a provider token from a ref or CLI value.
    ///
    /// Known command names canonicalize to their registry identity; any other
    /// token is accepted lowercased when it contains no path or scope
    /// separators and no whitespace.
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.is_empty()
            || !value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return None;
        }
        let lower = value.to_ascii_lowercase();
        // Selector keywords keep their grammar meaning in refs.
        if matches!(lower.as_str(), "terminal" | "agent" | "all") {
            return None;
        }
        if let Some(spec) = AgentProvider::all()
            .iter()
            .find(|spec| spec.command_name == lower)
        {
            return Some(spec.provider.clone());
        }
        Some(Self(Cow::Owned(lower)))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }
}

impl std::fmt::Debug for AgentProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::fmt::Display for AgentProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for AgentProvider {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AgentProvider {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        AgentProvider::parse(&value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid provider id `{value}`")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentBlockKind {
    User,
    Assistant,
    /// Tool invocation (name in `label` when known). MCP tools stay tools.
    ToolCall,
    /// Tool result (name in `label` when known).
    ToolOutput,
    /// Explicit skill invocation / payload (name in `label`).
    Skill,
    /// Model reasoning / thinking channel (not dialogue body).
    Thinking,
    /// Inline image attachment. `label` carries the media type and `text`
    /// carries the base64 payload; it never enters a search index.
    Image,
}

impl AgentBlockKind {
    pub fn is_dialogue(self) -> bool {
        matches!(self, Self::User | Self::Assistant)
    }

    pub fn is_structure(self) -> bool {
        !self.is_dialogue()
    }

    /// Content-block open tag for structural kinds (`<:tool:bash call:>`, …).
    /// Dialogue returns `None` (plain text, no wrapper).
    pub fn open_marker(self, label: Option<&str>) -> Option<String> {
        let name = normalize_structure_name(label);
        Some(match self {
            Self::User | Self::Assistant => return None,
            Self::ToolCall => format!("<:tool:{name} call:>"),
            Self::ToolOutput => format!("<:tool:{name} result:>"),
            Self::Skill => format!("<:skill:{name}:>"),
            Self::Thinking => "<:thinking:>".to_string(),
            // An image is not a text channel; it has no content-block marker.
            Self::Image => return None,
        })
    }

    fn close_marker(self, label: Option<&str>) -> Option<String> {
        self.open_marker(label).map(|open| {
            // `<:tag:>` → `<:/tag:>`
            open.replacen("<:", "<:/", 1)
        })
    }

    /// Serialize body for evidence export. Dialogue is plain; structure is marked.
    pub fn format_block(self, label: Option<&str>, text: &str) -> String {
        let text = text.trim();
        match self.open_marker(label) {
            None => text.to_string(),
            Some(open) => {
                let close = self.close_marker(label).unwrap_or_default();
                if text.is_empty() {
                    format!("{open}\n{close}")
                } else {
                    format!("{open}\n{text}\n{close}")
                }
            }
        }
    }
}

fn normalize_structure_name(label: Option<&str>) -> &str {
    label
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("unknown")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentBlock {
    pub kind: AgentBlockKind,
    pub timestamp: Option<String>,
    pub label: Option<String>,
    pub call_id: Option<String>,
    /// First file line of a read-result body, when the provider numbers its
    /// output (`775→ …`). Generic metadata — providers that number their
    /// read results set it, others leave `None`.
    pub start_line: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSession {
    pub path: PathBuf,
    pub id: Option<String>,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub blocks: Vec<AgentBlock>,
}

pub use crate::session_source::SessionInfo;

/// A provider listing plus the `(path, reason)` failures it skipped. Failing
/// files make a scan incomplete, so the sync engine keeps their archive rows.
pub type SessionListing = (Vec<SessionInfo>, Vec<(PathBuf, String)>);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSessionMeta {
    pub id: Option<String>,
    pub cwd: Option<String>,
    pub cwd_history: Vec<String>,
    pub title: Option<String>,
}

impl AgentSessionMeta {
    pub fn add_cwd(&mut self, cwd: impl Into<String>) {
        let cwd = cwd.into();
        if cwd.trim().is_empty() {
            return;
        }
        if self.cwd.is_none() {
            self.cwd = Some(cwd.clone());
        }
        if !self.cwd_history.iter().any(|existing| existing == &cwd) {
            self.cwd_history.push(cwd);
        }
    }

    /// Fall back to the first line of the first user message as the title
    /// when no explicit title (summary / user-set name) was captured.
    pub fn fallback_title(&mut self, first_user_text: Option<&str>) {
        if self.title.is_some() {
            return;
        }
        let Some(text) = first_user_text else {
            return;
        };
        let title = text.lines().next().unwrap_or(text).trim();
        if !title.is_empty() {
            self.title = Some(title.to_string());
        }
    }

    pub(crate) fn cwd_candidates(&self) -> impl Iterator<Item = &str> {
        self.cwd_history.iter().map(String::as_str).chain(
            self.cwd
                .as_deref()
                .into_iter()
                .filter(|cwd| !self.cwd_history.iter().any(|existing| existing == cwd)),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSelection {
    LastTurn,
    LastAssistant,
    LastUser,
    LastTool,
    LastBlocks(usize),
    All,
}

impl AgentSelection {
    pub fn label(self) -> &'static str {
        match self {
            Self::LastTurn => "turn",
            Self::LastAssistant => "assistant",
            Self::LastUser => "user",
            Self::LastTool => "tool",
            Self::LastBlocks(_) => "blocks",
            Self::All => "all",
        }
    }
}

use crate::agents::events::NormalizedEvent;

/// Decoder output before the shared assembler runs. Readers append events and
/// metadata only; they never construct `AgentBlock`s.
#[derive(Debug, Clone, Default)]
pub struct AgentDraft {
    pub path: PathBuf,
    pub id: Option<String>,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub events: Vec<NormalizedEvent>,
}

impl AgentDraft {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            ..Self::default()
        }
    }

    /// Run the shared assembler over this decoder output.
    pub fn assemble(self) -> AgentSession {
        let mut assembler = crate::agents::assemble::AgentAssembler::new(self.path);
        assembler.apply(NormalizedEvent::SessionMeta {
            id: self.id,
            title: self.title,
            cwd: self.cwd,
        });
        for event in self.events {
            assembler.apply(event);
        }
        assembler.finish()
    }
}

/// Decoded byte length of a base64 payload without allocating the bytes.
pub(crate) fn decoded_base64_len(encoded: &str) -> u64 {
    let padding = encoded
        .as_bytes()
        .iter()
        .rev()
        .take_while(|byte| **byte == b'=')
        .count();
    u64::try_from(encoded.len() / 4 * 3)
        .unwrap_or(u64::MAX)
        .saturating_sub(padding as u64)
}

pub fn push_block(
    session: &mut AgentDraft,
    kind: AgentBlockKind,
    timestamp: Option<String>,
    label: Option<String>,
    text: impl Into<String>,
) {
    let mut text = text.into().trim().to_string();
    if text.is_empty() {
        return;
    }
    let mut kind = kind;
    let mut label = label;
    if kind == AgentBlockKind::User {
        // Machine-injected user-role text is never dialogue. Bare `<skill>`
        // wrappers (Codex skill expansion) still carry the skill body.
        if let Some((name, body)) = bare_skill_wrapper(&text) {
            kind = AgentBlockKind::Skill;
            label = Some(name);
            text = body;
        } else if is_scaffolding_user_text(&text) {
            return;
        }
    }
    let event = match kind {
        AgentBlockKind::User | AgentBlockKind::Assistant | AgentBlockKind::Thinking => {
            NormalizedEvent::TextBlock {
                kind,
                text,
                label,
                timestamp,
            }
        }
        AgentBlockKind::Skill => NormalizedEvent::Skill {
            text,
            label,
            timestamp,
        },
        AgentBlockKind::ToolCall => NormalizedEvent::ToolCall {
            id: None,
            label,
            input: text,
            timestamp,
        },
        AgentBlockKind::ToolOutput => NormalizedEvent::ToolResult {
            id: None,
            label,
            output: text,
            timestamp,
            start_line: None,
        },
        AgentBlockKind::Image => NormalizedEvent::TextBlock {
            kind,
            text,
            label,
            timestamp,
        },
    };
    session.events.push(event);
}

/// User-role text injected by the agent runtime rather than typed by a human:
/// reminders, context snapshots, goal continuations, machine notifications,
/// command transcripts. One predicate at the shared block funnel keeps every
/// provider's parser from leaking scaffolding into dialogue.
fn is_scaffolding_user_text(text: &str) -> bool {
    const PREFIXES: &[&str] = &[
        // Claude Code runtime injections and slash-command/bash transcripts.
        "<system-reminder",
        "<system_reminder",
        "<local-command-caveat",
        "<local-command-stdout",
        "<command-message",
        "<command-name",
        "<command-args",
        "<ide_opened_file",
        "<ide_selection",
        "<bash-input",
        "<bash-stdout",
        "<task-notification",
        "[Request interrupted by user",
        "# AGENTS.md instructions for",
        // Codex injected context and machine notifications. Tag prefixes omit
        // the closing `>`: injected envelopes also arrive self-closing or with
        // attributes (`<turn_aborted/>`, `<codex_internal_context source=…>`).
        "<environment_context",
        "<turn_aborted",
        "<codex_internal_context",
        "<subagent_notification",
        "<user_action",
        "<user_info",
        "<image",
    ];
    PREFIXES.iter().any(|prefix| text.starts_with(prefix))
}

/// Codex wraps expanded skill documents as `<skill>\n<name>x</name>…</skill>`
/// (no `name=` attribute). Returns the skill name and inner body so the block
/// renders as a labeled skill.
fn bare_skill_wrapper(text: &str) -> Option<(String, String)> {
    const OPEN: &str = "<skill>";
    const CLOSE: &str = "</skill>";
    if !text.starts_with(OPEN) {
        return None;
    }
    let body = text.strip_prefix(OPEN)?;
    // An unclosed wrapper is not a Codex skill expansion — treating it as
    // one would swallow user text into a Skill block, so keep it dialogue.
    let body = body.strip_suffix(CLOSE)?;
    let name_start = body.find("<name>")? + "<name>".len();
    let name_end = body[name_start..].find("</name>")? + name_start;
    let name = body[name_start..name_end].trim();
    if name.is_empty() {
        return None;
    }
    // Drop the `<name>`/`<path>` envelope lines from the displayed body.
    let mut body = body[name_end + "</name>".len()..].trim();
    for (open, close) in [("<name>", "</name>"), ("<path>", "</path>")] {
        if body.starts_with(open) {
            let Some(end) = body.find(close) else { break };
            body = body[end + close.len()..].trim();
        }
    }
    Some((name.to_string(), body.to_string()))
}

pub fn push_tool_block(
    session: &mut AgentDraft,
    kind: AgentBlockKind,
    timestamp: Option<String>,
    call_id: Option<String>,
    label: Option<String>,
    text: impl Into<String>,
    start_line: Option<u64>,
) {
    let text = text.into().trim().to_string();
    if text.is_empty() {
        return;
    }
    let event = match kind {
        AgentBlockKind::ToolCall => NormalizedEvent::ToolCall {
            id: call_id,
            label,
            input: text,
            timestamp,
        },
        AgentBlockKind::ToolOutput => NormalizedEvent::ToolResult {
            id: call_id,
            label,
            output: text,
            timestamp,
            start_line,
        },
        _ => NormalizedEvent::Skill {
            text,
            label,
            timestamp,
        },
    };
    session.events.push(event);
}

/// Push Gemini-API-style content parts as blocks: `text` parts become the
/// given dialogue kind, `thought` parts become `Thinking`, and
/// `functionCall` / `functionResponse` parts become `ToolCall` / `ToolOutput`.
///
/// Shared by the Gemini CLI and Qwen Code providers, whose transcripts both
/// store content as Gemini API `Part` objects. Plain string content is pushed
/// as a single block of `kind`.
pub fn push_parts_blocks(
    session: &mut AgentDraft,
    kind: AgentBlockKind,
    timestamp: Option<String>,
    content: &Value,
) {
    match content {
        Value::String(text) => push_block(session, kind, timestamp, None, text),
        Value::Array(items) => {
            for item in items {
                if item.get("thought").and_then(Value::as_bool) == Some(true) {
                    push_block(
                        session,
                        AgentBlockKind::Thinking,
                        timestamp.clone(),
                        None,
                        extract_content_text(item),
                    );
                } else if let Some(call) = item.get("functionCall") {
                    push_tool_block(
                        session,
                        AgentBlockKind::ToolCall,
                        timestamp.clone(),
                        part_id(item, call),
                        call.get("name").and_then(Value::as_str).map(str::to_string),
                        pretty_json_value(call.get("args").unwrap_or(&Value::Null)),
                        None,
                    );
                } else if let Some(response) = item.get("functionResponse") {
                    let body = response.get("response").unwrap_or(&Value::Null);
                    let text = extract_content_text(body);
                    push_tool_block(
                        session,
                        AgentBlockKind::ToolOutput,
                        timestamp.clone(),
                        part_id(item, response),
                        response
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        text,
                        None,
                    );
                } else {
                    push_block(
                        session,
                        kind,
                        timestamp.clone(),
                        None,
                        extract_content_text(item),
                    );
                }
            }
        }
        _ => {}
    }
}

fn part_id(item: &Value, nested: &Value) -> Option<String> {
    item.get("id")
        .and_then(Value::as_str)
        .or_else(|| nested.get("id").and_then(Value::as_str))
        .map(str::to_string)
}

pub fn extract_content_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Object(object) => object
            .get("text")
            .and_then(Value::as_str)
            .or_else(|| object.get("Text").and_then(Value::as_str))
            .or_else(|| object.get("input_text").and_then(Value::as_str))
            .or_else(|| object.get("output_text").and_then(Value::as_str))
            .or_else(|| object.get("content").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string(),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| {
                item.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("Text").and_then(Value::as_str))
                    .or_else(|| item.get("input_text").and_then(Value::as_str))
                    .or_else(|| item.get("output_text").and_then(Value::as_str))
                    .or_else(|| item.as_str())
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

pub fn pretty_json_value(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

pub fn pretty_json_string(text: &str) -> String {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| text.to_string())
}

pub fn normalize_path_for_match(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
}

/// Shared workspace filter for agent session lists.
///
/// Policy (all providers):
/// - `cwd == None` → keep every session
/// - session has no cwd metadata → exclude from scoped listings
/// - session has cwd → keep only when it resolves to the same repository
///   (commondir identity) as the target, or exactly matches the target path
///   when neither side is inside a git checkout
pub fn filter_sessions_by_workspace(
    sessions: Vec<SessionInfo>,
    cwd: Option<&Path>,
) -> Vec<SessionInfo> {
    let Some(cwd) = cwd else {
        return sessions;
    };
    let wanted = WorkspaceMatchTarget::new(cwd);
    sessions
        .into_iter()
        .filter(|session| {
            session
                .cwd
                .as_deref()
                .is_some_and(|candidate| wanted.matches(Path::new(candidate)))
        })
        .collect()
}

pub(crate) struct WorkspaceMatchTarget {
    normalized_path: String,
    identity: Option<String>,
    candidate_identities: RefCell<HashMap<String, Option<String>>>,
}

impl WorkspaceMatchTarget {
    pub(crate) fn new(path: &Path) -> Self {
        Self {
            normalized_path: normalize_path_for_match(path),
            identity: crate::workspace::repo_identity(path),
            candidate_identities: RefCell::new(HashMap::new()),
        }
    }

    pub(crate) fn matches(&self, candidate: &Path) -> bool {
        let normalized_candidate = normalize_path_for_match(candidate);
        if normalized_candidate == self.normalized_path {
            return true;
        }
        let candidate_identity = self.candidate_identity(&normalized_candidate, candidate);
        match (&self.identity, candidate_identity) {
            (Some(target), Some(candidate)) => *target == candidate,
            _ => false,
        }
    }

    fn candidate_identity(&self, key: &str, path: &Path) -> Option<String> {
        if let Some(existing) = self.candidate_identities.borrow().get(key) {
            return existing.clone();
        }
        let identity = crate::workspace::repo_identity(path);
        self.candidate_identities
            .borrow_mut()
            .insert(key.to_string(), identity.clone());
        identity
    }
}

/// Select visible evidence; the last assistant answer excludes commentary but full views retain it.
pub fn select_blocks(session: &AgentSession, selection: AgentSelection) -> Vec<AgentBlock> {
    match selection {
        AgentSelection::LastTurn => select_last_turn(&session.blocks),
        AgentSelection::LastAssistant => session
            .blocks
            .iter()
            .rev()
            .find(|block| {
                block.kind == AgentBlockKind::Assistant
                    && block.label.as_deref() != Some("commentary")
            })
            .cloned()
            .into_iter()
            .collect(),
        AgentSelection::LastUser => select_last_kind(&session.blocks, AgentBlockKind::User),
        AgentSelection::LastTool => select_last_kind(&session.blocks, AgentBlockKind::ToolOutput),
        AgentSelection::LastBlocks(count) => {
            let start = session.blocks.len().saturating_sub(count);
            session.blocks[start..].to_vec()
        }
        AgentSelection::All => session.blocks.clone(),
    }
}

fn select_last_kind(blocks: &[AgentBlock], kind: AgentBlockKind) -> Vec<AgentBlock> {
    blocks
        .iter()
        .rev()
        .find(|block| block.kind == kind)
        .cloned()
        .into_iter()
        .collect()
}

fn select_last_turn(blocks: &[AgentBlock]) -> Vec<AgentBlock> {
    let Some(assistant_idx) = blocks
        .iter()
        .rposition(|block| block.kind == AgentBlockKind::Assistant)
    else {
        // User + tools only (interrupted before assistant): keep the trailing structure.
        let Some(user_idx) = blocks
            .iter()
            .rposition(|block| block.kind == AgentBlockKind::User)
        else {
            return Vec::new();
        };
        return blocks[user_idx..].to_vec();
    };
    let user_idx = blocks[..assistant_idx]
        .iter()
        .rposition(|block| block.kind == AgentBlockKind::User)
        .unwrap_or(assistant_idx);

    // Keep the full turn: user, tools/skills/thinking/mcp, assistant — never strip structure.
    blocks[user_idx..=assistant_idx].to_vec()
}

/// Serialize a block for human/machine-readable evidence (not Markdown dialogue headings).
///
/// Dialogue stays plain. Structural channels use content-block markers:
/// `<:tool:bash call:>` … `<:tool:bash result:>`, `<:skill:name:>`, `<:thinking:>`.
pub fn format_structured_block(kind: AgentBlockKind, label: Option<&str>, text: &str) -> String {
    kind.format_block(label, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{make_repo, make_worktree};
    use std::fs;
    use std::time::SystemTime;

    #[test]
    fn cwd_candidates_do_not_duplicate_the_primary_cwd() {
        let mut tracked = AgentSessionMeta::default();
        tracked.add_cwd("/repo");
        tracked.add_cwd("/repo/subdir");
        assert_eq!(
            tracked.cwd_candidates().collect::<Vec<_>>(),
            vec!["/repo", "/repo/subdir"]
        );

        let fallback = AgentSessionMeta {
            cwd: Some("/repo".to_string()),
            ..AgentSessionMeta::default()
        };
        assert_eq!(fallback.cwd_candidates().collect::<Vec<_>>(), vec!["/repo"]);
    }

    #[test]
    fn matches_sessions_across_worktrees_of_same_repo() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("sivtr");
        let worktree = dir.path().join("sivtr-tui-stack");
        make_repo(&main);
        make_worktree(&main, &worktree, "sivtr-tui-stack");

        // A session recorded in the main checkout is visible from the worktree
        // and vice versa: they share one repository identity.
        assert!(WorkspaceMatchTarget::new(&main).matches(&worktree));
        assert!(WorkspaceMatchTarget::new(&worktree).matches(&main));
    }

    #[test]
    fn matches_subdirectories_of_same_repo() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("sivtr");
        make_repo(&repo);
        let subdir = repo.join("crates").join("core");
        fs::create_dir_all(&subdir).unwrap();
        assert!(WorkspaceMatchTarget::new(&repo).matches(&subdir));
    }

    #[test]
    fn does_not_match_different_repos() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("sivtr");
        let second = dir.path().join("md-dragger");
        make_repo(&first);
        make_repo(&second);
        assert!(!WorkspaceMatchTarget::new(&first).matches(&second));
    }

    #[test]
    fn does_not_match_sessions_outside_any_repo() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        make_repo(&repo);
        // A session recorded in a non-repo parent (e.g. `D:\Coding`) must not
        // leak into a repo workspace.
        assert!(!WorkspaceMatchTarget::new(&repo).matches(dir.path()));
        // ...but it still matches when browsing that parent dir itself.
        assert!(WorkspaceMatchTarget::new(dir.path()).matches(dir.path()));
    }

    #[test]
    fn scoped_filter_requires_cwd_but_unfiltered_listing_keeps_unbound() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        make_repo(&repo);

        let sessions = vec![
            SessionInfo {
                path: PathBuf::from("unbound"),
                physical_path: None,
                id: Some("u".into()),
                cwd: None,
                title: None,
                modified: SystemTime::UNIX_EPOCH,
            },
            SessionInfo {
                path: PathBuf::from("match"),
                physical_path: None,
                id: Some("m".into()),
                cwd: Some(repo.to_string_lossy().into_owned()),
                title: None,
                modified: SystemTime::UNIX_EPOCH,
            },
            SessionInfo {
                path: PathBuf::from("other"),
                physical_path: None,
                id: Some("o".into()),
                cwd: Some(dir.path().join("other").to_string_lossy().into_owned()),
                title: None,
                modified: SystemTime::UNIX_EPOCH,
            },
        ];

        assert_eq!(
            filter_sessions_by_workspace(sessions.clone(), None).len(),
            3
        );
        let filtered = filter_sessions_by_workspace(sessions, Some(&repo));
        let ids: Vec<_> = filtered
            .iter()
            .filter_map(|session| session.id.as_deref())
            .collect();
        assert_eq!(ids, vec!["m"]);
    }

    #[test]
    fn filter_keeps_sessions_recorded_in_linked_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("sivtr");
        let worktree = dir.path().join("sivtr-tui-stack");
        make_repo(&main);
        make_worktree(&main, &worktree, "sivtr-tui-stack");

        // A session recorded in the main checkout shows up when browsing the
        // worktree, and one recorded in the worktree shows up from the main.
        let main_session = vec![SessionInfo {
            path: PathBuf::from("main-session"),
            physical_path: None,
            id: Some("m".into()),
            cwd: Some(main.to_string_lossy().into_owned()),
            title: None,
            modified: SystemTime::UNIX_EPOCH,
        }];
        assert_eq!(
            filter_sessions_by_workspace(main_session, Some(&worktree)).len(),
            1
        );

        let worktree_session = vec![SessionInfo {
            path: PathBuf::from("wt-session"),
            physical_path: None,
            id: Some("w".into()),
            cwd: Some(worktree.to_string_lossy().into_owned()),
            title: None,
            modified: SystemTime::UNIX_EPOCH,
        }];
        assert_eq!(
            filter_sessions_by_workspace(worktree_session, Some(&main)).len(),
            1
        );
    }

    #[test]
    fn extracts_pascal_case_text_content() {
        let content = serde_json::json!([
            { "Text": "hello" },
            { "Mention": { "uri": "skill" } },
            { "Text": "world" }
        ]);
        assert_eq!(extract_content_text(&content), "hello\n\nworld");
    }
}
