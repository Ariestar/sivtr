//! Session Studio run operations: context preview, continuation attempts,
//! read-only replay, attempt history, and attempt comparison.
//!
//! `execute` is the run slice of the studio envelope. Requests keep the outer
//! `{ "op": ... }` shape; unknown ops, unknown fields, invalid enum values,
//! and out-of-range selections are rejected instead of ignored.
//!
//! # Request format
//!
//! Every request names exactly one source revision:
//!
//! - `source`: canonical id or `provider/native`; the runtime captures the
//!   current snapshot through [`super::store::capture`].
//! - `revision`: a fixed snapshot revision from [`super::store`].
//! - both: `source` must be the revision's primary session (its first item).
//!   An older revision is allowed for rebuild previews; native resume
//!   additionally requires the current capture.
//!
//! `selection` is an ordered array of `{ "source"?, "kind": "event" |
//! "record", "index": <1-based original index> }`. Omitting it selects every
//! item in revision order. Repeating an entry addresses the next duplicate
//! occurrence; `source` disambiguates equal indices from different sessions.
//! A partial, reordered, or composed selection can be rebuilt but never
//! resumed natively.
//!
//! ```json
//! {"op":"context","source":"claude/abc","runtime":"auto","model":"claude-sonnet-4",
//!  "selection":[{"kind":"event","index":3}],"budget_tokens":8000,
//!  "attachments":"manifest"}
//!
//! {"op":"continue","source":"claude/abc","revision":"...","runtime":"rebuild",
//!  "provider":"codex","model":"gpt-5","cwd":"/repo","command":["codex","acp"],
//!  "prompt":"fix the failing test","budget_tokens":8000,"apply":true,
//!  "consent":true,"concurrency":"lease","lease_seconds":3600}
//!
//! {"op":"runs","session":"claude/abc","limit":20}
//! {"op":"run_diff","a":"<run-id>","b":"<run-id>"}
//! {"op":"replay","revision":"...","budget_tokens":4000}
//! {"op":"retry","run":"<run-id>","apply":false}
//! ```
//!
//! `context` and `replay` never launch anything. `continue` with
//! `"apply": false` (the default) is a plan; `retry` without `apply` records a
//! `planned` attempt and returns its plan. `continue`/`retry` with
//! `"apply": true` require `"consent": true`, an explicit `cwd`, an argv
//! `command`, and a non-empty `prompt`; the intent row is written to
//! `studio_runs` before the agent starts.
//!
//! # Limitations
//!
//! - The launch gate is `consent: true` only. Core cannot authenticate the
//!   caller, so the local CLI entry point must expose command/cwd/consent and
//!   the Web API must reject them; Web may call the read-only ops.
//! - Token estimates use `ceil(chars / 4)` plus four tokens per item; they are
//!   not tokenizer-accurate. Cost is reported only when `model` is in the
//!   embedded pricing snapshot.
//! - Rebuild/replay send archived text. Attachment payloads are listed by
//!   content hash, never embedded; tool calls are never replayed.
//! - Native resume trusts the archived `native_links` row and the current
//!   capture hash. Provider-side file drift and actual `session/load` support
//!   are discovered only when the agent starts, so a failed launch is recorded
//!   as a failed attempt.
//! - Updates returned by an agent are archived as an `acp` child session with
//!   a `resume` lineage edge; the provider-native identity stays on the source
//!   session. This is what makes them searchable.
//! - Leases cover the local archive only. A second running attempt on the same
//!   session is rejected unless `concurrency: "multi-run"`; expired leases are
//!   recovered as failed on the next `runs`/launch. Cross-device merge of run
//!   rows beyond a shared SQLite archive is not implemented.
//! - A blocked ACP call has no internal timeout; the lease is recovered after
//!   the process dies or the deadline passes, and a late completion overwrites
//!   the recovered state with the real outcome.
//! - TUI X stays untouched; this module only provides the core ops.

mod context;
mod launch;
mod records;

use std::collections::BTreeSet;

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::agents::AgentProvider;
use crate::record::WorkRecord;
use crate::session::{Session, SessionBody, SessionEvent, SessionId};

use super::edit::Item;
use super::{parse_request, store};

use context::{build_preview, PreviewInput};

const RUN_OPS: &[&str] = &["context", "continue", "runs", "run_diff", "replay", "retry"];
const REBUILD_PREAMBLE: &str =
    "Continue the work from this prior session. Do not repeat it; use it as context.";
const ITEM_PREVIEW_CHARS: usize = 240;

/// Execute one run request from the studio envelope.
///
/// # Errors
///
/// Returns an error for an unknown op, an invalid request shape, a revision or
/// selection that does not exist, a native resume that cannot be honoured, a
/// lease conflict, or a failed agent launch.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let op = request
        .get("op")
        .and_then(Value::as_str)
        .context("studio run request is missing a string `op`")?
        .to_string();
    match op.as_str() {
        "context" => context::execute(conn, request),
        "continue" => launch::continue_session(conn, request),
        "runs" => records::runs(conn, request),
        "run_diff" => records::run_diff(conn, request),
        "replay" => replay(conn, request),
        "retry" => launch::retry(conn, request),
        other => bail!(
            "unknown studio run op `{other}`; expected one of: {}",
            RUN_OPS.join(", ")
        ),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RuntimeChoice {
    Auto,
    Native,
    Rebuild,
    CrossProvider,
    Replay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RuntimeMode {
    Native,
    Rebuild,
    CrossProvider,
    Replay,
}

impl RuntimeMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Rebuild => "rebuild",
            Self::CrossProvider => "cross-provider",
            Self::Replay => "replay",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "native" => Some(Self::Native),
            "rebuild" => Some(Self::Rebuild),
            "cross-provider" => Some(Self::CrossProvider),
            "replay" => Some(Self::Replay),
            _ => None,
        }
    }

    pub(crate) fn as_choice(self) -> RuntimeChoice {
        match self {
            Self::Native => RuntimeChoice::Native,
            Self::Rebuild => RuntimeChoice::Rebuild,
            Self::CrossProvider => RuntimeChoice::CrossProvider,
            Self::Replay => RuntimeChoice::Replay,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum AttachmentPolicy {
    Manifest,
    Omit,
}

impl AttachmentPolicy {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Manifest => "manifest",
            Self::Omit => "omit",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "manifest" => Some(Self::Manifest),
            "omit" => Some(Self::Omit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Concurrency {
    #[default]
    Lease,
    MultiRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SelectionItem {
    /// Optional canonical session id. Omit it when the revision contains one
    /// source; it disambiguates equal indices from different sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub kind: String,
    pub index: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ItemKind {
    Event,
    Record,
}

impl ItemKind {
    pub(crate) fn parse(raw: &str) -> Result<Self> {
        match raw {
            "event" => Ok(Self::Event),
            "record" => Ok(Self::Record),
            other => bail!("item kind `{other}` must be `event` or `record`"),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Record => "record",
        }
    }
}

/// A fixed revision. `source` is the primary session (the first item);
/// composed revisions may also contain items from other sessions.
pub(crate) struct LoadedRevision {
    pub source: String,
    pub revision: String,
    pub items: Vec<Item>,
}

impl LoadedRevision {
    pub(crate) fn sources(&self) -> BTreeSet<&str> {
        self.items.iter().map(|item| item.source.as_str()).collect()
    }

    pub(crate) fn kind_label(&self) -> &'static str {
        let mut kinds = self
            .items
            .iter()
            .filter_map(|item| ItemKind::parse(&item.kind).ok());
        let Some(first) = kinds.next() else {
            return "empty";
        };
        if kinds.all(|kind| kind == first) {
            first.as_str()
        } else {
            "mixed"
        }
    }
}

pub(crate) struct RuntimeResolution {
    pub mode: RuntimeMode,
    pub provider: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub(crate) struct RawAttachment {
    pub source: String,
    pub origin_revision: String,
    pub kind: &'static str,
    pub index: u64,
    pub hash: String,
    pub media_type: String,
    pub bytes: u64,
    pub name: Option<String>,
    pub at: Option<String>,
}

pub(crate) struct RenderedItem {
    pub text: String,
    pub attachments: Vec<RawAttachment>,
}

/// Load the fixed revision addressed by `source` and/or `revision`.
///
/// `source` must name the primary session (the first item). A composed
/// revision may contain additional sources; only native resume rejects them.
///
/// # Errors
///
/// Returns an error when neither field is set, the revision is missing or
/// empty, an item is invalid, or the revision's primary source is different
/// from `source`.
pub(crate) fn load_revision(
    conn: &Connection,
    source: Option<&str>,
    revision: Option<&str>,
) -> Result<LoadedRevision> {
    match (source, revision) {
        (None, None) => bail!("request must set `source` or `revision`"),
        (Some(source), Some(revision)) => {
            let canonical = resolve_source(conn, source)?;
            let loaded = load_by_revision(conn, revision)?;
            if loaded.source != canonical {
                bail!(
                    "revision `{revision}` belongs to `{}`, not `{canonical}`",
                    loaded.source
                );
            }
            Ok(loaded)
        }
        (Some(source), None) => {
            let canonical = resolve_source(conn, source)?;
            let revision = store::capture(conn, source)
                .with_context(|| format!("failed to capture source `{source}`"))?;
            let loaded = load_by_revision(conn, &revision)?;
            if loaded.source != canonical {
                bail!(
                    "source `{source}` captured a different session `{}`",
                    loaded.source
                );
            }
            Ok(loaded)
        }
        (None, Some(revision)) => load_by_revision(conn, revision),
    }
}

fn load_by_revision(conn: &Connection, revision: &str) -> Result<LoadedRevision> {
    let items = store::items(conn, revision)
        .with_context(|| format!("failed to load revision `{revision}`"))?;
    let Some(first) = items.first() else {
        bail!("revision `{revision}` has no items");
    };
    let source = first.source.clone();
    for (position, item) in items.iter().enumerate() {
        item.validate().with_context(|| {
            format!(
                "revision `{revision}` item at selection position {} is invalid",
                position + 1
            )
        })?;
    }
    Ok(LoadedRevision {
        source,
        revision: revision.to_string(),
        items,
    })
}

fn item_kind(item: &Item) -> Result<ItemKind> {
    ItemKind::parse(&item.kind).with_context(|| format!("item #{} has an invalid kind", item.index))
}

/// Resolve an ordered selection to positions inside `loaded.items`.
///
/// Entries match on kind and original index, plus `source` when given. Each
/// matching item is consumed once, so repeating an entry addresses duplicate
/// occurrences in revision order.
fn resolve_selection(loaded: &LoadedRevision, selection: &[SelectionItem]) -> Result<Vec<usize>> {
    if selection.is_empty() {
        bail!("`selection` must not be empty; omit it to select every item");
    }
    let mut used = vec![false; loaded.items.len()];
    let mut chosen = Vec::with_capacity(selection.len());
    for entry in selection {
        let kind = ItemKind::parse(&entry.kind)?;
        let found = loaded
            .items
            .iter()
            .enumerate()
            .find(|(position, item)| {
                !used[*position]
                    && item.index == entry.index
                    && entry
                        .source
                        .as_deref()
                        .is_none_or(|source| item.source == source)
                    && ItemKind::parse(&item.kind).ok() == Some(kind)
            })
            .map(|(position, _)| position);
        let Some(position) = found else {
            let source = entry
                .source
                .as_deref()
                .map_or_else(String::new, |source| format!(" in `{source}`"));
            bail!(
                "selection references {} #{}{source}; the revision has {} item(s)",
                kind.as_str(),
                entry.index,
                loaded.items.len()
            );
        };
        used[position] = true;
        chosen.push(position);
    }
    Ok(chosen)
}

/// Resolve the ordered selection against one loaded revision.
///
/// # Errors
///
/// Returns an error for an empty selection, an unknown kind, or a missing
/// position.
pub(crate) fn select_items<'a>(
    loaded: &'a LoadedRevision,
    selection: Option<&[SelectionItem]>,
) -> Result<Vec<&'a Item>> {
    let Some(selection) = selection else {
        return Ok(loaded.items.iter().collect());
    };
    let positions = resolve_selection(loaded, selection)?;
    Ok(positions
        .into_iter()
        .map(|position| &loaded.items[position])
        .collect())
}

pub(crate) fn reference_of(item: &Item) -> SelectionItem {
    SelectionItem {
        source: Some(item.source.clone()),
        kind: item.kind.clone(),
        index: item.index,
    }
}

pub(crate) fn is_full_selection(
    loaded: &LoadedRevision,
    selection: Option<&[SelectionItem]>,
) -> bool {
    let Some(selection) = selection else {
        return true;
    };
    match resolve_selection(loaded, selection) {
        Ok(positions) => positions == (0..loaded.items.len()).collect::<Vec<_>>(),
        Err(_) => false,
    }
}

/// Render one item into plain context text plus its attachment references.
///
/// Store items carry the raw event/record JSON; an edit may materialize a
/// derived value instead, which falls back to its text projection.
pub(crate) fn render_item(item: &Item) -> Result<RenderedItem> {
    let kind = item_kind(item)?;
    match kind {
        ItemKind::Event => Ok(render_event_value(kind, item)),
        ItemKind::Record => Ok(render_record_value(item)),
    }
}

fn render_event_value(kind: ItemKind, item: &Item) -> RenderedItem {
    let Ok(event) = serde_json::from_value::<SessionEvent>(item.value.clone()) else {
        return RenderedItem {
            text: derived_text(&item.value),
            attachments: Vec::new(),
        };
    };
    let attachments = attachment_of(kind, item, &event).into_iter().collect();
    RenderedItem {
        text: render_event(&event),
        attachments,
    }
}

fn render_record_value(item: &Item) -> RenderedItem {
    let Ok(record) = serde_json::from_value::<WorkRecord>(item.value.clone()) else {
        return RenderedItem {
            text: derived_text(&item.value),
            attachments: Vec::new(),
        };
    };
    let mut text = format!("record {}: {}", item.index, record.title);
    for part in &record.parts {
        let part_text = part.text();
        if !part_text.trim().is_empty() {
            text.push('\n');
            text.push_str(part_text.trim_end());
        }
    }
    RenderedItem {
        text,
        attachments: Vec::new(),
    }
}

pub(crate) fn render_event(event: &SessionEvent) -> String {
    match event {
        SessionEvent::Message { role, text, .. } => format!("{role:?}: {text}"),
        SessionEvent::ToolCall { name, input, .. } => format!("tool {name}: {input}"),
        SessionEvent::ToolUpdate { output, .. } => output.as_ref().map_or_else(
            || "tool update".to_string(),
            |output| format!("tool output: {output}"),
        ),
        SessionEvent::Plan { items } => format!("plan: {}", items.join("; ")),
        SessionEvent::Permission { request, decision } => {
            format!("permission {request}: {decision:?}")
        }
        SessionEvent::Usage { .. } => String::new(),
        SessionEvent::Attachment {
            media_type, bytes, ..
        } => format!("[attachment {media_type}, {bytes} bytes]"),
        SessionEvent::Unknown {
            event_kind,
            payload,
        } => format!("event {event_kind}: {payload}"),
    }
}

fn attachment_of(kind: ItemKind, item: &Item, event: &SessionEvent) -> Option<RawAttachment> {
    let SessionEvent::Attachment {
        media_type,
        name,
        at,
        hash,
        bytes,
    } = event
    else {
        return None;
    };
    Some(RawAttachment {
        source: item.source.clone(),
        origin_revision: item.revision.clone(),
        kind: kind.as_str(),
        index: item.index,
        hash: hash.clone(),
        media_type: media_type.clone(),
        bytes: *bytes,
        name: name.clone(),
        at: at.clone(),
    })
}

fn derived_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(map) => map
            .get("text")
            .and_then(Value::as_str)
            .map_or_else(|| value.to_string(), str::to_string),
        _ => value.to_string(),
    }
}

pub(crate) fn render_session_text(session: &Session) -> String {
    let mut lines = Vec::new();
    match &session.body {
        SessionBody::Events { events } => {
            for event in events {
                let line = render_event(event);
                if !line.is_empty() {
                    lines.push(line);
                }
            }
        }
        SessionBody::Captured { records } => {
            for (offset, record) in records.iter().enumerate() {
                lines.push(format!("record {}: {}", offset + 1, record.title));
                for part in &record.parts {
                    let text = part.text();
                    if !text.trim().is_empty() {
                        lines.push(text.trim_end().to_string());
                    }
                }
            }
        }
    }
    lines.join("\n")
}

pub(crate) fn attachments_json(
    conn: &Connection,
    refs: &[RawAttachment],
    delivery: &str,
) -> Result<Vec<Value>> {
    let mut attachments = Vec::with_capacity(refs.len());
    for attachment in refs {
        let blob_present: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM studio.blobs WHERE hash = ?1)",
                [&attachment.hash],
                |row| row.get(0),
            )
            .context("failed to check the attachment payload")?;
        attachments.push(json!({
            "source": attachment.source,
            "origin_revision": attachment.origin_revision,
            "kind": attachment.kind,
            "index": attachment.index,
            "hash": attachment.hash,
            "media_type": attachment.media_type,
            "bytes": attachment.bytes,
            "name": attachment.name,
            "at": attachment.at,
            "blob_present": blob_present,
            "delivery": delivery,
        }));
    }
    Ok(attachments)
}

pub(crate) fn estimate_tokens(text: &str) -> u64 {
    text.chars().count().div_ceil(4) as u64
}

pub(crate) fn item_estimate(text: &str) -> u64 {
    4 + estimate_tokens(text)
}

pub(crate) fn preview_text(text: &str) -> String {
    let mut preview: String = text.chars().take(ITEM_PREVIEW_CHARS).collect();
    if text.chars().count() > ITEM_PREVIEW_CHARS {
        preview.push('…');
    }
    preview
}

pub(crate) fn cost_json(tokens: u64, model: Option<&str>) -> Value {
    let Some(model) = model.map(str::trim).filter(|model| !model.is_empty()) else {
        return json!({
            "model": Value::Null,
            "estimated_input_tokens": tokens,
            "input_rate_microdollars_per_token": Value::Null,
            "cost_microdollars": Value::Null,
            "priced": false,
            "note": "set `model` to estimate input cost",
        });
    };
    let Some(pricing) = crate::usage::pricing::catalog().lookup(model) else {
        return json!({
            "model": model,
            "estimated_input_tokens": tokens,
            "input_rate_microdollars_per_token": Value::Null,
            "cost_microdollars": Value::Null,
            "priced": false,
            "note": "model is not in the embedded pricing snapshot",
        });
    };
    let rate = pricing.input;
    let cost = rate
        .and_then(|rate| i64::try_from(i128::from(tokens).saturating_mul(i128::from(rate))).ok());
    json!({
        "model": model,
        "estimated_input_tokens": tokens,
        "input_rate_microdollars_per_token": rate,
        "cost_microdollars": cost,
        "priced": rate.is_some(),
        "note": Value::Null,
    })
}

/// Resolve a user-facing source (`canonical id` or `provider/native`) to the
/// canonical session id stored in the archive.
///
/// # Errors
///
/// Returns an error when the source is empty, malformed, or not archived.
pub(crate) fn resolve_source(conn: &Connection, raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("session source must not be empty");
    }
    if let Some((provider, native_id)) = raw.split_once('/') {
        if provider.is_empty() || native_id.is_empty() || native_id.contains('/') {
            bail!("session source `{raw}` must be PROVIDER/SESSION or a canonical id");
        }
        let Some(provider) = AgentProvider::parse(provider) else {
            bail!(
                "session source `{raw}` has no agent provider; use the canonical id (registered providers: {})",
                AgentProvider::command_names_csv()
            );
        };
        let global = crate::record::global_session_id(Some(&provider), native_id);
        if let Some(found) = lookup_global(conn, &global)? {
            return Ok(found);
        }
        let linked: Option<String> = conn
            .query_row(
                "SELECT s.global_id FROM sessions s
                 JOIN native_links n ON n.session_row = s.id
                 WHERE n.provider = ?1 AND n.native_id = ?2
                 LIMIT 1",
                rusqlite::params![provider.command_name(), native_id],
                |row| row.get(0),
            )
            .optional()
            .context("failed to resolve the native session link")?;
        if let Some(found) = linked {
            return Ok(found);
        }
        bail!("session `{raw}` is not archived");
    }
    lookup_global(conn, raw)?.with_context(|| format!("session `{raw}` is not archived"))
}

fn lookup_global(conn: &Connection, global: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT global_id FROM sessions WHERE global_id = ?1 LIMIT 1",
        [global],
        |row| row.get(0),
    )
    .optional()
    .context("failed to resolve the archived session")
}

pub(crate) fn source_provider(conn: &Connection, source: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT provider FROM sessions WHERE global_id = ?1 LIMIT 1",
        [source],
        |row| row.get(0),
    )
    .optional()
    .context("failed to read the session provider")
}

pub(crate) fn parse_provider(raw: &str) -> Result<AgentProvider> {
    AgentProvider::parse(raw).with_context(|| {
        format!(
            "unknown agent provider `{raw}`; registered providers: {}",
            AgentProvider::command_names_csv()
        )
    })
}

/// The provider-native session id for one source/provider pair.
///
/// # Errors
///
/// Returns an error when the archive has no link for the provider or the
/// stored provider id is empty. The runtime never invents a native id.
pub(crate) fn native_session_id(conn: &Connection, source: &str, provider: &str) -> Result<String> {
    let origin: Option<String> = conn
        .query_row(
            "SELECT origin FROM sessions WHERE global_id=?1",
            [source],
            |r| r.get(0),
        )
        .optional()?;
    ensure!(
        origin.as_deref() != Some("archive_fork"),
        "session `{source}` has no native link; archive branches require reconstruction"
    );
    let link = crate::archive::session_native_link::for_session(
        conn,
        &SessionId::new(source.to_string())?,
        provider,
    )
    .context("failed to read the native session link")?;
    match link {
        Some(link) if !link.native_id.trim().is_empty() => Ok(link.native_id),
        Some(_) => bail!("the native link for `{provider}` has an empty provider session id"),
        None => bail!("session `{source}` has no native link for provider `{provider}`"),
    }
}

fn native_blocker(
    conn: &Connection,
    loaded: &LoadedRevision,
    source_agent: Option<&AgentProvider>,
    target: Option<&str>,
    selection: Option<&[SelectionItem]>,
) -> Result<Option<String>> {
    let Some(source_agent) = source_agent else {
        return Ok(Some(
            "the source session has no agent provider; only rebuild or replay can continue it"
                .to_string(),
        ));
    };
    if loaded.sources().len() > 1 {
        return Ok(Some(
            "native resume requires one source session; this revision composes several sources and must be rebuilt"
                .to_string(),
        ));
    }
    let source_name = source_agent.command_name();
    if let Some(target) = target {
        if target != source_name {
            return Ok(Some(format!(
                "native resume keeps provider `{source_name}`; rebuilding into `{target}` is a cross-provider rebuild"
            )));
        }
    }
    if let Err(error) = native_session_id(conn, &loaded.source, source_name) {
        return Ok(Some(format!("{error:#}")));
    }
    let current = match store::capture(conn, &loaded.source) {
        Ok(current) => current,
        Err(error) => {
            return Ok(Some(format!(
                "the source cannot be re-captured ({error:#}); native state is unavailable"
            )));
        }
    };
    if current != loaded.revision {
        return Ok(Some(format!(
            "revision `{}` is not the current capture `{current}`; native resume would not honour this snapshot",
            loaded.revision
        )));
    }
    if !is_full_selection(loaded, selection) {
        return Ok(Some(
            "native resume requires the complete snapshot in original order; a partial or reordered selection must be rebuilt"
                .to_string(),
        ));
    }
    Ok(None)
}

fn rebuild_mode(source: Option<&AgentProvider>, target: Option<&AgentProvider>) -> RuntimeMode {
    match (source, target) {
        (Some(source), Some(target)) if source.command_name() != target.command_name() => {
            RuntimeMode::CrossProvider
        }
        (None, Some(_)) => RuntimeMode::CrossProvider,
        _ => RuntimeMode::Rebuild,
    }
}

/// Decide how to continue one revision.
///
/// `auto` prefers native resume only when the link, the current snapshot, and
/// a complete ordered selection all hold; otherwise it reports why and picks
/// rebuild (or cross-provider rebuild). An explicit `native` request is never
/// silently downgraded.
///
/// # Errors
///
/// Returns an error for an invalid provider, an impossible explicit mode, or a
/// replay request on a launching op.
pub(crate) fn resolve_runtime(
    conn: &Connection,
    loaded: &LoadedRevision,
    requested: RuntimeChoice,
    requested_provider: Option<&str>,
    selection: Option<&[SelectionItem]>,
) -> Result<RuntimeResolution> {
    let provider = source_provider(conn, &loaded.source)?;
    let source_agent = provider.as_deref().and_then(AgentProvider::parse);
    let target = match requested_provider {
        Some(raw) => Some(parse_provider(raw)?),
        None => source_agent.clone(),
    };
    let target_name = target
        .as_ref()
        .map(|provider| provider.command_name().to_string());
    let blocker = native_blocker(
        conn,
        loaded,
        source_agent.as_ref(),
        target_name.as_deref(),
        selection,
    )?;

    match requested {
        RuntimeChoice::Native => match blocker {
            Some(reason) => bail!("cannot resume `{}` natively: {reason}", loaded.source),
            None => Ok(RuntimeResolution {
                mode: RuntimeMode::Native,
                provider: source_agent.map(|provider| provider.command_name().to_string()),
                reason: "native link and the current capture are available".to_string(),
            }),
        },
        RuntimeChoice::Auto => match blocker {
            None => Ok(RuntimeResolution {
                mode: RuntimeMode::Native,
                provider: source_agent.map(|provider| provider.command_name().to_string()),
                reason: "native link and the current capture are available".to_string(),
            }),
            Some(reason) => {
                let mode = rebuild_mode(source_agent.as_ref(), target.as_ref());
                Ok(RuntimeResolution {
                    mode,
                    provider: target_name,
                    reason: format!("native unavailable: {reason}; using {}", mode.as_str()),
                })
            }
        },
        RuntimeChoice::Rebuild => {
            let mode = rebuild_mode(source_agent.as_ref(), target.as_ref());
            let mut reason =
                "rebuilt from the archived revision; provider-native state is not reused"
                    .to_string();
            if target_name.is_none() {
                reason.push_str("; target provider not set");
            }
            Ok(RuntimeResolution {
                mode,
                provider: target_name,
                reason,
            })
        }
        RuntimeChoice::CrossProvider => {
            let Some(target) = target else {
                bail!("cross-provider rebuild requires an explicit `provider`");
            };
            let different = source_agent
                .as_ref()
                .is_none_or(|source| source.command_name() != target.command_name());
            if !different {
                bail!(
                    "cross-provider rebuild requires a target provider different from the source provider `{}`",
                    target.command_name()
                );
            }
            Ok(RuntimeResolution {
                mode: RuntimeMode::CrossProvider,
                provider: Some(target.command_name().to_string()),
                reason: "rebuilt into a different provider; provider-specific state is unavailable"
                    .to_string(),
            })
        }
        RuntimeChoice::Replay => {
            bail!("`runtime: replay` is read-only and never launches; use op `replay`")
        }
    }
}

pub(crate) fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(crate) fn lease_until(lease_seconds: Option<u64>) -> Result<String> {
    let seconds = lease_seconds.unwrap_or(3600);
    if !(60..=86_400).contains(&seconds) {
        bail!("`lease_seconds` must be between 60 and 86400");
    }
    let seconds = i64::try_from(seconds).context("`lease_seconds` is too large")?;
    let deadline = chrono::Utc::now() + chrono::Duration::seconds(seconds);
    Ok(deadline.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

fn replay(conn: &Connection, request: Value) -> Result<Value> {
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ReplayRequest {
        #[serde(rename = "op")]
        _op: String,
        source: Option<String>,
        revision: Option<String>,
        selection: Option<Vec<SelectionItem>>,
        budget_tokens: Option<u64>,
        attachments: Option<AttachmentPolicy>,
    }

    let request: ReplayRequest = parse_request(request, "replay")?;
    let loaded = load_revision(conn, request.source.as_deref(), request.revision.as_deref())?;
    let resolution = RuntimeResolution {
        mode: RuntimeMode::Replay,
        provider: None,
        reason: "read-only replay; no agent is launched".to_string(),
    };
    let mut preview = build_preview(
        conn,
        &PreviewInput {
            loaded: &loaded,
            resolution: &resolution,
            selection: request.selection.as_deref(),
            budget_tokens: request.budget_tokens,
            attachments: request.attachments.unwrap_or(AttachmentPolicy::Manifest),
            model: None,
            instruction: None,
        },
    )?;
    if let Value::Object(map) = &mut preview {
        map.insert("op".to_string(), json!("replay"));
    }
    Ok(preview)
}

#[cfg(test)]
pub(crate) fn test_connection() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    crate::archive::schema::init_schema(&conn).expect("archive schema");
    crate::studio::store::init(&conn).expect("studio revision store");
    conn
}

#[cfg(test)]
pub(crate) fn seed_session(
    conn: &Connection,
    provider: &str,
    native_id: &str,
    texts: &[&str],
    with_link: bool,
) -> String {
    use crate::record::MessageRole;
    use crate::session::{NativeLink, Session, SessionEvent, SessionId};

    let session = Session::from_events(
        SessionId::new(native_id.to_string()).expect("session id"),
        provider,
        texts
            .iter()
            .map(|text| SessionEvent::Message {
                role: MessageRole::User,
                text: (*text).to_string(),
                at: None,
            })
            .collect(),
    );
    let mut session = session;
    session.source_path = Some(format!("fixture/{native_id}.jsonl"));
    let link = with_link.then(|| NativeLink {
        session_id: session.id.clone(),
        provider: provider.to_string(),
        native_id: native_id.to_string(),
        path: None,
    });
    crate::archive::session_store::ingest(
        conn,
        &session,
        link.as_ref(),
        if with_link {
            crate::archive::SessionOrigin::Native
        } else {
            crate::archive::SessionOrigin::ArchiveFork
        },
    )
    .expect("seed session")
    .to_string()
}

#[cfg(test)]
pub(crate) fn seed_attachment_session(
    conn: &Connection,
    provider: &str,
    native_id: &str,
    hash: &str,
) -> String {
    use crate::session::{Session, SessionEvent, SessionId};

    let session = Session::from_events(
        SessionId::new(native_id.to_string()).expect("session id"),
        provider,
        vec![SessionEvent::Attachment {
            media_type: "image/png".to_string(),
            name: Some("shot.png".to_string()),
            at: None,
            hash: hash.to_string(),
            bytes: 42,
        }],
    );
    let mut session = session;
    session.attachments.insert(hash.to_owned(), vec![0; 42]);
    let id = crate::archive::session_store::ingest(
        conn,
        &session,
        None,
        crate::archive::SessionOrigin::Native,
    )
    .expect("seed attachment session");
    conn.execute("DELETE FROM attachment_blobs WHERE hash=?1", [hash])
        .expect("simulate missing attachment");
    id.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_ops_and_fields_are_rejected() {
        let conn = test_connection();
        let error =
            execute(&conn, json!({ "op": "launch" })).expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("unknown studio run op"));

        let source = seed_session(&conn, "claude", "validation", &["hello"], true);
        let error = execute(
            &conn,
            json!({ "op": "context", "source": source, "bogus": true }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("invalid `context` request"));

        let error = execute(
            &conn,
            json!({ "op": "context", "source": source, "runtime": "teleport" }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("invalid `context` request"));
    }

    #[test]
    fn revision_and_source_must_name_the_same_session() {
        let conn = test_connection();
        let first = seed_session(&conn, "claude", "binding-one", &["one"], true);
        let second = seed_session(&conn, "claude", "binding-two", &["two"], true);
        let second_revision = store::capture(&conn, &second).expect("valid run fixture");
        let error = execute(
            &conn,
            json!({ "op": "context", "source": first, "revision": second_revision }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("belongs to"));
    }

    #[test]
    fn selection_bounds_and_kind_are_checked() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "selection", &["a", "b"], true);
        let error = execute(
            &conn,
            json!({
                "op": "context",
                "source": source,
                "selection": [{ "kind": "event", "index": 9 }],
            }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("references event #9"));

        let error = execute(
            &conn,
            json!({
                "op": "context",
                "source": source,
                "selection": [{ "kind": "record", "index": 1 }],
            }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("references record #1"));
    }

    #[test]
    fn replay_reads_without_recording_an_attempt() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "replay", &["recorded output"], true);
        let replay = execute(
            &conn,
            json!({ "op": "replay", "source": source.clone(), "budget_tokens": 1000 }),
        )
        .expect("valid run fixture");
        assert_eq!(replay["runtime"]["mode"], "replay");
        assert_eq!(replay["text_kind"], "transcript");
        assert!(replay["context_text"]
            .as_str()
            .expect("valid run fixture")
            .contains("recorded output"));
        assert!(replay["loss"]
            .as_array()
            .expect("valid run fixture")
            .iter()
            .any(|line| line
                .as_str()
                .expect("text field")
                .contains("no model is invoked")));

        let runs =
            execute(&conn, json!({ "op": "runs", "session": source })).expect("valid run fixture");
        assert!(runs["runs"].as_array().expect("array field").is_empty());
    }

    #[test]
    fn token_estimates_count_characters_and_overhead() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(item_estimate("abcd"), 5);
    }
}
