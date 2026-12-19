//! Safe disclosure projection for frozen Studio revisions.
//!
//! `disclose` turns a revision's working [`Item`](super::edit::Item) list into
//! the only shape allowed to leave this device: a normalized
//! [`ShareSelection`]. The projection
//!
//! - rebuilds session, record, part, and action identity from the revision
//!   alone (one synthetic terminal session, 1-based record and part positions),
//! - drops every source path and session metadata field (`cwd`,
//!   `WorkSessionRef::path`/`provider`, archive `source_path`, `workspace_key`,
//!   `project`, session `title`, timestamps, star and lineage fields),
//! - applies the shared credential redactor to every retained string.
//!
//! Native session events project to one synthetic record per event so the
//! original order survives: messages keep their role, tool calls and results
//! become text-only actions (call ids, timestamps, and every other event
//! metadata field are dropped), and attachment references keep their existing
//! hash-addressed path. Event kinds without that projection (`plan`,
//! `permission`, `usage`, `unknown`, and any future kind) are refused instead
//! of being partially disclosed.
//!
//! ```json
//! {"op":"disclose","revision":"<sha256>","include_attachments":true,"export":false}
//! ```
//!
//! [`execute`] is preview / pure export only: it never uploads, never writes a
//! share record, and never starts the daemon. `export: true` adds the full
//! projected records to the response; attachment payloads stay hash-addressed
//! and are not inlined. The real share path consumes [`selection`] so the
//! published bytes are built from the same projection the preview described.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, ensure, Context, Result};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};

use super::edit::MASK;
use super::{require_sha256, split_request, store, validate_attachment_name, validate_text};
use crate::archive::session_log::StoredAttachment;
use crate::archive::store::SessionRow;
use crate::cloud::{
    self, CapabilityScope, ShareSelection, ShareSessionSelection, ShareSource,
    MAX_ATTACHMENT_BUNDLE_BYTES,
};
use crate::privacy;
use crate::record::{
    MessageRole, WorkActionStatus, WorkActor, WorkContent, WorkContentBlock, WorkPart,
    WorkPartBody, WorkRecord, WorkRef, WorkSessionRef, WorkTarget, WorkTime, RECORD_SCHEMA_VERSION,
};
use crate::session::{SessionEvent, ToolStatus};

/// Marker written by [`privacy::redact_text`]. Only used for preview counts.
const REDACTED_MARK: &str = "[REDACTED]";
const MAX_MEDIA_TYPE_BYTES: usize = 128;
const MAX_TIMESTAMP_BYTES: usize = 128;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscloseRequest {
    revision: String,
    #[serde(default = "crate::cloud::default_include_attachments")]
    include_attachments: bool,
    #[serde(default)]
    export: bool,
}

/// One `SessionEvent::Attachment` reference. Unknown fields are rejected so a
/// derived event cannot smuggle extra payload past the projection.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachmentEvent {
    kind: String,
    media_type: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    at: Option<String>,
    hash: String,
    bytes: u64,
}

struct Projection {
    selection: ShareSelection,
    digest: String,
    redactions: usize,
    warnings: Vec<String>,
    record_views: Vec<Value>,
    attachment_views: Vec<Value>,
    attachment_bytes: u64,
    record_bytes: u64,
}

/// Preview or purely export one safe disclosure projection.
///
/// The request keeps the outer `{op, ...}` envelope and must use
/// `op = "disclose"`. Unknown operations and fields are rejected.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let request = parse_disclose_request(request)?;
    let Projection {
        selection,
        digest,
        redactions,
        warnings,
        record_views,
        attachment_views,
        attachment_bytes,
        record_bytes,
    } = project(conn, &request)?;
    let session = selection
        .sessions
        .first()
        .context("disclosure projection has no session")?;
    let attachment_count = attachment_views.len();
    let attachments = Value::Array(attachment_views);
    let mut output = json!({
        "op": "disclose",
        "revision": request.revision,
        "digest": digest,
        "scope": selection.scope.label(),
        "include_attachments": request.include_attachments,
        "session": &session.row.session_id,
        "record_count": session.records.len(),
        "attachment_count": attachment_count,
        "attachment_bytes": attachment_bytes,
        "record_bytes": record_bytes,
        "redactions": redactions,
        "warnings": warnings,
        "records": record_views,
        "attachments": attachments.clone(),
    });
    if request.export {
        output["export"] = json!({
            "records": &session.records,
            "attachments": attachments,
        });
    }
    Ok(output)
}

/// Build the safe [`ShareSelection`] a share transport publishes.
///
/// The request uses the same `op = "disclose"` envelope as [`execute`]. The
/// returned selection carries the same synthetic identity and redacted bodies
/// the preview described, so callers must treat it as read-only output.
pub fn selection(conn: &Connection, request: Value) -> Result<ShareSelection> {
    let request = parse_disclose_request(request)?;
    Ok(project(conn, &request)?.selection)
}

fn parse_disclose_request(request: Value) -> Result<DiscloseRequest> {
    let (op, fields) = split_request(request)?;
    ensure!(
        op == "disclose",
        "unknown studio operation `{op}`; expected `disclose`"
    );
    serde_json::from_value(Value::Object(fields)).context("invalid `disclose` request")
}

fn project(conn: &Connection, request: &DiscloseRequest) -> Result<Projection> {
    require_sha256(&request.revision, "revision")?;
    store::init(conn).context("failed to open the revision store")?;
    let items = store::items(conn, &request.revision)
        .with_context(|| format!("failed to load revision `{}`", request.revision))?;
    ensure!(
        !items.is_empty(),
        "revision `{}` has no items; nothing can be disclosed",
        request.revision
    );

    let session_id = snapshot_session_id(&request.revision);
    let mut records = Vec::new();
    let mut attachments = Vec::new();
    let mut attachment_views = Vec::new();
    let mut seen_attachments = BTreeSet::new();
    let mut attachment_bytes = 0_u64;
    let mut redactions = 0_usize;
    let mut warnings = BTreeSet::new();
    let mut tool_names = BTreeMap::new();

    for (position, item) in items.iter().enumerate() {
        let context = format!("revision item {}", position + 1);
        item.validate().with_context(|| context.clone())?;
        match item.kind.as_str() {
            "record" => {
                let value: WorkRecord = serde_json::from_value(item.value.clone())
                    .with_context(|| format!("{context} is not a captured WorkRecord"))?;
                records.push(project_record(value, &session_id, records.len() + 1)?);
            }
            "event" => match event_kind(&item.value, &context)? {
                "attachment" => {
                    let event = attachment_event(&item.value, &context)?;
                    let name = event
                        .name
                        .as_deref()
                        .map(privacy::redact_text)
                        .transpose()?;
                    // Attachment timestamps are source metadata, like record and
                    // part times; omit them from the disclosed projection.
                    let at = None;
                    let key = (
                        event.hash.clone(),
                        event.media_type.clone(),
                        name.clone(),
                        at.clone(),
                    );
                    if !seen_attachments.insert(key) {
                        continue;
                    }
                    let bytes = if request.include_attachments {
                        let data = store::blob(conn, &event.hash).with_context(|| {
                            format!("{context} attachment `{}` is not stored", event.hash)
                        })?;
                        ensure!(
                            data.len() as u64 == event.bytes,
                            "{context} attachment declares {} bytes but the stored payload has {}",
                            event.bytes,
                            data.len()
                        );
                        attachment_bytes = attachment_bytes.saturating_add(data.len() as u64);
                        ensure!(
                            attachment_bytes <= MAX_ATTACHMENT_BUNDLE_BYTES,
                            "disclosure attachments total {} MiB, over the {} MiB share limit",
                            attachment_bytes / (1024 * 1024),
                            MAX_ATTACHMENT_BUNDLE_BYTES / (1024 * 1024)
                        );
                        attachments.push(StoredAttachment {
                            hash: event.hash.clone(),
                            media_type: event.media_type.clone(),
                            name: name.clone(),
                            at: at.clone(),
                            data,
                        });
                        event.bytes
                    } else {
                        event.bytes
                    };
                    let view = json!({
                        "hash": event.hash,
                        "media_type": event.media_type,
                        "name": name,
                        "at": at,
                        "bytes": bytes,
                        "included": request.include_attachments,
                    });
                    scan_privacy(&view, &mut redactions, &mut warnings)?;
                    attachment_views.push(view);
                }
                "message" | "tool_call" | "tool_update" => {
                    let event: SessionEvent = serde_json::from_value(item.value.clone())
                        .with_context(|| format!("{context} is not a native SessionEvent"))?;
                    let index = records.len() + 1;
                    let record = project_event(event, &mut tool_names, &session_id, index)?;
                    records.push(project_record(record, &session_id, index)?);
                }
                other => bail!(
                    "{context} is a native `{other}` event; only messages, tool calls, tool results, and attachment references can be disclosed safely"
                ),
            },
            other => bail!("{context} has unsupported kind `{other}`"),
        }
    }

    ensure!(
        !records.is_empty(),
        "revision `{}` has no captured records; only native messages, tool calls, tool results, captured records, and attachment references can be disclosed safely",
        request.revision
    );
    let record_count = i64::try_from(records.len()).context("revision has too many records")?;
    let mut record_views = Vec::with_capacity(records.len());
    let mut record_bytes = 0_u64;
    for record in &records {
        let encoded = serde_json::to_vec(record).context("failed to encode a projected record")?;
        record_bytes = record_bytes.saturating_add(encoded.len() as u64);
        let value = serde_json::to_value(record).context("failed to inspect a projected record")?;
        scan_privacy(&value, &mut redactions, &mut warnings)?;
        record_views.push(json!({
            "ref": record.work_ref.to_string(),
            "title": &record.title,
            "parts": record.parts.len(),
            "bytes": encoded.len(),
        }));
    }
    // The hosted share service rejects a decoded bundle over this limit, and
    // the bundle carries the canonical JSONL records (one trailing newline per
    // record) plus the included attachment payloads. Reject at preview time so
    // a reviewed digest never names a payload that cannot be published.
    let payload_bytes = record_bytes
        .saturating_add(records.len() as u64)
        .saturating_add(attachment_bytes);
    ensure!(
        payload_bytes <= MAX_ATTACHMENT_BUNDLE_BYTES,
        "disclosure payload is {payload_bytes} bytes, over the {} MiB share limit; exclude attachments or narrow the revision",
        MAX_ATTACHMENT_BUNDLE_BYTES / (1024 * 1024)
    );

    let row = SessionRow {
        row_id: 0,
        provider: "terminal".to_string(),
        session_id: session_id.clone(),
        global_id: crate::record::global_session_id(None, &session_id),
        source_path: String::new(),
        cwd: None,
        workspace_key: String::new(),
        title: None,
        project: String::new(),
        starred: false,
        started_at: None,
        ended_at: None,
        record_count,
        mtime_secs: 0,
        mtime_nanos: 0,
        size: 0,
        files_fingerprint: 0,
        content_revision: 0,
        cloud_backed: false,
        parent_session_id: None,
        relation: None,
    };
    let scope = CapabilityScope::Selection(vec![format!("{}/{}", row.provider, row.session_id)]);
    let selection = ShareSelection {
        scope: scope.clone(),
        source: ShareSource::Scope(scope),
        sessions: vec![ShareSessionSelection {
            row,
            records,
            attachments,
        }],
        include_attachments: request.include_attachments,
    };
    let digest = cloud::selection_digest(&selection).context("failed to digest the disclosure")?;
    Ok(Projection {
        selection,
        digest,
        redactions,
        warnings: warnings.into_iter().collect(),
        record_views,
        attachment_views,
        attachment_bytes,
        record_bytes,
    })
}

/// Rebuild one record as a disclosure projection: new session/record identity,
/// no source location or timing, redacted text, renumbered parts and action
/// ids.
///
/// A captured record's title is derived from its body, so after any body edit
/// (mask, replace, field_hide, field_encrypt) the stored title may still hold
/// the original text. Rebuild the title from the projected parts unless the
/// title itself is an explicit hide/mask/encryption placeholder: an explicitly
/// hidden title stays hidden instead of being restored from other content.
fn project_record(record: WorkRecord, session: &str, index: usize) -> Result<WorkRecord> {
    let mut record = privacy::redact_record(&record)?;
    record.schema_version = RECORD_SCHEMA_VERSION;
    record.work_ref = WorkRef::terminal(session, index);
    record.session = WorkSessionRef {
        canonical_id: Some(session.to_string()),
        path: None,
        provider: None,
    };
    record.cwd = None;
    record.time = WorkTime::default();
    for (position, part) in record.parts.iter_mut().enumerate() {
        part.seq = position + 1;
        part.occurred_at = None;
        if let WorkPartBody::Action { id, .. } = &mut part.body {
            *id = format!("p{}", position + 1);
        }
    }
    if !title_is_explicitly_protected(&record.title) {
        record.title = title_from_parts(&record.parts);
    }
    Ok(record)
}

/// Titles that were explicitly masked, hidden, or encrypted are disclosure
/// placeholders, not derived text; never replace them from projected content.
fn title_is_explicitly_protected(title: &str) -> bool {
    title.contains(MASK)
        || title == super::field::HIDDEN
        || title.starts_with(super::field::ENVELOPE_PREFIX)
}

/// Project one native event into a disclosure-safe record.
///
/// The synthetic record carries exactly one part, so concatenating records in
/// revision order reproduces the original event order. Tool call ids and event
/// timestamps never reach the record; a tool result borrows the call's tool
/// name when that call was seen earlier, without carrying the id along.
fn project_event(
    event: SessionEvent,
    tool_names: &mut BTreeMap<String, String>,
    session: &str,
    index: usize,
) -> Result<WorkRecord> {
    let part = match event {
        SessionEvent::Message { role, text, .. } => WorkPart {
            seq: 1,
            occurred_at: None,
            body: WorkPartBody::Message {
                role,
                label: None,
                content: WorkContent::Text {
                    content: text,
                    ansi: None,
                },
            },
        },
        SessionEvent::ToolCall {
            call_id,
            name,
            input,
            status,
        } => {
            if !call_id.is_empty() {
                tool_names.insert(call_id, name.clone());
            }
            WorkPart {
                seq: 1,
                occurred_at: None,
                body: WorkPartBody::Action {
                    id: "p1".to_string(),
                    actor: WorkActor::Agent,
                    target: WorkTarget::Tool {
                        name: non_empty(name),
                    },
                    title: None,
                    input: Some(WorkContent::Text {
                        content: WorkContent::Json(input).text().into_owned(),
                        ansi: None,
                    }),
                    output: Vec::new(),
                    status: action_status(status),
                    exit_code: None,
                },
            }
        }
        SessionEvent::ToolUpdate {
            call_id,
            status,
            output,
        } => WorkPart {
            seq: 1,
            occurred_at: None,
            body: WorkPartBody::Action {
                id: "p1".to_string(),
                actor: WorkActor::Agent,
                target: WorkTarget::Tool {
                    name: tool_names.get(&call_id).and_then(|name| non_empty(name.clone())),
                },
                title: None,
                input: None,
                output: output
                    .filter(|text| !text.is_empty())
                    .map(|content| WorkContentBlock {
                        content: WorkContent::Text {
                            content,
                            ansi: None,
                        },
                        start_line: None,
                    })
                    .into_iter()
                    .collect(),
                status: action_status(status),
                exit_code: None,
            },
        },
        SessionEvent::Plan { .. }
        | SessionEvent::Permission { .. }
        | SessionEvent::Usage { .. }
        | SessionEvent::Attachment { .. }
        | SessionEvent::Unknown { .. } => bail!(
            "native event kind has no safe disclosure projection; only messages, tool calls, and tool results are supported"
        ),
    };
    let title = title_from_parts(std::slice::from_ref(&part));
    Ok(WorkRecord {
        schema_version: RECORD_SCHEMA_VERSION,
        work_ref: WorkRef::terminal(session, index),
        session: WorkSessionRef {
            canonical_id: Some(session.to_string()),
            path: None,
            provider: None,
        },
        cwd: None,
        time: WorkTime::default(),
        status: None,
        title,
        parts: vec![part],
    })
}

fn action_status(status: ToolStatus) -> WorkActionStatus {
    match status {
        ToolStatus::Pending => WorkActionStatus::Pending,
        ToolStatus::InProgress => WorkActionStatus::InProgress,
        ToolStatus::Completed => WorkActionStatus::Completed,
        ToolStatus::Failed => WorkActionStatus::Failed,
    }
}

fn non_empty(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

/// First display line of a record's projected parts, nearest to the archive
/// title rule: user text, then assistant text, then anything. When used to
/// rebuild a title, the parts are already masked and redacted, so the result
/// cannot repeat removed content.
fn title_from_parts(parts: &[WorkPart]) -> String {
    let joined = |roles: &[MessageRole]| {
        let mut text = String::new();
        for part in parts.iter().filter(|part| {
            part.message_role()
                .is_some_and(|role| roles.contains(&role))
        }) {
            join_text(&mut text, &part.text());
        }
        text
    };
    let user = joined(&[MessageRole::User]);
    if !user.trim().is_empty() {
        return preview_text(&user);
    }
    let assistant = joined(&[MessageRole::Assistant]);
    if !assistant.trim().is_empty() {
        return preview_text(&assistant);
    }
    let mut text = String::new();
    for part in parts {
        join_text(&mut text, &part.text());
    }
    preview_text(&text)
}

fn join_text(output: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !output.is_empty() {
        output.push_str("\n\n");
    }
    output.push_str(text);
}

fn preview_text(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("## ") && !line.starts_with("<:"))
        .unwrap_or("<empty>")
        .chars()
        .take(80)
        .collect()
}

fn event_kind<'a>(value: &'a Value, context: &str) -> Result<&'a str> {
    value
        .get("kind")
        .and_then(Value::as_str)
        .with_context(|| format!("{context} event is missing a string `kind`"))
}

fn attachment_event(value: &Value, context: &str) -> Result<AttachmentEvent> {
    let event: AttachmentEvent = serde_json::from_value(value.clone())
        .with_context(|| format!("{context} attachment event is invalid"))?;
    ensure!(
        event.kind == "attachment",
        "{context} event is not an attachment"
    );
    require_sha256(&event.hash, &format!("{context} attachment `hash`"))?;
    validate_text(
        &event.media_type,
        "`media_type`",
        MAX_MEDIA_TYPE_BYTES,
        context,
    )?;
    if let Some(name) = event.name.as_deref() {
        validate_attachment_name(name, context)?;
    }
    if let Some(at) = event.at.as_deref() {
        validate_text(at, "`at`", MAX_TIMESTAMP_BYTES, context)?;
    }
    Ok(event)
}

/// One synthetic session id per revision. The revision hash is content
/// addressing, not source identity, and the UUID keeps it opaque on the wire.
fn snapshot_session_id(revision: &str) -> String {
    let digest = uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_URL,
        format!("sivtr:studio:disclose:{revision}").as_bytes(),
    );
    format!("studio-{digest}")
}

/// Count redaction markers and collect non-mutating disclosure warnings from
/// the already-projected values. Paths and emails stay as content (the shared
/// redactor only warns about them); the preview surfaces the warning kinds.
fn scan_privacy(
    value: &Value,
    redactions: &mut usize,
    warnings: &mut BTreeSet<String>,
) -> Result<()> {
    match value {
        Value::String(text) => {
            *redactions += text.matches(REDACTED_MARK).count();
            let (_, report) = privacy::redact_text_with_report(text)?;
            warnings.extend(report.warnings);
        }
        Value::Array(items) => {
            for item in items {
                scan_privacy(item, redactions, warnings)?;
            }
        }
        Value::Object(object) => {
            for item in object.values() {
                scan_privacy(item, redactions, warnings)?;
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentProvider;
    use crate::record::{
        MessageRole, WorkActionStatus, WorkActor, WorkContent, WorkContentBlock, WorkOutcome,
        WorkPart, WorkStatus, WorkTarget, WorkTime,
    };
    use crate::studio::edit::{apply, Edit, Item};
    use serde_json::json;

    fn sample_record(index: usize) -> WorkRecord {
        WorkRecord {
            schema_version: 3,
            work_ref: WorkRef::agent(AgentProvider::Claude, "native-session", index),
            session: WorkSessionRef {
                canonical_id: Some("origin-session".to_string()),
                path: Some("/home/alice/.claude/projects/origin.jsonl".to_string()),
                provider: Some(AgentProvider::Claude),
            },
            cwd: Some("/home/alice/private-repo".to_string()),
            time: WorkTime::from_components(
                Some("2026-12-14T00:00:00Z".to_string()),
                Some("2026-12-14T00:00:01Z".to_string()),
                None,
            ),
            status: Some(WorkStatus {
                outcome: WorkOutcome::Success,
                exit_code: Some(0),
            }),
            title: "cargo test ghp_aBcDeF0123456789ghij".to_string(),
            parts: vec![WorkPart {
                seq: 7,
                occurred_at: Some("2026-12-14T00:00:00Z".to_string()),
                body: WorkPartBody::Action {
                    id: "toolu_original".to_string(),
                    actor: WorkActor::Agent,
                    target: WorkTarget::Shell,
                    title: Some("run the suite".to_string()),
                    input: Some(WorkContent::Text {
                        content: "cargo test".to_string(),
                        ansi: None,
                    }),
                    output: vec![WorkContentBlock {
                        content: WorkContent::Text {
                            content: "ok ghp_aBcDeF0123456789ghij alice@example.com".to_string(),
                            ansi: None,
                        },
                        start_line: None,
                    }],
                    status: WorkActionStatus::Completed,
                    exit_code: Some(0),
                },
            }],
        }
    }

    fn record_item(index: u64, record: &WorkRecord) -> Item {
        Item {
            source: "origin-session".to_string(),
            revision: "origin-revision".to_string(),
            index,
            kind: "record".to_string(),
            record_ref: Some(record.work_ref.to_string()),
            value: serde_json::to_value(record).expect("encode the test record"),
        }
    }

    fn attachment_item(index: u64, hash: &str, bytes: u64, name: &str) -> Item {
        Item {
            source: "origin-session".to_string(),
            revision: "origin-revision".to_string(),
            index,
            kind: "event".to_string(),
            record_ref: None,
            value: json!({
                "kind": "attachment",
                "media_type": "image/png",
                "name": name,
                "at": "2026-12-14T00:00:00Z",
                "hash": hash,
                "bytes": bytes,
            }),
        }
    }

    fn event_item(index: u64, event: serde_json::Value) -> Item {
        Item {
            source: "origin-session".to_string(),
            revision: "origin-revision".to_string(),
            index,
            kind: "event".to_string(),
            record_ref: None,
            value: event,
        }
    }

    fn save_revision(conn: &Connection, items: &[Item]) -> String {
        store::init(conn).expect("initialize the revision store");
        store::save(conn, items).expect("save the test revision")
    }

    #[test]
    fn disclose_rebuilds_identity_and_strips_source_metadata() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let revision = save_revision(&conn, &[record_item(1, &sample_record(3))]);
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision,"export":true}),
        )
        .expect("disclose");
        let projected: WorkRecord = serde_json::from_value(output["export"]["records"][0].clone())
            .expect("projected record");
        let synthetic = projected
            .session
            .canonical_id
            .clone()
            .expect("synthetic session id");
        assert!(synthetic.starts_with("studio-"));
        assert_eq!(projected.session.path, None);
        assert_eq!(projected.session.provider, None);
        assert_eq!(projected.cwd, None);
        assert_eq!(projected.work_ref.index(), 1);
        assert_eq!(
            projected.work_ref.session(),
            crate::record::global_session_id(None, &synthetic)
        );
        assert_eq!(projected.parts[0].seq, 1);
        match &projected.parts[0].body {
            WorkPartBody::Action { id, .. } => assert_eq!(id, "p1"),
            other => panic!("expected an action part, got {other:?}"),
        }
        assert!(projected.title.contains("[REDACTED]"));
        assert!(!projected.title.contains("ghp_"));
        let encoded = serde_json::to_string(&projected).expect("encode projected");
        assert!(!encoded.contains("origin-session"));
        assert!(!encoded.contains("origin.jsonl"));
        assert!(!encoded.contains("toolu_original"));
        assert!(!encoded.contains("/home/alice"));
        assert_eq!(output["record_count"].as_u64(), Some(1));
        // The secret appears in the projected body and again in the title
        // derived from it, so the preview counts both redactions.
        assert_eq!(output["redactions"].as_u64(), Some(2));
        assert!(output["warnings"]
            .as_array()
            .expect("warnings")
            .iter()
            .any(|warning| warning.as_str() == Some("email")));
    }

    #[test]
    fn selection_exposes_only_synthetic_session_metadata() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let revision = save_revision(&conn, &[record_item(1, &sample_record(1))]);
        let selection =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        assert_eq!(selection.sessions.len(), 1);
        let row = &selection.sessions[0].row;
        assert_eq!(row.provider, "terminal");
        assert!(row.session_id.starts_with("studio-"));
        assert_eq!(
            row.global_id,
            crate::record::global_session_id(None, &row.session_id)
        );
        assert_eq!(row.source_path, "");
        assert_eq!(row.workspace_key, "");
        assert_eq!(row.project, "");
        assert_eq!(row.cwd, None);
        assert_eq!(row.title, None);
        assert!(!row.starred);
        assert_eq!(row.record_count, 1);
        assert!(selection
            .scope
            .label()
            .starts_with("selection:terminal/studio-"));
        assert!(selection.include_attachments);
    }

    #[test]
    fn disclosure_digest_is_deterministic() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let revision = save_revision(&conn, &[record_item(1, &sample_record(1))]);
        let first = execute(&conn, json!({"op":"disclose","revision":revision.clone()}))
            .expect("first preview");
        let second =
            execute(&conn, json!({"op":"disclose","revision":revision})).expect("second preview");
        assert_eq!(first["digest"], second["digest"]);
        assert!(first.get("export").is_none());
    }

    #[test]
    fn selection_digest_matches_preview_digest() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let revision = save_revision(&conn, &[record_item(1, &sample_record(1))]);
        let preview =
            execute(&conn, json!({"op":"disclose","revision":revision.clone()})).expect("preview");
        let selected =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        let selected_digest = crate::cloud::selection_digest(&selected).expect("digest");
        assert_eq!(
            selected_digest.as_str(),
            preview["digest"].as_str().expect("preview digest")
        );
    }

    #[test]
    fn disclosure_renumbers_records_in_selection_order() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let mut second = sample_record(9);
        second.title = "ignored stale title".to_string();
        let WorkPartBody::Action { output, .. } = &mut second.parts[0].body else {
            panic!("sample record must be an action");
        };
        output[0].content = WorkContent::Text {
            content: "second record".to_string(),
            ansi: None,
        };
        let revision = save_revision(
            &conn,
            &[record_item(2, &sample_record(5)), record_item(4, &second)],
        );
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision,"export":true}),
        )
        .expect("disclose");
        let records = output["export"]["records"]
            .as_array()
            .expect("exported records");
        let first: WorkRecord =
            serde_json::from_value(records[0].clone()).expect("first projected record");
        let second: WorkRecord =
            serde_json::from_value(records[1].clone()).expect("second projected record");
        assert_eq!(first.work_ref.index(), 1);
        assert_eq!(second.work_ref.index(), 2);
        assert_eq!(second.title, "second record");
    }

    #[test]
    fn attachments_are_loaded_and_can_be_excluded() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        store::init(&conn).expect("initialize the revision store");
        let data = b"png-bytes";
        let hash = store::put_blob(&conn, data).expect("store attachment payload");
        let revision = save_revision(
            &conn,
            &[
                record_item(1, &sample_record(1)),
                attachment_item(2, &hash, data.len() as u64, "shot.png"),
            ],
        );

        let output = execute(&conn, json!({"op":"disclose","revision":revision.clone()}))
            .expect("preview with attachments");
        assert_eq!(output["attachment_count"].as_u64(), Some(1));
        assert_eq!(output["attachments"][0]["included"].as_bool(), Some(true));
        assert!(output["attachments"][0]["at"].is_null());
        let selected = selection(&conn, json!({"op":"disclose","revision":revision.clone()}))
            .expect("selection with attachments");
        assert_eq!(selected.sessions[0].attachments.len(), 1);
        assert_eq!(selected.sessions[0].attachments[0].at, None);
        assert_eq!(selected.sessions[0].attachments[0].data, data.to_vec());

        let excluded = selection(
            &conn,
            json!({"op":"disclose","revision":revision,"include_attachments":false}),
        )
        .expect("selection without attachments");
        assert!(!excluded.include_attachments);
        assert!(excluded.sessions[0].attachments.is_empty());
    }

    #[test]
    fn native_events_project_in_order_without_metadata() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let revision = save_revision(
            &conn,
            &[
                event_item(
                    1,
                    json!({
                        "kind": "message",
                        "role": "user",
                        "text": "fix the build ghp_aBcDeF0123456789ghij",
                        "at": "2026-12-14T00:00:00Z",
                        "provider": "origin-session",
                    }),
                ),
                event_item(
                    2,
                    json!({
                        "kind": "tool_call",
                        "call_id": "toolu_native",
                        "name": "exec",
                        "input": {"command": "cargo test", "description": "run the suite"},
                        "status": "in_progress",
                    }),
                ),
                event_item(
                    3,
                    json!({
                        "kind": "tool_update",
                        "call_id": "toolu_native",
                        "status": "completed",
                        "output": "ok alice@example.com",
                    }),
                ),
                event_item(
                    4,
                    json!({
                        "kind": "message",
                        "role": "assistant",
                        "text": "done",
                        "at": "2026-12-14T00:00:02Z",
                    }),
                ),
            ],
        );
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision.clone(),"export":true}),
        )
        .expect("native events are disclosable");
        assert_eq!(output["record_count"].as_u64(), Some(4));
        assert_eq!(output["redactions"].as_u64(), Some(2));
        assert!(output["warnings"]
            .as_array()
            .expect("warnings")
            .iter()
            .any(|warning| warning.as_str() == Some("email")));

        let exported = output["export"]["records"]
            .as_array()
            .expect("exported records");
        let records: Vec<WorkRecord> = exported
            .iter()
            .cloned()
            .map(|value| serde_json::from_value(value).expect("projected record"))
            .collect();
        assert_eq!(
            records
                .iter()
                .map(|record| record.work_ref.index())
                .collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        let synthetic = records[0]
            .session
            .canonical_id
            .as_deref()
            .expect("synthetic session id");
        assert!(synthetic.starts_with("studio-"));
        assert!(records.iter().all(|record| record.cwd.is_none()));
        assert!(records
            .iter()
            .all(|record| record.parts[0].occurred_at.is_none()));

        match &records[0].parts[0].body {
            WorkPartBody::Message { role, content, .. } => {
                assert_eq!(*role, MessageRole::User);
                assert!(content.text().contains("fix the build"));
                assert!(content.text().contains("[REDACTED]"));
            }
            other => panic!("expected a user message, got {other:?}"),
        }
        match &records[1].parts[0].body {
            WorkPartBody::Action {
                target: WorkTarget::Tool { name: Some(name) },
                actor,
                input: Some(input),
                status,
                ..
            } => {
                assert_eq!(actor, &WorkActor::Agent);
                assert_eq!(name, "exec");
                assert_eq!(*status, WorkActionStatus::InProgress);
                assert!(input.text().contains("cargo test"));
            }
            other => panic!("expected a tool call, got {other:?}"),
        }
        match &records[2].parts[0].body {
            WorkPartBody::Action {
                target: WorkTarget::Tool { name: Some(name) },
                output,
                status,
                ..
            } => {
                assert_eq!(name, "exec");
                assert_eq!(*status, WorkActionStatus::Completed);
                assert_eq!(&*output[0].content.text(), "ok alice@example.com");
            }
            other => panic!("expected a tool result, got {other:?}"),
        }
        match &records[3].parts[0].body {
            WorkPartBody::Message { role, .. } => assert_eq!(*role, MessageRole::Assistant),
            other => panic!("expected an assistant message, got {other:?}"),
        }

        let encoded = serde_json::to_string(&records).expect("encode projected records");
        assert!(!encoded.contains("toolu_native"));
        assert!(!encoded.contains("2026-12-14T00:00:00Z"));
        assert!(!encoded.contains("origin-session"));
        assert!(!encoded.contains("ghp_"));
        for (view, record) in output["records"]
            .as_array()
            .expect("record views")
            .iter()
            .zip(&records)
        {
            assert_eq!(view["title"].as_str(), Some(record.title.as_str()));
            assert_eq!(
                view["ref"].as_str().expect("record ref"),
                record.work_ref.to_string()
            );
        }

        let selected =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        assert_eq!(
            serde_json::to_value(&selected.sessions[0].records).expect("encode selection"),
            output["export"]["records"]
        );
        assert_eq!(
            crate::cloud::selection_digest(&selected).expect("selection digest"),
            output["digest"].as_str().expect("preview digest")
        );
    }

    #[test]
    fn native_unrepresentable_events_are_refused_without_payload() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        for (event, kind) in [
            (
                json!({"kind":"unknown","event_kind":"skill","payload":{"text":"hidden payload"}}),
                "unknown",
            ),
            (json!({"kind":"plan","items":["hidden plan"]}), "plan"),
            (
                json!({"kind":"permission","request":"hidden request","decision":"allowed"}),
                "permission",
            ),
            (
                json!({"kind":"usage","input_tokens":1,"output_tokens":2,"model":"hidden model"}),
                "usage",
            ),
            (
                json!({"kind":"future_event","payload":{"hidden":"value"}}),
                "future_event",
            ),
        ] {
            let revision = save_revision(&conn, &[event_item(1, event)]);
            let error = execute(&conn, json!({"op":"disclose","revision":revision}))
                .expect_err("unrepresentable event must be refused");
            let message = format!("{error:#}");
            assert!(message.contains(kind), "{message}");
            assert!(
                message.contains("can be disclosed safely"),
                "refusal must be explicit: {message}"
            );
            assert!(
                !message.contains("hidden"),
                "refusal must not echo event content: {message}"
            );
        }
    }

    #[test]
    fn native_events_must_match_the_event_schema() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let malformed = save_revision(
            &conn,
            &[event_item(
                1,
                json!({"kind":"message","role":"wizard","text":"hidden text"}),
            )],
        );
        let error = execute(&conn, json!({"op":"disclose","revision":malformed}))
            .expect_err("malformed event must be refused");
        assert!(error.to_string().contains("not a native SessionEvent"));
        assert!(!format!("{error:#}").contains("hidden text"));

        let missing_kind = save_revision(&conn, &[event_item(1, json!({"text":"hi"}))]);
        let error = execute(&conn, json!({"op":"disclose","revision":missing_kind}))
            .expect_err("missing kind must be refused");
        assert!(error.to_string().contains("missing a string `kind`"));
    }

    #[test]
    fn masked_body_rebuilds_the_title_from_projected_parts() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let mut record = sample_record(1);
        record.title = "secret launch plan".to_string();
        let WorkPartBody::Action { output, .. } = &mut record.parts[0].body else {
            panic!("sample record must be an action");
        };
        output[0].content = WorkContent::Text {
            content: "secret launch plan".to_string(),
            ansi: None,
        };
        let mut items = vec![record_item(1, &record)];
        apply(
            &mut items,
            Edit::Mask {
                index: 1,
                path: "/parts/0/output/0/content/Text/content".to_string(),
            },
        )
        .expect("mask the body");
        let revision = save_revision(&conn, &items);
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision,"export":true}),
        )
        .expect("disclose");
        let projected: WorkRecord = serde_json::from_value(output["export"]["records"][0].clone())
            .expect("projected record");
        assert_eq!(projected.title, MASK);
        assert!(!serde_json::to_string(&projected)
            .expect("encode projected")
            .contains("secret launch plan"));
        assert_eq!(output["records"][0]["title"].as_str(), Some(MASK));
        let selected =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        assert_eq!(selected.sessions[0].records[0].title, MASK);
    }

    #[test]
    fn replaced_body_rebuilds_the_title_without_leaking_the_old_value() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let mut record = sample_record(1);
        record.title = "old secret command".to_string();
        let WorkPartBody::Action { output, .. } = &mut record.parts[0].body else {
            panic!("sample record must be an action");
        };
        output[0].content = WorkContent::Text {
            content: "old secret output".to_string(),
            ansi: None,
        };
        let mut items = vec![record_item(1, &record)];
        apply(
            &mut items,
            Edit::Replace {
                index: 1,
                path: "/parts/0/output/0/content/Text/content".to_string(),
                value: json!("replacement text"),
            },
        )
        .expect("replace the body");
        let revision = save_revision(&conn, &items);
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision.clone(),"export":true}),
        )
        .expect("disclose");
        let projected: WorkRecord = serde_json::from_value(output["export"]["records"][0].clone())
            .expect("projected record");
        assert_eq!(projected.title, "replacement text");
        let encoded_output = serde_json::to_string(&output).expect("encode preview");
        assert!(!encoded_output.contains("old secret"), "{encoded_output}");
        assert_eq!(output["records"][0]["title"], "replacement text");

        let selected =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        assert_eq!(selected.sessions[0].records[0].title, "replacement text");
        let encoded_selection =
            serde_json::to_string(&selected.sessions[0].records).expect("encode selection");
        assert!(
            !encoded_selection.contains("old secret"),
            "{encoded_selection}"
        );
    }

    #[test]
    fn field_hidden_body_rebuilds_the_title_without_leaking_the_old_value() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let mut record = sample_record(1);
        record.title = "old secret command".to_string();
        let WorkPartBody::Action { output, .. } = &mut record.parts[0].body else {
            panic!("sample record must be an action");
        };
        output[0].content = WorkContent::Text {
            content: "old secret output".to_string(),
            ansi: None,
        };
        let base = save_revision(&conn, &[record_item(1, &record)]);
        let hidden = crate::studio::field::execute(
            &conn,
            json!({
                "op":"field_hide",
                "revision":base,
                "fields":[{"index":1,"path":"/parts/0/output/0/content/Text/content"}],
            }),
        )
        .expect("hide the body field");
        let revision = hidden["revision"]
            .as_str()
            .expect("hidden revision")
            .to_string();
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision.clone(),"export":true}),
        )
        .expect("disclose");
        let projected: WorkRecord = serde_json::from_value(output["export"]["records"][0].clone())
            .expect("projected record");
        assert_eq!(projected.title, "[hidden]");
        let encoded_output = serde_json::to_string(&output).expect("encode preview");
        assert!(!encoded_output.contains("old secret"), "{encoded_output}");
        assert_eq!(output["records"][0]["title"], "[hidden]");

        let selected =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        assert_eq!(selected.sessions[0].records[0].title, "[hidden]");
        let encoded_selection =
            serde_json::to_string(&selected.sessions[0].records).expect("encode selection");
        assert!(
            !encoded_selection.contains("old secret"),
            "{encoded_selection}"
        );
    }

    #[test]
    fn explicitly_masked_or_hidden_title_is_not_restored_from_parts() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let mut record = sample_record(1);
        record.title = "secret title".to_string();
        let WorkPartBody::Action { output, .. } = &mut record.parts[0].body else {
            panic!("sample record must be an action");
        };
        output[0].content = WorkContent::Text {
            content: "visible body".to_string(),
            ansi: None,
        };

        let mut masked_items = vec![record_item(1, &record)];
        apply(
            &mut masked_items,
            Edit::Mask {
                index: 1,
                path: "/title".to_string(),
            },
        )
        .expect("mask the title");
        let masked_revision = save_revision(&conn, &masked_items);
        let masked_output = execute(
            &conn,
            json!({"op":"disclose","revision":masked_revision.clone(),"export":true}),
        )
        .expect("disclose masked title");
        let masked_record: WorkRecord =
            serde_json::from_value(masked_output["export"]["records"][0].clone())
                .expect("projected record");
        assert_eq!(masked_record.title, MASK);
        assert_eq!(masked_output["records"][0]["title"], MASK);
        let masked_selection =
            selection(&conn, json!({"op":"disclose","revision":masked_revision}))
                .expect("selection");
        assert_eq!(masked_selection.sessions[0].records[0].title, MASK);

        let base = save_revision(&conn, &[record_item(1, &record)]);
        let hidden = crate::studio::field::execute(
            &conn,
            json!({
                "op":"field_hide",
                "revision":base,
                "fields":[{"index":1,"path":"/title"}],
            }),
        )
        .expect("hide the title");
        let hidden_revision = hidden["revision"]
            .as_str()
            .expect("hidden revision")
            .to_string();
        let hidden_output = execute(
            &conn,
            json!({"op":"disclose","revision":hidden_revision.clone(),"export":true}),
        )
        .expect("disclose hidden title");
        let hidden_record: WorkRecord =
            serde_json::from_value(hidden_output["export"]["records"][0].clone())
                .expect("projected record");
        assert_eq!(hidden_record.title, "[hidden]");
        assert_eq!(hidden_output["records"][0]["title"], "[hidden]");
        let hidden_selection =
            selection(&conn, json!({"op":"disclose","revision":hidden_revision}))
                .expect("selection");
        assert_eq!(hidden_selection.sessions[0].records[0].title, "[hidden]");
    }

    #[test]
    fn projection_strips_record_and_part_timestamps_from_export_and_selection() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let revision = save_revision(&conn, &[record_item(1, &sample_record(1))]);
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision.clone(),"export":true}),
        )
        .expect("disclose");
        let projected: WorkRecord = serde_json::from_value(output["export"]["records"][0].clone())
            .expect("projected record");
        assert_eq!(projected.time, WorkTime::default());
        assert!(projected
            .parts
            .iter()
            .all(|part| part.occurred_at.is_none()));
        let encoded_output = serde_json::to_string(&output).expect("encode preview");
        assert!(!encoded_output.contains("2026-12-14T00:00:00Z"));

        let selected =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        let selected_record = &selected.sessions[0].records[0];
        assert_eq!(selected_record.time, WorkTime::default());
        assert!(selected_record
            .parts
            .iter()
            .all(|part| part.occurred_at.is_none()));
        let encoded_selection =
            serde_json::to_string(&selected.sessions[0].records).expect("encode selection");
        assert!(!encoded_selection.contains("2026-12-14T00:00:00Z"));
    }

    #[test]
    fn disclosure_refuses_unsafe_attachments() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        store::init(&conn).expect("initialize the revision store");
        let data = b"x";
        let hash = store::put_blob(&conn, data).expect("store attachment payload");

        let traversal = save_revision(
            &conn,
            &[
                record_item(1, &sample_record(1)),
                attachment_item(2, &hash, 1, "../evil.png"),
            ],
        );
        let error = execute(&conn, json!({"op":"disclose","revision":traversal}))
            .expect_err("traversal name must be refused");
        assert!(error.to_string().contains("single path component"));

        let mismatch = save_revision(
            &conn,
            &[
                record_item(1, &sample_record(1)),
                attachment_item(2, &hash, 99, "shot.png"),
            ],
        );
        let error = execute(&conn, json!({"op":"disclose","revision":mismatch}))
            .expect_err("size mismatch must be refused");
        assert!(error.to_string().contains("declares 99 bytes"));
    }

    #[test]
    fn encrypted_fields_disclose_only_the_ciphertext_envelope() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let base = save_revision(
            &conn,
            &[event_item(
                1,
                json!({
                    "kind": "message",
                    "role": "user",
                    "text": "PLAINTEXT_FIELD_SECRET",
                    "at": "2026-12-14T00:00:00Z",
                }),
            )],
        );
        let key = "ab".repeat(32);
        let encrypted = crate::studio::field::execute(
            &conn,
            json!({
                "op":"field_encrypt",
                "revision":base,
                "fields":[{"index":1,"path":"/text"}],
                "key":key,
            }),
        )
        .expect("encrypt field");
        let revision = encrypted["revision"]
            .as_str()
            .expect("revision")
            .to_string();
        let output = execute(
            &conn,
            json!({"op":"disclose","revision":revision.clone(),"export":true}),
        )
        .expect("disclose encrypted field");
        let encoded = serde_json::to_string(&output).expect("encode preview");
        assert!(!encoded.contains("PLAINTEXT_FIELD_SECRET"), "{encoded}");
        assert!(encoded.contains("sivtr-field-v1:"), "{encoded}");
        let selected =
            selection(&conn, json!({"op":"disclose","revision":revision})).expect("selection");
        assert!(!serde_json::to_string(&selected.sessions[0].records)
            .expect("encode selection")
            .contains("PLAINTEXT_FIELD_SECRET"));
        assert_eq!(
            crate::cloud::selection_digest(&selected).expect("digest"),
            output["digest"].as_str().expect("preview digest")
        );
    }

    #[test]
    fn disclosure_refuses_attachments_over_the_hosted_limit() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        store::init(&conn).expect("initialize the revision store");
        let payload = vec![b'x'; (MAX_ATTACHMENT_BUNDLE_BYTES as usize / 4) + 1];
        let hash = store::put_blob(&conn, &payload).expect("store oversized attachment");
        let mut items = vec![record_item(1, &sample_record(1))];
        for index in 0..4 {
            items.push(attachment_item(
                2 + index,
                &hash,
                payload.len() as u64,
                &format!("shot-{index}.png"),
            ));
        }
        let revision = save_revision(&conn, &items);
        let error = execute(
            &conn,
            json!({"op":"disclose","revision":revision.clone(),"include_attachments":true}),
        )
        .expect_err("over-limit attachments must be refused at preview");
        let message = format!("{error:#}");
        assert!(message.contains("over the 48 MiB share limit"), "{message}");
        let error = selection(
            &conn,
            json!({"op":"disclose","revision":revision,"include_attachments":true}),
        )
        .expect_err("over-limit selection must be refused before publish");
        assert!(format!("{error:#}").contains("over the 48 MiB share limit"));
        // Excluding attachment payloads keeps the same records publishable.
        let excluded = execute(
            &conn,
            json!({"op":"disclose","revision":save_revision(&conn, &items),"include_attachments":false}),
        )
        .expect("metadata-only preview stays within the limit");
        assert_eq!(excluded["attachment_count"].as_u64(), Some(4));
        assert_eq!(
            excluded["attachments"][0]["included"].as_bool(),
            Some(false)
        );
    }

    #[test]
    fn disclosure_requires_captured_records() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let empty = save_revision(&conn, &[]);
        let error = execute(&conn, json!({"op":"disclose","revision":empty}))
            .expect_err("empty revision must be refused");
        assert!(error.to_string().contains("has no items"));

        store::init(&conn).expect("initialize the revision store");
        let data = b"x";
        let hash = store::put_blob(&conn, data).expect("store attachment payload");
        let attachment_only = save_revision(
            &conn,
            &[attachment_item(1, &hash, data.len() as u64, "shot.png")],
        );
        let error = execute(&conn, json!({"op":"disclose","revision":attachment_only}))
            .expect_err("attachment-only revision must be refused");
        assert!(error.to_string().contains("no captured records"));
    }

    #[test]
    fn disclosure_rejects_bad_requests() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let error = execute(&conn, json!({"op":"edit"})).expect_err("wrong op");
        assert!(error.to_string().contains("unknown studio operation"));

        let error =
            execute(&conn, json!({"op":"disclose","revision":"abc"})).expect_err("bad revision");
        assert!(error.to_string().contains("64-character"));

        let error = execute(&conn, json!({"op":"disclose","revision":"0".repeat(64)}))
            .expect_err("unknown revision");
        assert!(format!("{error:#}").contains("unknown revision"));

        let error = execute(
            &conn,
            json!({"op":"disclose","revision":"0".repeat(64),"extra":true}),
        )
        .expect_err("unknown field");
        assert!(format!("{error:#}").contains("unknown field"));

        let malformed = save_revision(
            &conn,
            &[Item {
                source: "origin-session".to_string(),
                revision: "origin-revision".to_string(),
                index: 1,
                kind: "record".to_string(),
                record_ref: None,
                value: json!({"hello":"world"}),
            }],
        );
        let error = execute(&conn, json!({"op":"disclose","revision":malformed}))
            .expect_err("malformed record");
        assert!(error.to_string().contains("not a captured WorkRecord"));
    }
}
