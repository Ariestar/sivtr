//! Resolve Thread refs into WorkRecords for the shared query/show/Workset
//! surface, preserving Thread/Version/Turn refs as the returned identity.

use crate::agents::AgentProvider;
use crate::record::{
    MessageRole, WorkActionStatus, WorkActor, WorkContent, WorkContentBlock, WorkPart,
    WorkPartBody, WorkRecord, WorkRef, WorkSessionRef, WorkTarget, WorkTime, RECORD_SCHEMA_VERSION,
};
use crate::session::{project, Session, SessionEvent};
use anyhow::{Context, Result};
use rusqlite::Connection;

use super::model::*;
use super::ops::resolve_thread_ref;
use super::store;

fn action_status(status: crate::session::ToolStatus) -> WorkActionStatus {
    match status {
        crate::session::ToolStatus::Pending => WorkActionStatus::Pending,
        crate::session::ToolStatus::InProgress => WorkActionStatus::InProgress,
        crate::session::ToolStatus::Completed => WorkActionStatus::Completed,
        crate::session::ToolStatus::Failed => WorkActionStatus::Failed,
    }
}

fn synthetic_record(
    thread: &Thread,
    version: &Version,
    turn: &Turn,
    events: &[SessionEvent],
) -> WorkRecord {
    let mut parts = Vec::new();
    let mut first_user: Option<String> = None;
    for (offset, event) in events.iter().enumerate() {
        let seq = offset + 1;
        let part = match event {
            SessionEvent::Message { role, text, at } => {
                if *role == MessageRole::User && first_user.is_none() && !text.trim().is_empty() {
                    first_user = Some(text.chars().take(80).collect());
                }
                WorkPart {
                    seq,
                    occurred_at: at.clone(),
                    body: WorkPartBody::Message {
                        role: *role,
                        label: None,
                        content: WorkContent::Text {
                            content: text.clone(),
                            ansi: None,
                        },
                    },
                }
            }
            SessionEvent::ToolCall {
                call_id,
                name,
                input,
                status,
            } => WorkPart {
                seq,
                occurred_at: None,
                body: WorkPartBody::Action {
                    id: call_id.clone(),
                    actor: WorkActor::Agent,
                    target: WorkTarget::Tool {
                        name: Some(name.clone()),
                    },
                    title: None,
                    input: Some(WorkContent::Json(input.clone())),
                    output: Vec::new(),
                    status: action_status(*status),
                    exit_code: None,
                },
            },
            SessionEvent::ToolUpdate {
                call_id,
                status,
                output,
            } => WorkPart {
                seq,
                occurred_at: None,
                body: WorkPartBody::Action {
                    id: call_id.clone(),
                    actor: WorkActor::Agent,
                    target: WorkTarget::Tool { name: None },
                    title: None,
                    input: None,
                    output: output
                        .as_ref()
                        .map(|text| {
                            vec![WorkContentBlock {
                                content: WorkContent::Text {
                                    content: text.clone(),
                                    ansi: None,
                                },
                                start_line: None,
                            }]
                        })
                        .unwrap_or_default(),
                    status: action_status(*status),
                    exit_code: None,
                },
            },
            SessionEvent::Plan { items } => WorkPart {
                seq,
                occurred_at: None,
                body: WorkPartBody::Message {
                    role: MessageRole::Assistant,
                    label: Some("plan".to_string()),
                    content: WorkContent::Text {
                        content: items.join("\n"),
                        ansi: None,
                    },
                },
            },
            SessionEvent::Permission { request, .. } => WorkPart {
                seq,
                occurred_at: None,
                body: WorkPartBody::Message {
                    role: MessageRole::System,
                    label: Some("permission".to_string()),
                    content: WorkContent::Text {
                        content: request.clone(),
                        ansi: None,
                    },
                },
            },
            SessionEvent::Attachment {
                media_type, bytes, ..
            } => WorkPart {
                seq,
                occurred_at: None,
                body: WorkPartBody::Message {
                    role: MessageRole::Assistant,
                    label: Some(media_type.clone()),
                    content: WorkContent::Text {
                        content: format!("[attachment {media_type}, {bytes} bytes]"),
                        ansi: None,
                    },
                },
            },
            SessionEvent::Usage { .. } => continue,
            SessionEvent::Unknown { payload, .. } => WorkPart {
                seq,
                occurred_at: None,
                body: WorkPartBody::Message {
                    role: MessageRole::Assistant,
                    label: None,
                    content: WorkContent::Text {
                        content: payload.to_string(),
                        ansi: None,
                    },
                },
            },
        };
        parts.push(part);
    }
    let provider = turn
        .provenance
        .provider
        .as_deref()
        .and_then(AgentProvider::parse);
    WorkRecord {
        schema_version: RECORD_SCHEMA_VERSION,
        work_ref: WorkRef::thread_turn(
            thread.id.clone(),
            Some(version.id.clone()),
            turn.turn_id.clone(),
        ),
        session: WorkSessionRef {
            canonical_id: turn.provenance.capture_source.clone(),
            path: None,
            provider,
        },
        cwd: None,
        time: WorkTime::from_components(
            turn.provenance.started_at.clone(),
            turn.provenance.ended_at.clone(),
            None,
        ),
        status: None,
        title: first_user
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| thread.title.clone()),
        parts,
    }
}

fn records_for_turn(
    conn: &Connection,
    thread: &Thread,
    version: &Version,
    turn: &Turn,
) -> Result<Vec<WorkRecord>> {
    let items = store::read_turn_items(conn, &turn.turn_id)?;
    let reference = WorkRef::thread_turn(
        thread.id.clone(),
        Some(version.id.clone()),
        turn.turn_id.clone(),
    );
    let mut records = Vec::new();
    let mut events = Vec::new();
    for item in items {
        match item.reference.kind.as_str() {
            "record" => {
                let mut record: WorkRecord =
                    serde_json::from_value(item.value).context("decode thread turn record")?;
                record.work_ref = reference.clone();
                records.push(record);
            }
            "event" => {
                let event: SessionEvent =
                    serde_json::from_value(item.value).context("decode thread turn event")?;
                events.push(event);
            }
            _ => {}
        }
    }
    if !records.is_empty() {
        return Ok(records);
    }
    if events.is_empty() {
        return Ok(vec![WorkRecord {
            schema_version: RECORD_SCHEMA_VERSION,
            work_ref: reference,
            session: WorkSessionRef {
                canonical_id: turn.provenance.capture_source.clone(),
                path: None,
                provider: turn
                    .provenance
                    .provider
                    .as_deref()
                    .and_then(AgentProvider::parse),
            },
            cwd: None,
            time: WorkTime::from_components(
                turn.provenance.started_at.clone(),
                turn.provenance.ended_at.clone(),
                None,
            ),
            status: None,
            title: thread.title.clone(),
            parts: Vec::new(),
        }]);
    }
    if let Some(provider) = turn
        .provenance
        .provider
        .as_deref()
        .and_then(AgentProvider::parse)
    {
        let mut session = Session::from_events(
            crate::session::SessionId::new(turn.turn_id.clone())?,
            provider.command_name(),
            events.clone(),
        );
        session.title = Some(thread.title.clone());
        let mut projected = project(&session)?;
        if !projected.is_empty() {
            for record in &mut projected {
                record.work_ref = reference.clone();
            }
            return Ok(projected);
        }
    }
    Ok(vec![synthetic_record(thread, version, turn, &events)])
}

/// Resolve one Thread ref to records and anchors. The returned records keep
/// the exact Thread/Version/Turn ref identity.
pub fn records_for_ref(
    conn: &Connection,
    reference: &WorkRef,
) -> Result<(Vec<WorkRecord>, Vec<WorkRef>)> {
    let (thread_id, version_id, turn_id) = reference.path.thread_parts().ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRef,
            format!("`{reference}` is not a thread ref"),
        )
    })?;
    let thread = store::get_thread(conn, thread_id)?;
    let version = store::read_version(conn, version_id.unwrap_or(&thread.head_version))?;
    let turn_ids: Vec<String> = match turn_id {
        Some(turn_id) => {
            ensure_known_turn(&version, turn_id)?;
            vec![turn_id.to_string()]
        }
        None => version.turns.clone(),
    };
    let mut records = Vec::new();
    for turn_id in &turn_ids {
        let turn = store::read_turn(conn, turn_id)?;
        let mut turn_records = records_for_turn(conn, &thread, &version, &turn)?;
        let anchor_base = WorkRef::thread_turn(
            thread.id.clone(),
            Some(version.id.clone()),
            turn.turn_id.clone(),
        );
        for record in &mut turn_records {
            let mut anchor = anchor_base.clone();
            if reference.part().is_some() {
                anchor = anchor.with_part(reference.part().unwrap_or(1));
            }
            record.work_ref = anchor.whole();
        }
        records.extend(turn_records);
    }
    let anchors: Vec<WorkRef> = records
        .iter()
        .map(|record| match reference.part() {
            Some(part) => record.work_ref.with_part(part),
            None => record.work_ref.whole(),
        })
        .collect();
    if records.is_empty() {
        return Err(error(
            ThreadErrorCode::InvalidTurn,
            format!("thread ref `{reference}` resolved no content"),
        ));
    }
    Ok((records, anchors))
}

fn ensure_known_turn(version: &Version, turn_id: &str) -> Result<()> {
    if version.turns.iter().any(|candidate| candidate == turn_id) {
        return Ok(());
    }
    Err(error(
        ThreadErrorCode::InvalidTurn,
        format!("turn `{turn_id}` is not in version `{}`", version.id),
    ))
}

/// All live Thread head records for the `thread` search selector.
pub fn all_head_records(conn: &Connection) -> Result<(Vec<WorkRecord>, Vec<WorkRef>)> {
    let (_, threads) =
        store::list_threads_query(conn, None, true, false, None, 0, 0, None, None, None)?;
    let mut records = Vec::new();
    let mut anchors = Vec::new();
    for thread in threads {
        let version = store::read_version(conn, &thread.head_version)?;
        for turn_id in &version.turns {
            let turn = store::read_turn(conn, turn_id)?;
            let mut turn_records = records_for_turn(conn, &thread, &version, &turn)?;
            for record in &mut turn_records {
                record.work_ref = WorkRef::thread_turn(
                    thread.id.clone(),
                    Some(version.id.clone()),
                    turn.turn_id.clone(),
                );
                anchors.push(record.work_ref.whole());
            }
            records.extend(turn_records);
        }
    }
    Ok((records, anchors))
}

/// Resolve a stored Thread ref to its Version, Turn and body items (used by
/// `thread_resolve` and tests).
pub fn resolve_ref(
    conn: &Connection,
    reference: &WorkRef,
) -> Result<(Version, Turn, Vec<super::ops::StoreItem>)> {
    resolve_thread_ref(conn, reference)
}

/// Native Thread query for the shared search/show/Workset surface. Only Thread
/// refs and provenance selectors are accepted; legacy session refs are removed.
pub fn query_records(conn: &Connection, source: &str) -> Result<(Vec<WorkRecord>, Vec<WorkRef>)> {
    super::migrate::migrate_once(conn)?;
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(error(
            ThreadErrorCode::InvalidRequest,
            "source selector must not be empty",
        ));
    }
    if let Ok(reference) = trimmed.parse::<WorkRef>() {
        if !reference.is_local() {
            return Err(error(
                ThreadErrorCode::ForbiddenScope,
                "remote scopes are handled by the mount transport",
            ));
        }
        if reference.path.thread_parts().is_some() {
            return records_for_ref(conn, &reference);
        }
        return Err(error(
            ThreadErrorCode::InvalidRef,
            format!("legacy session ref `{trimmed}` was removed; use thread/<id> or thread/<id>@<version>/<turn>"),
        ));
    }
    let selector: crate::record::WorkRefSelector = trimmed.parse().map_err(|_| {
        error(
            ThreadErrorCode::InvalidRef,
            format!("invalid Thread source `{trimmed}`"),
        )
    })?;
    match selector {
        crate::record::WorkRefSelector::Session { .. } => Err(error(
            ThreadErrorCode::InvalidRef,
            "legacy `session/...` selectors were removed; use thread/<id> or thread/<id>@<version>/<turn>",
        )),
        crate::record::WorkRefSelector::Terminal {
            session: Some(_), ..
        }
        | crate::record::WorkRefSelector::Agent {
            session: Some(_), ..
        } => Err(error(
            ThreadErrorCode::InvalidRef,
            "legacy session-narrowed selectors were removed; use thread/<id>",
        )),
        crate::record::WorkRefSelector::Thread {
            thread,
            version,
            turn,
        } => {
            let Some(thread_id) = thread else {
                return all_head_records(conn);
            };
            let reference = match turn {
                Some(turn_id) => WorkRef::thread_turn(thread_id, version, turn_id),
                None => match version {
                    Some(version_id) => WorkRef::thread_version(thread_id, version_id),
                    None => WorkRef::thread(thread_id),
                },
            };
            records_for_ref(conn, &reference)
        }
        crate::record::WorkRefSelector::Memory => all_head_records(conn),
        crate::record::WorkRefSelector::Terminal { session: None, .. } => {
            let (records, anchors) = all_head_records(conn)?;
            filter_provider(records, anchors, None)
        }
        crate::record::WorkRefSelector::Agent {
            provider, session: None, ..
        } => {
            let (records, anchors) = all_head_records(conn)?;
            filter_provider(records, anchors, provider.as_ref())
        }
    }
}

fn filter_provider(
    records: Vec<WorkRecord>,
    anchors: Vec<WorkRef>,
    provider: Option<&AgentProvider>,
) -> Result<(Vec<WorkRecord>, Vec<WorkRef>)> {
    let mut kept_records = Vec::new();
    let mut kept_anchors = Vec::new();
    for record in records {
        let matches = match provider {
            Some(provider) => record.provider().as_ref() == Some(provider),
            None => record.provider().is_none(),
        };
        if matches {
            kept_anchors.push(record.work_ref.whole());
            kept_records.push(record);
        }
    }
    let _ = anchors;
    Ok((kept_records, kept_anchors))
}
