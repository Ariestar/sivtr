//! Thread Version bridge for the workspace picker overlay.
//!
//! The overlay lists immutable Thread Versions from the Thread graph; opening,
//! diffing, forking and restoring all use the shared Thread core.

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::{json, Value};
use sivtr_core::record::WorkRecord;
use sivtr_core::session::SessionEvent;
use sivtr_core::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VersionKind {
    ThreadVersion,
}

impl VersionKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ThreadVersion => "thread",
        }
    }
}

/// One Thread Version addressable by the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VersionEntry {
    pub(crate) kind: VersionKind,
    pub(crate) name: String,
    pub(crate) thread_id: String,
    pub(crate) revision: String,
    pub(crate) op: String,
    pub(crate) created: String,
}

/// One body item of an opened Version, keeping its Turn/provenance visible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShownItem {
    pub(crate) position: usize,
    pub(crate) kind: String,
    pub(crate) index: u64,
    pub(crate) source: String,
    pub(crate) reference: Option<String>,
    pub(crate) summary: String,
}

/// An immutable Thread Version opened for overlay preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShownRevision {
    pub(crate) revision: String,
    pub(crate) items: Vec<ShownItem>,
}

/// One changed position between two Thread Versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RevisionChange {
    pub(crate) index: usize,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RevisionDiff {
    pub(crate) left: String,
    pub(crate) right: String,
    pub(crate) changes: Vec<RevisionChange>,
}

/// List Thread Versions from the Thread graph. The one-time legacy migration
/// runs before listing so captured Threads are addressable.
pub(crate) fn catalog(conn: &Connection) -> Result<Vec<VersionEntry>> {
    thread::migrate_once(conn)?;
    let (_, threads) =
        thread::store::list_threads_query(conn, None, true, false, None, 0, 0, None, None, None)?;
    let mut entries = Vec::new();
    for thread in threads {
        let versions = thread::store::version_history(conn, &thread.id)?;
        for version in versions {
            entries.push(VersionEntry {
                kind: VersionKind::ThreadVersion,
                name: thread.title.clone(),
                thread_id: thread.id.clone(),
                revision: version.id,
                op: version.relation.as_str().to_owned(),
                created: version.created_at,
            });
        }
    }
    Ok(entries)
}

/// Open one Thread Version and project its body items for display.
pub(crate) fn show_revision(conn: &Connection, revision: &str) -> Result<ShownRevision> {
    let version = thread::store::read_version(conn, revision.trim())
        .with_context(|| format!("unknown Thread Version `{revision}`"))?;
    let mut items = Vec::new();
    for turn_id in &version.turns {
        let turn = thread::store::read_turn(conn, turn_id)?;
        for item in thread::store::read_turn_items(conn, turn_id)? {
            let summary = describe_value(&item.reference.kind, &item.value);
            items.push(ShownItem {
                position: items.len() + 1,
                kind: item.reference.kind.clone(),
                index: item.reference.index,
                source: if item.reference.source.is_empty() {
                    turn.provenance.capture_source.clone().unwrap_or_default()
                } else {
                    item.reference.source.clone()
                },
                reference: item.reference.record_ref.clone(),
                summary,
            });
        }
    }
    Ok(ShownRevision {
        revision: version.id,
        items,
    })
}

/// Compare two Thread Versions item-by-item.
pub(crate) fn diff_revisions(conn: &Connection, left: &str, right: &str) -> Result<RevisionDiff> {
    let left_items = load_items(conn, left)?;
    let right_items = load_items(conn, right)?;
    let changes = (0..left_items.len().max(right_items.len()))
        .filter_map(|index| {
            let before = left_items.get(index);
            let after = right_items.get(index);
            (before != after).then(|| RevisionChange {
                index: index + 1,
                before: before.map(|(kind, value)| describe_value(kind, value)),
                after: after.map(|(kind, value)| describe_value(kind, value)),
            })
        })
        .collect();
    Ok(RevisionDiff {
        left: left.to_owned(),
        right: right.to_owned(),
        changes,
    })
}

fn load_items(conn: &Connection, revision: &str) -> Result<Vec<(String, Value)>> {
    let version = thread::store::read_version(conn, revision.trim())
        .with_context(|| format!("unknown Thread Version `{revision}`"))?;
    let mut items = Vec::new();
    for turn_id in &version.turns {
        for item in thread::store::read_turn_items(conn, turn_id)? {
            items.push((item.reference.kind, item.value));
        }
    }
    Ok(items)
}

fn describe_value(kind: &str, value: &Value) -> String {
    let summary = if kind == "record" {
        serde_json::from_value::<WorkRecord>(value.clone())
            .map(|record| {
                let text = record.combined_text();
                if text.trim().is_empty() {
                    record.title
                } else {
                    text
                }
            })
            .unwrap_or_else(|_| value.to_string())
    } else {
        serde_json::from_value::<SessionEvent>(value.clone())
            .map(event_summary)
            .unwrap_or_else(|_| value.to_string())
    };
    truncate(&single_line(&summary), 160)
}

fn event_summary(event: SessionEvent) -> String {
    match event {
        SessionEvent::Message { role, text, .. } => format!("{role:?}: {text}"),
        SessionEvent::ToolCall { name, .. } => format!("tool call {name}"),
        SessionEvent::ToolUpdate { status, .. } => format!("tool update {status:?}"),
        SessionEvent::Plan { items } => format!("plan: {}", items.join("; ")),
        SessionEvent::Permission { request, .. } => format!("permission: {request}"),
        SessionEvent::Usage {
            input_tokens,
            output_tokens,
            ..
        } => format!("usage: {input_tokens} in / {output_tokens} out"),
        SessionEvent::Attachment {
            media_type,
            bytes,
            hash,
            ..
        } => format!("attachment {media_type} {bytes}B {hash}"),
        SessionEvent::Unknown { event_kind, .. } => format!("event {event_kind}"),
        _ => "event".to_owned(),
    }
}

fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

/// Owner Thread of one Version, discovered through Thread history (no second
/// lineage table).
pub(crate) fn owner_thread(conn: &Connection, version_id: &str) -> Result<String> {
    let (_, threads) =
        thread::store::list_threads_query(conn, None, true, false, None, 0, 0, None, None, None)?;
    for thread in threads {
        let versions = thread::store::version_history(conn, &thread.id)?;
        if versions.iter().any(|version| version.id == version_id) {
            return Ok(thread.id);
        }
    }
    anyhow::bail!("no Thread owns Version `{version_id}`")
}

/// Fork a new Thread at this exact Version using the Thread core.
pub(crate) fn fork(conn: &Connection, version_id: &str) -> Result<String> {
    let thread_id = owner_thread(conn, version_id)?;
    let response = thread::execute(
        conn,
        json!({"op": "thread_fork", "thread": thread_id, "version": version_id}),
    )
    .context("Failed to fork the Thread Version")?;
    response["thread"]["id"]
        .as_str()
        .map(str::to_owned)
        .context("Thread fork returned no Thread id")
}

/// Restore an earlier Version as a new immutable Version with the Thread core.
pub(crate) fn restore_version(conn: &Connection, version_id: &str) -> Result<(String, String)> {
    let thread_id = owner_thread(conn, version_id)?;
    let response = thread::execute(
        conn,
        json!({"op": "thread_restore", "thread": thread_id, "version": version_id}),
    )
    .context("Failed to restore the Thread Version")?;
    let revision = response["version"]["id"]
        .as_str()
        .context("Thread restore returned no Version id")?
        .to_owned();
    Ok((thread_id, revision))
}
