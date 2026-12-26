use anyhow::{bail, Context, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::str::FromStr;

use crate::agents::AgentProvider;

/// Where a ref lives: current workspace, or a named scope (`docs`, `desk`, `alice/sivtr`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkScope {
    Local,
    Named(String),
}

impl WorkScope {
    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local)
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Local => None,
            Self::Named(name) => Some(name.as_str()),
        }
    }

    /// Parse a non-local scope name (`name` or `device/workspace`).
    pub fn named(raw: &str) -> Result<Self> {
        Ok(Self::Named(parse_scope_name(raw)?))
    }
}

/// Scope-local logical path.
///
/// The primary product address is `thread/<thread-id>[@<version-id>][/<turn-id>]`.
/// Legacy capture addresses remain `session/<global-id>/<index>` (the global id
/// is derived from the provider-native session id, so a path carries no provider
/// of its own); provider and native id live on the record's session metadata.
/// Both variants live in one path type so there is no parallel URI system.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkPath {
    Session {
        session: String,
        index: usize,
    },
    Thread {
        thread: String,
        version: Option<String>,
        turn: Option<String>,
    },
}

/// Stable, provider-neutral session key for a native session id.
pub fn global_session_id(provider: Option<&AgentProvider>, session: &str) -> String {
    let namespace = match provider {
        Some(provider) => provider.command_name(),
        None => "terminal",
    };
    global_session_id_for(namespace, session)
}

/// Stable session key for a raw provider namespace string.
///
/// Unlike [`global_session_id`], an unknown provider keeps its own name as the
/// namespace instead of falling back to `terminal`, so two distinct providers
/// can never collide on one canonical id.
pub fn global_session_id_for(provider: &str, session: &str) -> String {
    let namespace = match AgentProvider::parse(provider) {
        Some(provider) => provider.command_name().to_string(),
        None => provider.to_string(),
    };
    // Length-prefix both parts: a provider or id containing `:` must not be
    // able to masquerade as a different pair.
    uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_URL,
        format!(
            "sivtr:{}:{namespace}:{}:{session}",
            namespace.len(),
            session.len()
        )
        .as_bytes(),
    )
    .to_string()
}

impl WorkPath {
    pub fn session_path(session: impl Into<String>, index: usize) -> Self {
        Self::Session {
            session: session.into(),
            index,
        }
    }

    pub fn thread(thread: impl Into<String>) -> Self {
        Self::Thread {
            thread: thread.into(),
            version: None,
            turn: None,
        }
    }

    pub fn thread_version(thread: impl Into<String>, version: impl Into<String>) -> Self {
        Self::Thread {
            thread: thread.into(),
            version: Some(version.into()),
            turn: None,
        }
    }

    pub fn thread_turn(
        thread: impl Into<String>,
        version: Option<impl Into<String>>,
        turn: impl Into<String>,
    ) -> Self {
        Self::Thread {
            thread: thread.into(),
            version: version.map(Into::into),
            turn: Some(turn.into()),
        }
    }

    pub fn is_thread(&self) -> bool {
        matches!(self, Self::Thread { .. })
    }

    /// Capture stream / thread identity. Thread paths return the thread id so
    /// callers that group by stream keep one bucket per Thread.
    pub fn session(&self) -> &str {
        match self {
            Self::Session { session, .. } => session,
            Self::Thread { thread, .. } => thread,
        }
    }

    pub fn index(&self) -> usize {
        match self {
            Self::Session { index, .. } => *index,
            Self::Thread { .. } => 0,
        }
    }

    pub fn set_session(&mut self, value: impl Into<String>) {
        if let Self::Session { session, .. } = self {
            *session = value.into();
        }
    }

    pub fn thread_parts(&self) -> Option<(&str, Option<&str>, Option<&str>)> {
        match self {
            Self::Thread {
                thread,
                version,
                turn,
            } => Some((thread, version.as_deref(), turn.as_deref())),
            Self::Session { .. } => None,
        }
    }

    /// Query namespace of a source discriminator: `terminal` for `None`
    /// (terminal records carry no provider), else the provider's command
    /// name. Terminal-vs-agent is `Option<AgentProvider>` everywhere; this
    /// is the single string rendering of that choice.
    pub fn namespace_for(provider: Option<&AgentProvider>) -> &str {
        provider.map_or("terminal", |provider| provider.command_name())
    }

    /// Session-stream path: `session/<global-id>` or `thread/<thread-id>`.
    pub fn stream_path(&self) -> String {
        match self {
            Self::Session { .. } => format!("session/{}", self.session()),
            Self::Thread {
                thread, version, ..
            } => match version {
                Some(version) => format!("thread/{thread}@{version}"),
                None => format!("thread/{thread}"),
            },
        }
    }

    /// Whether two paths address the same session or Thread stream.
    pub fn same_stream(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Session { session: left, .. }, Self::Session { session: right, .. }) => {
                left == right
            }
            (Self::Thread { thread: left, .. }, Self::Thread { thread: right, .. }) => {
                left == right
            }
            _ => false,
        }
    }
}

impl fmt::Display for WorkPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session { session, index } => write!(f, "session/{session}/{index}"),
            Self::Thread {
                thread,
                version,
                turn,
            } => {
                write!(f, "thread/{thread}")?;
                if let Some(version) = version {
                    write!(f, "@{version}")?;
                }
                if let Some(turn) = turn {
                    write!(f, "/{turn}")?;
                }
                Ok(())
            }
        }
    }
}

/// Where on a resolved record this ref lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkAt {
    Whole,
    Part(usize),
}

/// Exact address: `[scope:]path[/at]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorkRef {
    pub scope: WorkScope,
    pub path: WorkPath,
    pub at: WorkAt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkRefSelector {
    Terminal {
        session: Option<String>,
        records: Option<Vec<usize>>,
    },
    Agent {
        provider: Option<AgentProvider>,
        session: Option<String>,
        records: Option<Vec<usize>>,
    },
    /// A provider-neutral session address (`session/<global-id>`).
    Session {
        session: Option<String>,
        records: Option<Vec<usize>>,
    },
    /// Thread selector (`thread`, `thread/<thread-id>[@<version>][/<turn>]`).
    Thread {
        thread: Option<String>,
        version: Option<String>,
        turn: Option<String>,
    },
    /// The whole workspace: terminal plus every agent provider.
    Memory,
}

impl WorkRefSelector {
    /// Whether the selector can address terminal records.
    pub fn includes_terminal(&self) -> bool {
        matches!(
            self,
            Self::Terminal { .. } | Self::Session { .. } | Self::Memory
        )
    }

    /// Whether the selector addresses a whole source (no session/record
    /// narrowing), so SQL can choose a newest window before decoding bodies.
    pub fn unconstrained(&self) -> bool {
        match self {
            Self::Terminal { session, records } => session.is_none() && records.is_none(),
            Self::Agent {
                session, records, ..
            } => session.is_none() && records.is_none(),
            Self::Session { session, records } => session.is_none() && records.is_none(),
            Self::Thread { thread, .. } => thread.is_none(),
            Self::Memory => true,
        }
    }

    pub fn providers(&self) -> Vec<AgentProvider> {
        match self {
            Self::Terminal { .. } | Self::Thread { .. } => Vec::new(),
            Self::Agent {
                provider: Some(provider),
                ..
            } => vec![provider.clone()],
            Self::Agent { provider: None, .. } | Self::Memory | Self::Session { .. } => {
                AgentProvider::all()
                    .iter()
                    .map(|spec| spec.provider.clone())
                    .collect()
            }
        }
    }

    /// Whether this selector addresses a record. Provider and native session
    /// id come from the record's session metadata; the path itself is
    /// provider-neutral.
    pub fn matches_record(&self, record: &crate::record::WorkRecord) -> bool {
        if matches!(self, Self::Memory) {
            return true;
        }
        let (session, records) = match self {
            Self::Terminal { session, records } => {
                if record.provider().is_some() {
                    return false;
                }
                (session, records)
            }
            Self::Agent {
                provider,
                session,
                records,
            } => {
                match (provider, record.provider()) {
                    (Some(expected), Some(actual)) if expected == &actual => {}
                    (None, Some(_)) => {}
                    _ => return false,
                }
                (session, records)
            }
            Self::Session { session, records } => (session, records),
            Self::Thread { .. } => return false,
            Self::Memory => unreachable!("memory returned above"),
        };

        if let Some(expected) = session.as_deref() {
            let native = record.session.canonical_id.as_deref().unwrap_or("");
            if !segment_matches(expected, native)
                && !segment_matches(expected, record.work_ref.session())
            {
                return false;
            }
        }

        if let Some(records) = records {
            if !records.contains(&record.work_ref.index()) {
                return false;
            }
        }

        true
    }
}

impl WorkRef {
    pub fn terminal(session: impl Into<String>, index: usize) -> Self {
        let session = session.into();
        Self {
            scope: WorkScope::Local,
            path: WorkPath::Session {
                session: global_session_id(None, &session),
                index,
            },
            at: WorkAt::Whole,
        }
    }

    /// Build a ref for one agent record.
    ///
    /// The path is provider-neutral: the provider only namespaces the hash.
    /// The archive rebinds stored refs to the canonical id, so projection is
    /// free to pass the provider's own id here.
    pub fn agent(provider: AgentProvider, session: impl Into<String>, index: usize) -> Self {
        let session = session.into();
        Self {
            scope: WorkScope::Local,
            path: WorkPath::Session {
                session: global_session_id(Some(&provider), &session),
                index,
            },
            at: WorkAt::Whole,
        }
    }

    pub fn thread(thread: impl Into<String>) -> Self {
        Self {
            scope: WorkScope::Local,
            path: WorkPath::thread(thread),
            at: WorkAt::Whole,
        }
    }

    pub fn thread_version(thread: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            scope: WorkScope::Local,
            path: WorkPath::thread_version(thread, version),
            at: WorkAt::Whole,
        }
    }

    pub fn thread_turn(
        thread: impl Into<String>,
        version: Option<impl Into<String>>,
        turn: impl Into<String>,
    ) -> Self {
        Self {
            scope: WorkScope::Local,
            path: WorkPath::thread_turn(thread, version, turn),
            at: WorkAt::Whole,
        }
    }

    pub fn is_local(&self) -> bool {
        self.scope.is_local()
    }

    pub fn scope_name(&self) -> Option<&str> {
        self.scope.name()
    }

    pub fn with_scope(&self, scope: WorkScope) -> Self {
        Self {
            scope,
            path: self.path.clone(),
            at: self.at,
        }
    }

    pub fn with_named_scope(&self, name: impl Into<String>) -> Self {
        self.with_scope(WorkScope::Named(name.into()))
    }

    pub fn with_part(&self, seq: usize) -> Self {
        self.with_at(WorkAt::Part(seq))
    }

    pub fn with_at(&self, at: WorkAt) -> Self {
        Self {
            scope: self.scope.clone(),
            path: self.path.clone(),
            at,
        }
    }

    pub fn whole(&self) -> Self {
        self.with_at(WorkAt::Whole)
    }

    pub fn part(&self) -> Option<usize> {
        match self.at {
            WorkAt::Part(seq) => Some(seq),
            WorkAt::Whole => None,
        }
    }

    pub fn session(&self) -> &str {
        self.path.session()
    }

    pub fn index(&self) -> usize {
        self.path.index()
    }
}

impl fmt::Display for WorkRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let WorkScope::Named(name) = &self.scope {
            write!(f, "{name}:")?;
        }
        write!(f, "{}", self.path)?;
        match self.at {
            WorkAt::Whole => {}
            WorkAt::Part(seq) => write!(f, "/p{seq}")?,
        }
        Ok(())
    }
}

impl Serialize for WorkRef {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for WorkRef {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

impl FromStr for WorkRefSelector {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        let parts = value
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        if parts.is_empty() || parts.len() > 3 {
            bail!("Invalid work ref selector `{value}`; expected memory (terminal + every agent provider), terminal[/<session>[/<record>[/p<part>]]], agent[/<session>[/<turn>[/p<part>]]], or <provider>[/<session>[/<turn>[/p<part>]]]");
        }

        let session = parts
            .get(1)
            .filter(|part| **part != "*")
            .map(|part| (*part).to_string());
        let records = parts
            .get(2)
            .filter(|part| **part != "*")
            .map(|part| parse_index_selector(part, "record", value))
            .transpose()?;
        let selector = if parts[0].eq_ignore_ascii_case("memory") {
            if parts.len() > 1 {
                bail!(
                    "Invalid work ref selector `{value}`; memory selects the whole workspace and takes no path"
                );
            }
            WorkRefSelector::Memory
        } else if parts[0].eq_ignore_ascii_case("session") {
            WorkRefSelector::Session { session, records }
        } else if parts[0].eq_ignore_ascii_case("terminal") {
            WorkRefSelector::Terminal { session, records }
        } else if parts[0].eq_ignore_ascii_case("agent") {
            WorkRefSelector::Agent {
                provider: None,
                session,
                records,
            }
        } else if parts[0].eq_ignore_ascii_case("thread") {
            let raw = parts.get(1).copied();
            let (thread, version) = match raw {
                Some(raw) => match raw.split_once('@') {
                    Some((thread, version)) => {
                        if thread.is_empty() || version.is_empty() {
                            bail!("Invalid work ref selector `{value}`; empty thread selector segment");
                        }
                        (Some(thread.to_string()), Some(version.to_string()))
                    }
                    None => (Some(raw.to_string()), None),
                },
                None => (None, None),
            };
            if parts.len() > 2 && parts[2] == "*" {
                // wildcard turn
            }
            let turn = parts
                .get(2)
                .filter(|part| **part != "*")
                .map(|part| (*part).to_string());
            if parts.len() > 3 {
                bail!("Invalid work ref selector `{value}`; expected thread[/<thread>[@<version>][/<turn>]]");
            }
            WorkRefSelector::Thread {
                thread,
                version,
                turn,
            }
        } else if let Some(provider) = AgentProvider::parse(parts[0]) {
            WorkRefSelector::Agent {
                provider: Some(provider),
                session,
                records,
            }
        } else {
            bail!(
                "Invalid work ref selector `{value}`; unknown source `{}`",
                parts[0]
            );
        };

        Ok(selector)
    }
}

impl FromStr for WorkRef {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        // `scope:path[/at]` — bare path is local (current workspace).
        if let Some((scope_raw, rest)) = value.split_once(':') {
            if rest.is_empty() {
                bail!("Invalid work ref `{value}`; missing path after `:`");
            }
            if rest.starts_with('/') {
                bail!(
                    "Invalid work ref `{value}`; use `scope:path` (for example `desk:terminal/session/1`), not `://`"
                );
            }
            let scope_raw = scope_raw.trim();
            let (path, at) = parse_path_and_at(rest)?;
            if scope_raw.eq_ignore_ascii_case("local") {
                return Ok(Self {
                    scope: WorkScope::Local,
                    path,
                    at,
                });
            }
            return Ok(Self {
                scope: WorkScope::Named(parse_scope_name(scope_raw)?),
                path,
                at,
            });
        }

        let (path, at) = parse_path_and_at(value)?;
        Ok(Self {
            scope: WorkScope::Local,
            path,
            at,
        })
    }
}

fn parse_path_and_at(value: &str) -> Result<(WorkPath, WorkAt)> {
    let parts = value
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if parts
        .first()
        .is_some_and(|part| part.eq_ignore_ascii_case("thread"))
    {
        return parse_thread_path_and_at(value, &parts);
    }
    if !(3..=4).contains(&parts.len()) {
        bail!(
            "Invalid work ref `{value}`; expected session/<global-id>/<index>[/p<part>] or <provider>/<session>/<index>[/p<part>]"
        );
    }

    let at = match parts.len() {
        3 => WorkAt::Whole,
        4 => WorkAt::Part(parse_part_index(parts[3], value)?),
        _ => unreachable!("length already validated"),
    };
    let index = parse_one_based(parts[2], "index", value)?;

    let session = if parts[0].eq_ignore_ascii_case("session") {
        parts[1].to_string()
    } else if parts[0].eq_ignore_ascii_case("terminal") {
        global_session_id(None, parts[1])
    } else if parts[0].eq_ignore_ascii_case("agent") {
        bail!(
            "Invalid work ref `{value}`; `agent` is a selector, use a concrete provider or `session/<global-id>`"
        );
    } else {
        let provider = AgentProvider::parse(parts[0]).ok_or_else(|| {
            anyhow::anyhow!(
                "Invalid work ref `{value}`; unknown provider `{}`",
                parts[0]
            )
        })?;
        global_session_id(Some(&provider), parts[1])
    };

    Ok((WorkPath::Session { session, index }, at))
}

fn parse_thread_path_and_at(value: &str, parts: &[&str]) -> Result<(WorkPath, WorkAt)> {
    if parts.len() < 2 || parts.len() > 4 {
        bail!(
            "Invalid work ref `{value}`; expected thread/<thread-id>[@<version-id>][/<turn-id>][/p<part>]"
        );
    }
    let mut body = &parts[1..];
    let mut at = WorkAt::Whole;
    if body.len() >= 2 {
        if let Some(last) = body.last() {
            if last.starts_with('p')
                && last.len() > 1
                && last[1..].bytes().all(|b| b.is_ascii_digit())
            {
                at = WorkAt::Part(parse_part_index(last, value)?);
                body = &body[..body.len() - 1];
            }
        }
    }
    if body.is_empty() || body.len() > 2 {
        bail!(
            "Invalid work ref `{value}`; expected thread/<thread-id>[@<version-id>][/<turn-id>][/p<part>]"
        );
    }
    let (thread, version) = match body[0].split_once('@') {
        Some((thread, version)) => {
            if thread.is_empty() || version.is_empty() {
                bail!("Invalid work ref `{value}`; thread and version ids must not be empty");
            }
            if version.contains('@') {
                bail!("Invalid work ref `{value}`; thread ref takes at most one `@version`");
            }
            (thread.to_string(), Some(version.to_string()))
        }
        None => (body[0].to_string(), None),
    };
    let turn = body.get(1).map(|turn| (*turn).to_string());
    if let Some(turn) = &turn {
        if turn.is_empty() {
            bail!("Invalid work ref `{value}`; turn id must not be empty");
        }
    }
    Ok((
        WorkPath::Thread {
            thread,
            version,
            turn,
        },
        at,
    ))
}

/// Normalize a scope name: `name`, `device/workspace`, or `group/member/share`
/// (up to three segments), lowercase, `local` reserved.
pub fn normalize_scope_name(name: &str) -> Result<String> {
    parse_scope_name(name)
}

/// Scope rules: up to three `/`-separated segments, each `[A-Za-z0-9_-]+`,
/// case-insensitive (normalized to lowercase). `local` is reserved.
/// Three segments support group member share selection (`team/alice/proj-b`).
fn parse_scope_name(name: &str) -> Result<String> {
    if name.is_empty() {
        bail!("Invalid work ref; empty scope before `:`");
    }
    let segments: Vec<&str> = name.split('/').collect();
    if segments.is_empty() || segments.len() > 3 {
        bail!(
            "Invalid work ref; scope must be `name`, `device/workspace`, or `group/member/share`"
        );
    }
    let mut normalized = Vec::with_capacity(segments.len());
    for segment in segments {
        if segment.is_empty() {
            bail!("Invalid work ref; empty scope segment");
        }
        if segment.eq_ignore_ascii_case("local") {
            bail!("Invalid work ref; `local` is reserved — a bare ref is already local");
        }
        if !segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            bail!("Invalid work ref; scope segment `{segment}` must be [a-zA-Z0-9_-]+");
        }
        normalized.push(segment.to_ascii_lowercase());
    }
    Ok(normalized.join("/"))
}

fn parse_one_based(part: &str, label: &str, reference: &str) -> Result<usize> {
    let value = part.parse::<usize>().with_context(|| {
        format!("Invalid work ref `{reference}`; {label} index must be a positive integer")
    })?;
    if value == 0 {
        bail!("Invalid work ref `{reference}`; {label} index must be 1-based");
    }
    Ok(value)
}

fn parse_part_index(segment: &str, reference: &str) -> Result<usize> {
    let raw = segment
        .strip_prefix('p')
        .ok_or_else(|| anyhow::anyhow!("Invalid work ref `{reference}`; expected p<part>"))?;
    parse_one_based(raw, "part", reference)
}

fn parse_index_selector(part: &str, label: &str, reference: &str) -> Result<Vec<usize>> {
    let mut indices = Vec::new();
    for raw_token in part.split(',') {
        let token = raw_token.trim();
        if token.is_empty() {
            bail!("Invalid work ref selector `{reference}`; empty {label} selector segment");
        }

        if let Some((start, end)) = token.split_once('-') {
            let start = parse_one_based(start, label, reference)?;
            let end = parse_one_based(end, label, reference)?;
            if start > end {
                bail!(
                    "Invalid work ref selector `{reference}`; {label} range start must be <= end"
                );
            }
            indices.extend(start..=end);
        } else {
            indices.push(parse_one_based(token, label, reference)?);
        }
    }

    indices.sort_unstable();
    indices.dedup();
    Ok(indices)
}

fn segment_matches(expected: &str, actual: &str) -> bool {
    actual == expected || actual.starts_with(expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(provider: Option<AgentProvider>, session: &str) -> String {
        global_session_id(provider.as_ref(), session)
    }

    #[test]
    fn selectors_report_whether_they_bound_sessions() {
        let whole: WorkRefSelector = "claude".parse().unwrap();
        assert!(whole.unconstrained());
        let agent: WorkRefSelector = "agent".parse().unwrap();
        assert!(agent.unconstrained());
        let session: WorkRefSelector = "claude/session-1".parse().unwrap();
        assert!(!session.unconstrained());
        let terminal: WorkRefSelector = crate::record::WorkRef::terminal("current", 3)
            .to_string()
            .parse()
            .unwrap();
        assert!(!terminal.unconstrained());
        let memory: WorkRefSelector = "memory".parse().unwrap();
        assert!(memory.unconstrained());
        assert!(memory.includes_terminal());
        assert_eq!(memory.providers().len(), AgentProvider::all().len());
        assert!("memory/extra".parse::<WorkRefSelector>().is_err());
    }

    #[test]
    fn round_trips_runtime_provider_ids() {
        let reference: WorkRef = "mybot/session-1/2".parse().unwrap();
        assert_eq!(
            reference.to_string(),
            format!(
                "session/{}/2",
                key(AgentProvider::parse("mybot"), "session-1")
            )
        );
        let normalized: WorkRef = "MyBot/session-1/2".parse().unwrap();
        assert_eq!(normalized, reference);
        assert!("bad/name/session/1".parse::<WorkRef>().is_err());
    }

    #[test]
    fn parses_and_renders_thread_refs() {
        let head: WorkRef = "thread/t1".parse().unwrap();
        assert_eq!(head.to_string(), "thread/t1");
        assert_eq!(head.path.thread_parts(), Some(("t1", None, None)));
        let snapshot: WorkRef = "thread/t1@v1".parse().unwrap();
        assert_eq!(snapshot.to_string(), "thread/t1@v1");
        assert_eq!(snapshot.path.thread_parts(), Some(("t1", Some("v1"), None)));
        let turn: WorkRef = "thread/t1@v1/turn-7/p2".parse().unwrap();
        assert_eq!(turn.to_string(), "thread/t1@v1/turn-7/p2");
        assert_eq!(turn.at, WorkAt::Part(2));
        assert_eq!(
            turn.path.thread_parts(),
            Some(("t1", Some("v1"), Some("turn-7")))
        );
        let scoped: WorkRef = "desk:thread/t1@v1/turn-7".parse().unwrap();
        assert_eq!(scoped.scope, WorkScope::Named("desk".into()));
        assert_eq!(scoped.to_string(), "desk:thread/t1@v1/turn-7");
        assert!("thread/".parse::<WorkRef>().is_err());
        assert!("thread/t1@".parse::<WorkRef>().is_err());
        let selector: WorkRefSelector = "thread".parse().unwrap();
        assert!(selector.unconstrained());
        let selector: WorkRefSelector = "thread/t1".parse().unwrap();
        assert!(!selector.unconstrained());
    }

    #[test]
    fn parses_and_renders_terminal_refs() {
        let reference: WorkRef = crate::record::WorkRef::terminal("current", 3)
            .to_string()
            .parse()
            .unwrap();
        assert_eq!(
            reference,
            WorkRef {
                scope: WorkScope::Local,
                path: WorkPath::Session {
                    session: key(None, "current"),
                    index: 3,
                },
                at: WorkAt::Whole,
            }
        );
        assert_eq!(
            reference.to_string(),
            format!("session/{}/3", key(None, "current"))
        );
    }

    #[test]
    fn parses_and_renders_terminal_part_refs() {
        let reference: WorkRef = crate::record::WorkRef::terminal("current", 3)
            .with_part(2)
            .to_string()
            .parse()
            .unwrap();
        assert_eq!(reference.part(), Some(2));
        assert_eq!(
            reference.to_string(),
            format!("session/{}/3/p2", key(None, "current"))
        );
        assert_eq!(
            reference.whole().to_string(),
            format!("session/{}/3", key(None, "current"))
        );
    }

    #[test]
    fn parses_and_renders_agent_refs() {
        let reference: WorkRef = crate::record::WorkRef::agent(
            crate::agents::AgentProvider::parse("pi").unwrap(),
            "abcdef12",
            2,
        )
        .to_string()
        .parse()
        .unwrap();
        assert_eq!(
            reference,
            WorkRef {
                scope: WorkScope::Local,
                path: WorkPath::Session {
                    session: key(Some(AgentProvider::Pi), "abcdef12"),
                    index: 2,
                },
                at: WorkAt::Whole,
            }
        );
        assert_eq!(
            reference.with_part(3).to_string(),
            format!("session/{}/2/p3", key(Some(AgentProvider::Pi), "abcdef12"))
        );
    }

    #[test]
    fn global_session_path_is_accepted_directly() {
        let reference: WorkRef = "session/01234567-89ab-cdef-0123-456789abcdef/4"
            .parse()
            .unwrap();
        assert_eq!(reference.session(), "01234567-89ab-cdef-0123-456789abcdef");
        assert_eq!(reference.index(), 4);
    }

    #[test]
    fn local_scope_is_shorthand_for_local() {
        let bare: WorkRef = crate::record::WorkRef::terminal("session_42", 3)
            .to_string()
            .parse()
            .unwrap();
        let explicit: WorkRef = "local:terminal/session_42/3".parse().unwrap();
        assert_eq!(bare, explicit);
        assert!(bare.is_local());
        assert_eq!(bare.scope_name(), None);
    }

    #[test]
    fn named_scope_parses_and_renders() {
        let reference: WorkRef = "desk:terminal/session_42/3/p1".parse().unwrap();
        assert!(!reference.is_local());
        assert_eq!(reference.scope_name(), Some("desk"));
        assert_eq!(
            reference.to_string(),
            format!("desk:session/{}/3/p1", key(None, "session_42"))
        );
    }

    #[test]
    fn device_workspace_scope_parses_and_renders() {
        let reference: WorkRef = "alice/sivtr:codex/abc123/5".parse().unwrap();
        assert_eq!(reference.scope_name(), Some("alice/sivtr"));
        assert_eq!(
            reference.to_string(),
            format!(
                "alice/sivtr:session/{}/5",
                key(Some(AgentProvider::Codex), "abc123")
            )
        );
    }

    #[test]
    fn scope_preserved_through_at_changes() {
        let reference: WorkRef = "laptop:codex/abc123/5".parse().unwrap();
        assert_eq!(
            reference.with_part(2).to_string(),
            format!(
                "laptop:session/{}/5/p2",
                key(Some(AgentProvider::Codex), "abc123")
            )
        );
    }

    #[test]
    fn named_refs_serialize_as_display_form() {
        let reference = WorkRef {
            scope: WorkScope::Named("desk".to_string()),
            path: WorkPath::Session {
                session: key(None, "session_42"),
                index: 3,
            },
            at: WorkAt::Whole,
        };
        let rendered = format!("desk:session/{}/3", key(None, "session_42"));
        assert_eq!(reference.to_string(), rendered);
        let json = serde_json::to_string(&reference).unwrap();
        assert_eq!(json, format!("\"{rendered}\""));
        let restored: WorkRef = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, reference);
    }

    #[test]
    fn named_scope_uppercased_normalized_to_lowercase() {
        let reference: WorkRef = "Desk:terminal/session_42/3".parse().unwrap();
        assert_eq!(reference.scope_name(), Some("desk"));

        let full: WorkRef = "Alice/Sivtr:terminal/session_42/3".parse().unwrap();
        assert_eq!(full.scope_name(), Some("alice/sivtr"));
    }

    #[test]
    fn rejects_invalid_scopes() {
        assert!("dev_2:terminal/x/1".parse::<WorkRef>().is_ok());
        assert!("my-box:terminal/x/1".parse::<WorkRef>().is_ok());
        assert!("alice/sivtr:terminal/x/1".parse::<WorkRef>().is_ok());
        assert!("team/alice/proj-b:terminal/x/1".parse::<WorkRef>().is_ok());
        assert_eq!(
            "Dev_2:terminal/x/1"
                .parse::<WorkRef>()
                .unwrap()
                .scope_name(),
            Some("dev_2")
        );
        assert!("bad alias:terminal/x/1".parse::<WorkRef>().is_err());
        assert!("dev!:terminal/x/1".parse::<WorkRef>().is_err());
        assert!(":terminal/x/1".parse::<WorkRef>().is_err());
        assert!("desk://terminal/x/1".parse::<WorkRef>().is_err());
        assert!("a/b/c/d:terminal/x/1".parse::<WorkRef>().is_err());
        assert!("local:terminal/x/1".parse::<WorkRef>().is_ok());
    }

    #[test]
    fn rejects_zero_indices() {
        assert!(crate::record::WorkRef::agent(
            crate::agents::AgentProvider::parse("pi").unwrap(),
            "session",
            0
        )
        .to_string()
        .parse::<WorkRef>()
        .is_err());
        assert!(crate::record::WorkRef::agent(
            crate::agents::AgentProvider::parse("pi").unwrap(),
            "session",
            1
        )
        .with_part(0)
        .to_string()
        .parse::<WorkRef>()
        .is_err());
    }

    #[test]
    fn rejects_unknown_part_selector() {
        assert!("pi/session/1/x1".parse::<WorkRef>().is_err());
    }

    #[test]
    fn parses_ref_selectors() {
        assert_eq!(
            "pi/abcdef12/2-4,7".parse::<WorkRefSelector>().unwrap(),
            WorkRefSelector::Agent {
                provider: Some(AgentProvider::Pi),
                session: Some("abcdef12".to_string()),
                records: Some(vec![2, 3, 4, 7]),
            }
        );
    }

    #[test]
    fn rejects_multi_index_concrete_refs() {
        assert!("pi/session/1-2".parse::<WorkRef>().is_err());
        assert!("agent/session/1".parse::<WorkRef>().is_err());
    }

    #[test]
    fn rejects_descending_ranges() {
        assert!("pi/session/5-3".parse::<WorkRefSelector>().is_err());
    }

    #[test]
    fn unknown_provider_namespaces_never_collide() {
        // No provider falls back to `terminal`; two unknown providers must not
        // share a canonical id with each other or with terminal.
        let terminal = global_session_id(None, "x");
        assert_ne!(global_session_id_for("mystery", "x"), terminal);
        assert_ne!(
            global_session_id_for("mystery", "x"),
            global_session_id_for("other", "x")
        );
        assert_eq!(
            global_session_id_for("codex", "x"),
            global_session_id(Some(&AgentProvider::Codex), "x")
        );
    }
}
