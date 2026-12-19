//! Session Studio bridge for the workspace picker.
//!
//! The picker hands over a frozen WorkSet selection or the focused session;
//! this module builds the `studio` JSON envelope, runs it against the local
//! archive, and validates the response shape. CLI, TUI, and MCP all address
//! the same immutable revisions and WorkRefs. Remote mounts never reach writes:
//! the picker rejects them before dispatch, and every bridge request re-checks
//! local-only input before touching studio state.

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use sivtr_core::record::{WorkRecord, WorkRef};
use sivtr_core::session::SessionEvent;
use sivtr_core::studio;

/// What a save or diff freezes: marked WorkSet anchors, or one whole session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StudioTarget {
    /// WorkRef anchors from the picker's WorkSet selection.
    Selection(Vec<WorkRef>),
    /// The focused session's canonical id, captured whole.
    Session(String),
}

/// A saved revision and how many items it froze.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedRevision {
    pub(crate) revision: String,
    pub(crate) item_count: usize,
}

/// Where one catalog entry came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VersionKind {
    View,
    History,
    Checkpoint,
    ThreadVersion,
}

impl VersionKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::History => "history",
            Self::Checkpoint => "checkpoint",
            Self::ThreadVersion => "thread",
        }
    }
}

/// One saved view, history entry, or checkpoint addressable by the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VersionEntry {
    pub(crate) kind: VersionKind,
    pub(crate) name: String,
    pub(crate) revision: String,
    pub(crate) op: String,
    pub(crate) created: String,
}

/// One item of an opened revision, keeping its WorkRef provenance visible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShownItem {
    pub(crate) position: usize,
    pub(crate) kind: String,
    pub(crate) index: u64,
    pub(crate) source: String,
    pub(crate) reference: Option<String>,
    pub(crate) summary: String,
}

/// A frozen revision opened for the picker preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShownRevision {
    pub(crate) revision: String,
    pub(crate) items: Vec<ShownItem>,
}

/// One changed position between two revisions, summarized for preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RevisionChange {
    pub(crate) index: usize,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
}

/// Preview of the selected WorkSet against an opened revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RevisionDiff {
    pub(crate) left: String,
    pub(crate) right: String,
    pub(crate) changes: Vec<RevisionChange>,
}

#[derive(Deserialize)]
struct RevisionResponse {
    revision: String,
    items: Vec<Value>,
}

#[derive(Deserialize)]
struct ForkResponse {
    session_id: String,
}

#[derive(Deserialize)]
struct CheckpointResponse {
    checkpoint: String,
    revision: String,
}

#[derive(Deserialize)]
struct ListRow {
    name: String,
    revision: String,
    #[serde(default)]
    op: String,
    #[serde(default)]
    created: String,
}

#[derive(Deserialize)]
struct DiffResponse {
    changes: Vec<RawChange>,
}

#[derive(Deserialize)]
struct RawChange {
    index: usize,
    #[serde(default)]
    before: Option<Value>,
    #[serde(default)]
    after: Option<Value>,
}

/// Save the target as one named, frozen revision.
pub(crate) fn save(
    conn: &rusqlite::Connection,
    target: &StudioTarget,
    name: &str,
) -> Result<SavedRevision> {
    let request = target_request(target, Some(name))?;
    let response = studio::execute(conn, request).context("Failed to save the work version")?;
    parse_saved_revision(response)
}

fn resolve_studio_revision(conn: &rusqlite::Connection, revision: &str) -> String {
    if sivtr_core::thread::store::init(conn).is_ok()
        && sivtr_core::thread::store::read_version(conn, revision).is_ok()
    {
        if let Ok(materialized) = sivtr_core::thread::materialize_version_revision(conn, revision) {
            return materialized;
        }
    }
    revision.to_owned()
}

/// List saved views, checkpoints, and the history of every saved view.
pub(crate) fn catalog(conn: &rusqlite::Connection) -> Result<Vec<VersionEntry>> {
    let views = list_rows(conn, json!({"op": "views"}), "read work views")?;
    let view_names: Vec<String> = views.iter().map(|row| row.name.clone()).collect();
    let mut entries: Vec<VersionEntry> = views
        .into_iter()
        .map(|row| version_entry(VersionKind::View, row))
        .collect();
    for row in list_rows(conn, json!({"op": "checkpoints"}), "read work checkpoints")? {
        entries.push(version_entry(VersionKind::Checkpoint, row));
    }
    for name in view_names {
        for row in list_rows(
            conn,
            json!({"op": "history", "name": name}),
            "read work version history",
        )? {
            entries.push(version_entry(VersionKind::History, row));
        }
    }
    if sivtr_core::thread::migrate_all(conn).is_ok() {
        let _ = sivtr_core::thread::store::init(conn);
        if let Ok((_, threads)) =
            sivtr_core::thread::store::list_threads_query(conn, None, true, false, None, 0, 0)
        {
            for thread in threads {
                if let Ok(versions) = sivtr_core::thread::store::version_history(conn, &thread.id) {
                    for version in versions {
                        entries.push(VersionEntry {
                            kind: VersionKind::ThreadVersion,
                            name: format!("{} {}", thread.title, short_hash(&version.id)),
                            revision: version.id,
                            op: version.relation.as_str().to_owned(),
                            created: version.created_at,
                        });
                    }
                }
            }
        }
    }
    Ok(entries)
}

fn short_hash(value: &str) -> String {
    value.chars().take(8).collect()
}

/// Open one saved revision and project its items for display.
pub(crate) fn show_revision(conn: &rusqlite::Connection, revision: &str) -> Result<ShownRevision> {
    let revision = validate_revision(revision, "revision")?;
    let studio_revision = resolve_studio_revision(conn, &revision);
    let response = studio::execute(conn, json!({"op": "show", "revision": studio_revision}))
        .context("Failed to open the work revision")?;
    let response: RevisionResponse =
        serde_json::from_value(response).context("studio returned an invalid revision payload")?;
    anyhow::ensure!(
        response.revision == revision || response.revision == studio_revision,
        "studio returned revision `{}` for requested `{revision}`",
        response.revision
    );
    let mut items = Vec::with_capacity(response.items.len());
    for (position, item) in response.items.iter().enumerate() {
        let kind = item
            .get("kind")
            .and_then(Value::as_str)
            .context("studio returned an item without a kind")?
            .to_owned();
        let index = item
            .get("index")
            .and_then(Value::as_u64)
            .context("studio returned an item without an index")?;
        let source = item
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let reference = item
            .get("record_ref")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                item.pointer("/value/work_ref")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
        items.push(ShownItem {
            position: position + 1,
            kind,
            index,
            source,
            reference,
            summary: summarize_item(item),
        });
    }
    Ok(ShownRevision { revision, items })
}

/// Compare two frozen revisions.
pub(crate) fn diff_revisions(
    conn: &rusqlite::Connection,
    left: &str,
    right: &str,
) -> Result<RevisionDiff> {
    let left = validate_revision(left, "left revision")?;
    let right = validate_revision(right, "right revision")?;
    let studio_left = resolve_studio_revision(conn, &left);
    let studio_right = resolve_studio_revision(conn, &right);
    let response = studio::execute(
        conn,
        json!({"op": "diff", "left": studio_left, "right": studio_right}),
    )
    .context("Failed to compare work revisions")?;
    let response: DiffResponse =
        serde_json::from_value(response).context("studio returned an invalid diff payload")?;
    let changes = response
        .changes
        .into_iter()
        .map(|change| RevisionChange {
            index: change.index,
            before: change.before.as_ref().map(describe_item),
            after: change.after.as_ref().map(describe_item),
        })
        .collect();
    Ok(RevisionDiff {
        left,
        right,
        changes,
    })
}

/// Freeze the current WorkSet selection or focused session without naming a
/// view, then diff it against an already opened revision.
pub(crate) fn preview_target_diff(
    conn: &rusqlite::Connection,
    target: &StudioTarget,
    against: &str,
) -> Result<RevisionDiff> {
    let against = validate_revision(against, "against revision")?;
    let right = target_revision(conn, target)?;
    diff_revisions(conn, &against, &right)
}

/// Capture and freeze the target without moving a view head.
pub(crate) fn target_revision(
    conn: &rusqlite::Connection,
    target: &StudioTarget,
) -> Result<String> {
    let request = target_request(target, None)?;
    let response =
        studio::execute(conn, request).context("Failed to freeze the current selection")?;
    let response: RevisionResponse =
        serde_json::from_value(response).context("studio returned an invalid revision payload")?;
    anyhow::ensure!(
        !response.revision.trim().is_empty(),
        "studio returned an empty revision"
    );
    Ok(response.revision)
}

/// Fork a saved revision into a new local archive session.
pub(crate) fn fork(conn: &rusqlite::Connection, revision: &str) -> Result<String> {
    let resolved = resolve_studio_revision(conn, revision);
    let response = studio::execute(conn, fork_request(&resolved)?)
        .context("Failed to fork the work version")?;
    let response: ForkResponse =
        serde_json::from_value(response).context("studio returned an invalid fork payload")?;
    anyhow::ensure!(
        !response.session_id.trim().is_empty(),
        "studio returned an empty session id"
    );
    Ok(response.session_id)
}

/// Undo one view head, requiring the caller's observed head for CAS.
pub(crate) fn undo(
    conn: &rusqlite::Connection,
    name: &str,
    expected: &str,
) -> Result<SavedRevision> {
    move_view_head(conn, "undo", name, expected)
}

/// Redo one view head, requiring the caller's observed head for CAS.
pub(crate) fn redo(
    conn: &rusqlite::Connection,
    name: &str,
    expected: &str,
) -> Result<SavedRevision> {
    move_view_head(conn, "redo", name, expected)
}

fn move_view_head(
    conn: &rusqlite::Connection,
    op: &str,
    name: &str,
    expected: &str,
) -> Result<SavedRevision> {
    let name = validate_name(name)?;
    let expected = validate_revision(expected, "expected head")?;
    let response = studio::execute(conn, json!({"op": op, "name": name, "expected": expected}))
        .context("Failed to move the work version head")?;
    parse_saved_revision(response)
}

/// Restore a checkpoint into a new or existing named view.
///
/// Existing view names require the observed head as CAS `expected`; a stale
/// or missing expected head is rejected by Studio instead of overwriting.
pub(crate) fn restore_checkpoint(
    conn: &rusqlite::Connection,
    checkpoint: &str,
    name: &str,
    expected: Option<&str>,
) -> Result<SavedRevision> {
    let checkpoint = checkpoint.trim();
    anyhow::ensure!(!checkpoint.is_empty(), "no checkpoint selected");
    let name = validate_name(name)?;
    let mut request = json!({"op": "restore", "checkpoint": checkpoint, "name": name});
    set_expected(&mut request, expected)?;
    let response =
        studio::execute(conn, request).context("Failed to restore the work checkpoint")?;
    parse_saved_revision(response)
}

/// Point a new or existing named view at an already frozen revision.
pub(crate) fn save_revision_as_view(
    conn: &rusqlite::Connection,
    revision: &str,
    name: &str,
    expected: Option<&str>,
) -> Result<SavedRevision> {
    let revision = validate_revision(revision, "revision")?;
    let resolved = resolve_studio_revision(conn, &revision);
    let name = validate_name(name)?;
    let mut request = json!({"op": "show", "revision": resolved, "name": name});
    set_expected(&mut request, expected)?;
    let response =
        studio::execute(conn, request).context("Failed to save the revision as a view")?;
    parse_saved_revision(response)
}

/// Save a named checkpoint at one frozen revision.
pub(crate) fn create_checkpoint(
    conn: &rusqlite::Connection,
    revision: &str,
    name: &str,
) -> Result<()> {
    let revision = validate_revision(revision, "revision")?;
    let resolved = resolve_studio_revision(conn, &revision);
    let name = validate_name(name)?;
    let response = studio::execute(
        conn,
        json!({"op": "checkpoint", "revision": resolved, "name": name}),
    )
    .context("Failed to save the work checkpoint")?;
    let response: CheckpointResponse = serde_json::from_value(response)
        .context("studio returned an invalid checkpoint payload")?;
    anyhow::ensure!(
        response.checkpoint == name
            && (response.revision == revision || response.revision == resolved),
        "studio returned unexpected checkpoint provenance"
    );
    Ok(())
}

fn target_request(target: &StudioTarget, name: Option<&str>) -> Result<Value> {
    match target {
        StudioTarget::Selection(refs) => selection_request(refs, name),
        StudioTarget::Session(source) => capture_request(source, name),
    }
}

fn selection_request(refs: &[WorkRef], name: Option<&str>) -> Result<Value> {
    anyhow::ensure!(
        !refs.is_empty(),
        "the selection is empty; mark dialogues or blocks first"
    );
    anyhow::ensure!(
        refs.iter().all(|reference| reference.is_local()),
        "mounted remote selections cannot be saved; run it on the owning device"
    );
    let refs: Vec<String> = refs.iter().map(ToString::to_string).collect();
    let mut request = json!({
        "op": "selection",
        "refs": refs,
    });
    if let Some(name) = name {
        request["name"] = json!(validate_name(name)?);
    }
    Ok(request)
}

fn capture_request(source: &str, name: Option<&str>) -> Result<Value> {
    let source = source.trim();
    anyhow::ensure!(!source.is_empty(), "no session selected");
    let mut request = json!({
        "op": "capture",
        "source": source,
    });
    if let Some(name) = name {
        request["name"] = json!(validate_name(name)?);
    }
    Ok(request)
}

fn fork_request(revision: &str) -> Result<Value> {
    let revision = validate_revision(revision, "revision")?;
    Ok(json!({
        "op": "fork",
        "revision": revision,
    }))
}

fn set_expected(request: &mut Value, expected: Option<&str>) -> Result<()> {
    if let Some(expected) = expected {
        request["expected"] = json!(validate_revision(expected, "expected head")?);
    }
    Ok(())
}

fn parse_saved_revision(response: Value) -> Result<SavedRevision> {
    let response: RevisionResponse =
        serde_json::from_value(response).context("studio returned an invalid revision payload")?;
    anyhow::ensure!(
        !response.revision.trim().is_empty(),
        "studio returned an empty revision"
    );
    Ok(SavedRevision {
        revision: response.revision,
        item_count: response.items.len(),
    })
}

fn list_rows(conn: &rusqlite::Connection, request: Value, context: &str) -> Result<Vec<ListRow>> {
    let value = studio::execute(conn, request).with_context(|| format!("Failed to {context}"))?;
    let rows: Vec<ListRow> = serde_json::from_value(value)
        .with_context(|| format!("studio returned an invalid payload while trying to {context}"))?;
    for row in &rows {
        anyhow::ensure!(
            !row.name.trim().is_empty() && !row.revision.trim().is_empty(),
            "studio returned an incomplete entry while trying to {context}"
        );
    }
    Ok(rows)
}

fn version_entry(kind: VersionKind, row: ListRow) -> VersionEntry {
    VersionEntry {
        kind,
        name: row.name,
        revision: row.revision,
        op: row.op,
        created: row.created,
    }
}

fn validate_name(name: &str) -> Result<String> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "work version name is empty");
    Ok(name.to_owned())
}

fn validate_revision(revision: &str, label: &str) -> Result<String> {
    let revision = revision.trim();
    anyhow::ensure!(!revision.is_empty(), "{label} is empty");
    Ok(revision.to_owned())
}

fn describe_item(item: &Value) -> String {
    let kind = item.get("kind").and_then(Value::as_str).unwrap_or("item");
    let reference = item
        .get("record_ref")
        .and_then(Value::as_str)
        .or_else(|| item.pointer("/value/work_ref").and_then(Value::as_str));
    let summary = summarize_item(item);
    match reference {
        Some(reference) => format!("{kind} {reference}: {summary}"),
        None => format!("{kind}: {summary}"),
    }
}

fn summarize_item(item: &Value) -> String {
    let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
    let value = item.get("value").unwrap_or(&Value::Null);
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

#[cfg(test)]
mod tests {
    use super::*;
    use sivtr_core::archive::{schema, session_log, session_store, SessionOrigin};
    use sivtr_core::record::{MessageRole, WorkSessionRef, WorkTime, RECORD_SCHEMA_VERSION};
    use sivtr_core::session::{attachment_hash, Session, SessionId};

    fn record_fixture(session: &str, index: usize, text: &str) -> WorkRecord {
        WorkRecord {
            schema_version: RECORD_SCHEMA_VERSION,
            work_ref: WorkRef::terminal(session, index),
            session: WorkSessionRef {
                canonical_id: None,
                path: None,
                provider: None,
            },
            cwd: None,
            time: WorkTime::default(),
            status: None,
            title: format!("{session} {index}"),
            parts: vec![crate::test_fixtures::message_part(
                1,
                MessageRole::User,
                text,
            )],
        }
    }

    fn seed_captured(
        conn: &rusqlite::Connection,
        native_id: &str,
        text: &str,
    ) -> (String, WorkRef) {
        let record = record_fixture(native_id, 1, text);
        let reference = record.work_ref.clone();
        let session = Session::from_records(
            SessionId::new(native_id).expect("session id"),
            "terminal",
            vec![record],
        );
        let canonical = session_store::ingest(conn, &session, None, SessionOrigin::Import)
            .expect("seed session")
            .to_string();
        assert_eq!(reference.session(), canonical);
        (canonical, reference)
    }

    fn memory_archive() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().expect("in-memory archive");
        schema::init_schema(&conn).expect("archive schema");
        conn
    }

    #[test]
    fn selection_request_uses_display_refs() {
        let refs = vec![
            WorkRef::terminal("alpha", 2),
            WorkRef::terminal("alpha", 2).with_part(1),
        ];
        let request = selection_request(&refs, Some("  pinned  ")).expect("selection request");
        assert_eq!(request["op"], "selection");
        assert_eq!(request["name"], "pinned");
        assert_eq!(request["refs"][0], refs[0].to_string());
        assert_eq!(request["refs"][1], refs[1].to_string());
    }

    #[test]
    fn capture_request_names_the_canonical_source() {
        let request = capture_request("  canonical-id  ", Some("v1")).expect("capture request");
        assert_eq!(request["op"], "capture");
        assert_eq!(request["source"], "canonical-id");
        assert_eq!(request["name"], "v1");
        let unnamed = capture_request("canonical-id", None).expect("unnamed capture request");
        assert!(unnamed.get("name").is_none());
    }

    #[test]
    fn studio_requests_reject_empty_and_remote_input() {
        assert!(selection_request(&[], Some("name")).is_err());
        assert!(selection_request(&[WorkRef::terminal("alpha", 1)], Some("  ")).is_err());
        assert!(capture_request("  ", Some("name")).is_err());
        assert!(fork_request("  ").is_err());

        let remote = WorkRef::terminal("alpha", 1).with_named_scope("desk");
        let error = selection_request(std::slice::from_ref(&remote), Some("pinned"))
            .expect_err("mounted selection must be rejected");
        assert!(error.to_string().contains("mounted remote"));
        let conn = memory_archive();
        seed_captured(&conn, "alpha", "hello");
        let target = StudioTarget::Selection(vec![remote]);
        let error = target_revision(&conn, &target).expect_err("mounted target must be rejected");
        assert!(error.to_string().contains("mounted remote"));
    }

    #[test]
    fn catalog_show_restore_undo_and_diff_share_one_revision_identity() {
        let conn = memory_archive();
        let (_, reference) = seed_captured(&conn, "native-demo", "hello");
        let target = StudioTarget::Selection(vec![reference.clone()]);
        let saved = save(&conn, &target, "experiment").expect("save view");
        let reference_text = reference.to_string();

        let entries = catalog(&conn).expect("catalog");
        assert!(entries.iter().any(|entry| {
            entry.kind == VersionKind::View
                && entry.name == "experiment"
                && entry.revision == saved.revision
        }));
        assert!(entries
            .iter()
            .any(|entry| entry.kind == VersionKind::History && entry.name == "experiment"));

        let shown = show_revision(&conn, &saved.revision).expect("show revision");
        assert_eq!(shown.revision, saved.revision);
        assert_eq!(shown.items.len(), 1);
        assert_eq!(
            shown.items[0].reference.as_deref(),
            Some(reference_text.as_str())
        );
        assert!(shown.items[0].summary.contains("hello"));

        create_checkpoint(&conn, &saved.revision, "start").expect("checkpoint");
        assert!(catalog(&conn)
            .expect("catalog with checkpoint")
            .iter()
            .any(|entry| entry.kind == VersionKind::Checkpoint
                && entry.name == "start"
                && entry.revision == saved.revision));

        let restored =
            restore_checkpoint(&conn, "start", "restored", None).expect("restore checkpoint");
        assert_eq!(restored.revision, saved.revision);
        assert!(catalog(&conn)
            .expect("catalog with restored view")
            .iter()
            .any(|entry| entry.kind == VersionKind::View
                && entry.name == "restored"
                && entry.revision == saved.revision));

        let edit = json!({
            "op": "edit",
            "revision": saved.revision,
            "name": "experiment",
            "expected": saved.revision,
            "edits": [{"action": "mask", "index": 1, "path": "/parts/0/content/Text/content"}]
        });
        let edited = studio::execute(&conn, edit).expect("edit view");
        let edited_revision = edited["revision"]
            .as_str()
            .expect("edited revision")
            .to_owned();
        assert_ne!(edited_revision, saved.revision);

        let diff = preview_target_diff(&conn, &target, &edited_revision).expect("selection diff");
        assert_eq!(diff.left, edited_revision);
        assert_eq!(diff.right, saved.revision);
        assert_eq!(diff.changes.len(), 1);
        let change = &diff.changes[0];
        assert!(change
            .before
            .as_deref()
            .expect("before")
            .contains("[masked]"));
        let after = change.after.as_deref().expect("after");
        assert!(after.contains("hello"));
        assert!(after.contains(&reference_text));

        let undone = undo(&conn, "experiment", &edited_revision).expect("undo");
        assert_eq!(undone.revision, saved.revision);
        let redone = redo(&conn, "experiment", &saved.revision).expect("redo");
        assert_eq!(redone.revision, edited_revision);

        let stale = undo(&conn, "experiment", &saved.revision)
            .expect_err("stale CAS must not overwrite the moved head");
        assert!(format!("{stale:#}").contains("view conflict"));
        let head = catalog(&conn)
            .expect("catalog after conflict")
            .into_iter()
            .find(|entry| entry.kind == VersionKind::View && entry.name == "experiment")
            .expect("experiment view");
        assert_eq!(head.revision, edited_revision);
    }

    #[test]
    fn restore_rejects_stale_expected_head_without_overwriting() {
        let conn = memory_archive();
        let (_, reference) = seed_captured(&conn, "native-restore", "hello");
        let target = StudioTarget::Selection(vec![reference]);
        let saved = save(&conn, &target, "view-a").expect("save view-a");
        create_checkpoint(&conn, &saved.revision, "cp").expect("checkpoint");
        let error = restore_checkpoint(&conn, "cp", "view-a", Some("deadbeef"))
            .expect_err("stale expected head must be rejected");
        assert!(format!("{error:#}").contains("view conflict"));
        let head = catalog(&conn)
            .expect("catalog")
            .into_iter()
            .find(|entry| entry.kind == VersionKind::View && entry.name == "view-a")
            .expect("view-a");
        assert_eq!(head.revision, saved.revision);

        let error = restore_checkpoint(&conn, "cp", "view-a", None)
            .expect_err("missing expected for an existing view must be rejected");
        assert!(format!("{error:#}").contains("view conflict"));
    }

    #[test]
    fn fork_keeps_captured_attachments_and_local_protection() {
        let conn = memory_archive();
        let (canonical, _) = seed_captured(&conn, "native-fork", "hello");
        let row: i64 = conn
            .query_row(
                "SELECT id FROM sessions WHERE global_id=?1",
                [canonical.as_str()],
                |r| r.get(0),
            )
            .expect("source row");
        let bytes = b"fork-image";
        let hash = attachment_hash(bytes);
        session_log::replace_session_attachments(
            &conn,
            row,
            &[session_log::StoredAttachment {
                hash: hash.clone(),
                media_type: "image/png".into(),
                name: Some("shot.png".into()),
                at: None,
                data: bytes.to_vec(),
            }],
        )
        .expect("attach source");
        let saved = save(
            &conn,
            &StudioTarget::Session(canonical.clone()),
            "with-image",
        )
        .expect("save view");
        let child = fork(&conn, &saved.revision).expect("fork");
        let child_row: i64 = conn
            .query_row(
                "SELECT id FROM sessions WHERE global_id=?1",
                [child.as_str()],
                |r| r.get(0),
            )
            .expect("child row");
        let attachments = session_log::load_session_attachments(&conn, child_row)
            .expect("load child attachments");
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].hash, hash);
        assert_eq!(attachments[0].data, bytes);
        let sync: String = conn
            .query_row(
                "SELECT sync_mode FROM studio.studio_drive_policies WHERE canonical_id=?1",
                [child.as_str()],
                |r| r.get(0),
            )
            .expect("child policy");
        assert_eq!(sync, "local-only");
        let branch_revision: String = conn
            .query_row(
                "SELECT revision FROM studio.branches WHERE session=?1",
                [child.as_str()],
                |r| r.get(0),
            )
            .expect("branch provenance");
        assert_eq!(branch_revision, saved.revision);
        // The source session still exists unchanged with its attachment.
        assert_eq!(
            session_log::load_session_attachments(&conn, row)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn cli_tui_and_mcp_recognize_the_same_view_and_work_ref() {
        let root = tempfile::tempdir().expect("isolated temp home");
        let home = root.path().join("home");
        std::fs::create_dir_all(&home).expect("home dir");
        let _environment = crate::test_fixtures::EnvGuard::capture(&[
            "SIVTR_HOME",
            "HOME",
            "USERPROFILE",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ]);
        std::env::set_var("SIVTR_HOME", home.join("sivtr"));
        std::env::set_var("HOME", &home);
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("CODEX_HOME", home.join("codex"));
        std::env::set_var("CLAUDE_CONFIG_DIR", home.join("claude"));
        std::env::set_var("XDG_CONFIG_HOME", home.join("xdg-config"));
        std::env::set_var("XDG_DATA_HOME", home.join("xdg-data"));

        let conn = sivtr_core::archive::open().expect("isolated archive");
        let (_, reference) = seed_captured(&conn, "native-parity", "remember me");
        let reference_text = reference.to_string();
        // CLI invokes sivtr_core::studio::execute on this same archive.
        let saved = save(
            &conn,
            &StudioTarget::Selection(vec![reference.clone()]),
            "shared-view",
        )
        .expect("TUI save");
        let cli_show =
            sivtr_core::studio::execute(&conn, json!({"op": "show", "revision": saved.revision}))
                .expect("CLI-style show");
        assert_eq!(cli_show["revision"], saved.revision);
        assert_eq!(cli_show["items"][0]["record_ref"], reference_text);

        // TUI catalog/show see the same view and WorkRef.
        let tui_conn = sivtr_core::archive::open().expect("tui archive connection");
        let entries = catalog(&tui_conn).expect("TUI catalog");
        assert!(entries.iter().any(|entry| {
            entry.kind == VersionKind::View
                && entry.name == "shared-view"
                && entry.revision == saved.revision
        }));
        let shown = show_revision(&tui_conn, &saved.revision).expect("TUI show");
        assert_eq!(
            shown.items[0].reference.as_deref(),
            Some(reference_text.as_str())
        );

        // MCP tool handler opens the same archive and returns the same revision.
        let mcp_views = crate::mcp::state::run("studio", json!({"request": {"op": "views"}}))
            .expect("MCP views");
        assert_eq!(mcp_views[0]["name"], "shared-view");
        assert_eq!(mcp_views[0]["revision"], saved.revision);
        let mcp_show = crate::mcp::state::run(
            "studio",
            json!({"request": {"op": "show", "revision": saved.revision}}),
        )
        .expect("MCP show");
        assert_eq!(mcp_show["items"][0]["record_ref"], reference_text);

        // MCP edit moves the view head, and TUI sees the same new revision.
        let mcp_edit = crate::mcp::state::run(
            "studio",
            json!({"request": {
                "op": "edit",
                "revision": saved.revision,
                "name": "shared-view",
                "expected": saved.revision,
                "edits": [{"action": "mask", "index": 1, "path": "/parts/0/content/Text/content"}]
            }}),
        )
        .expect("MCP edit");
        let edited_revision = mcp_edit["revision"].as_str().expect("revision").to_owned();
        let tui_after = sivtr_core::archive::open().expect("fresh TUI connection");
        let entries = catalog(&tui_after).expect("TUI catalog after MCP edit");
        assert!(entries.iter().any(|entry| {
            entry.kind == VersionKind::View
                && entry.name == "shared-view"
                && entry.revision == edited_revision
        }));
        let shown = show_revision(&tui_after, &edited_revision).expect("TUI show edited");
        assert_eq!(
            shown.items[0].reference.as_deref(),
            Some(reference_text.as_str())
        );
        assert!(shown.items[0].summary.contains("[masked]"));
        let undone = undo(&tui_after, "shared-view", &edited_revision).expect("TUI undo");
        assert_eq!(undone.revision, saved.revision);
        let cli_after =
            sivtr_core::studio::execute(&conn, json!({"op": "show", "revision": edited_revision}))
                .expect("CLI still opens history revision");
        assert_eq!(cli_after["revision"], edited_revision);
    }
}

#[cfg(test)]
mod thread_overlay_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn overlay_catalog_and_show_include_thread_versions() {
        let _guard = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let dir = tempfile::tempdir().expect("home");
        std::env::set_var("SIVTR_HOME", dir.path());
        let conn = sivtr_core::archive::open().expect("archive");
        let record = crate::test_fixtures::chat_record(
            1,
            vec![crate::test_fixtures::message_part(
                1,
                sivtr_core::record::MessageRole::Assistant,
                "output",
            )],
        );
        let created = sivtr_core::thread::execute(
            &conn,
            json!({"op": "thread_create", "title": "Overlay Thread", "records": [record]}),
        )
        .expect("thread create");
        let thread_id = created["thread"]["id"].as_str().expect("thread id");
        let version = created["thread"]["head_version"].as_str().expect("version");
        let entries = catalog(&conn).expect("catalog");
        assert!(
            entries
                .iter()
                .any(|entry| entry.kind == VersionKind::ThreadVersion && entry.revision == version),
            "Thread versions are addressable from the overlay catalog"
        );
        let shown = show_revision(&conn, version).expect("show thread version");
        assert_eq!(shown.items.len(), 1);
        assert!(shown.items[0].summary.contains("output"));
        let _ = thread_id;
    }
}
