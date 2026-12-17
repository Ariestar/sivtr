//! Hierarchical refresh and the source-preset selections.
//!
//! Active rows = marked rows if any, otherwise the cursor row (see
//! [`crate::tui::workspace::active_rows`]). `R` reloads the next hierarchy
//! level under those rows.

use crate::tui::content::block::BlockText;
use crate::tui::workspace::{
    Rows, WorkspaceDialogue, WorkspaceFocus, WorkspaceSession, WorkspaceSource,
};
use sivtr_core::record::WorkRef;
use sivtr_core::workset::{WorkSelectionAction, WorkSelectionTarget};

use super::load::SessionColumn;
use crate::pane::Viewport;

/// Refresh the next level under active rows of the focused pane.
///
/// | Focus     | Active rows        | Reloads                         |
/// |-----------|--------------------|---------------------------------|
/// | Source    | sources            | those sources (sessions update) |
/// | Sessions  | sessions           | parent sources (dialogues/records update) |
/// | Dialogues | sessions (parents) | parent sources (dialogue list update) |
/// | Content   | —                  | no-op (content is in-memory)    |
///
/// Dialogue content is derived from session records, so session/dialogue refresh
/// re-queries parent sources. There is no separate dialogue transport.
pub(super) fn refresh_next_level(
    focus: WorkspaceFocus,
    rows: &Rows,
    sessions: &[WorkspaceSession],
    sessions_pane: &mut SessionColumn,
    all_sessions: &mut Vec<WorkspaceSession>,
    search_dirty: &mut bool,
    viewport: Viewport,
) {
    let sources = sessions_pane.sources();
    let sources_to_reload = match focus {
        WorkspaceFocus::Source => rows.source.active_scope_mask(),
        WorkspaceFocus::Sessions | WorkspaceFocus::Dialogues => {
            parent_source_mask(sources, sessions, &rows.sessions.active_scope_rows())
        }
        WorkspaceFocus::Content => return,
    };

    if !sources_to_reload.iter().any(|selected| *selected) {
        return;
    }

    sessions_pane.refresh(&sources_to_reload, viewport);
    // Meta list only; search rebuild (with bodies) happens on search_dirty in picker.
    *all_sessions = sessions_pane.collect(rows.source.scope_mask());
    *search_dirty = true;
}

fn parent_source_mask(
    sources: &[WorkspaceSource],
    sessions: &[WorkspaceSession],
    active_sessions: &[usize],
) -> Vec<bool> {
    let mut parent = vec![false; sources.len()];
    for session in active_sessions.iter().filter_map(|row| sessions.get(*row)) {
        if let Some(source_idx) = sources.iter().position(|source| source == &session.source) {
            parent[source_idx] = true;
        }
    }
    parent
}

#[derive(Clone, Copy)]
pub(super) enum WorkspaceSourceSelection {
    Agents,
    Terminal,
}

pub(super) fn select_sources(
    sources: &[WorkspaceSource],
    source_scope: &mut [bool],
    selection: WorkspaceSourceSelection,
) {
    assert_eq!(sources.len(), source_scope.len());
    for (flag, source) in source_scope.iter_mut().zip(sources) {
        *flag = match selection {
            WorkspaceSourceSelection::Agents => source.is_agent(),
            WorkspaceSourceSelection::Terminal => source.is_terminal(),
        };
    }
}

pub(super) fn toggle_row_selection(
    focus: WorkspaceFocus,
    idx: usize,
    rows: &mut Rows,
    sources: &[WorkspaceSource],
    sessions: &[WorkspaceSession],
    session_records: &[Vec<sivtr_core::record::WorkRecord>],
    dialogues: &[WorkspaceDialogue],
) {
    let target = match focus {
        WorkspaceFocus::Source => sources.get(idx).map(|source| source.selection_target(None)),
        WorkspaceFocus::Sessions => sessions
            .get(idx)
            .map(|session| session.source.selection_target(Some(&session.session_id))),
        WorkspaceFocus::Dialogues => dialogues
            .get(idx)
            .and_then(|dialogue| dialogue.record.clone())
            .map(WorkSelectionTarget::Whole),
        WorkspaceFocus::Content => None,
    };
    if let Some(target) = target {
        rows.selection.apply_target(
            WorkSelectionAction::Toggle,
            target,
            session_records.iter().flatten().cloned(),
        );
    }
}

pub(super) fn toggle_block_selection(
    rows: &mut Rows,
    dialogues: &[WorkspaceDialogue],
    block_id: usize,
) {
    if let Some((_, record, parts)) =
        super::content::workspace_block_parts(dialogues, rows.dialogues.cursor(), block_id)
    {
        rows.selection.apply_target(
            WorkSelectionAction::Toggle,
            WorkSelectionTarget::Parts { record, parts },
            [],
        );
    }
}

#[derive(Clone, Copy)]
pub(super) enum SelectionAction {
    Toggle,
    ToggleAll,
    Range,
}

/// Which side of the focused turn a selection trim drops.
#[derive(Clone, Copy)]
pub(super) enum SelectionTrim {
    Before,
    After,
}

/// Trim the WorkSet selection at the focused dialogue.
///
/// Marks before (or after) the focused turn in the shown scope and session
/// are dropped; the focused turn and marks from other sessions stay. This is
/// the branch-prefix edit: select the turns, focus the boundary, trim one
/// side, then save or branch the remaining selection. Returns whether the
/// selection changed.
pub(super) fn trim_selection(
    rows: &mut Rows,
    dialogues: &[WorkspaceDialogue],
    trim: SelectionTrim,
) -> bool {
    let Some(boundary) = dialogues
        .get(rows.dialogues.cursor())
        .and_then(|dialogue| dialogue.work_ref.as_ref())
    else {
        return false;
    };
    let dropped: Vec<WorkRef> = rows
        .selection
        .anchors()
        .iter()
        .filter(|anchor| anchor.scope == boundary.scope && anchor.session() == boundary.session())
        .filter(|anchor| match trim {
            SelectionTrim::Before => anchor.index() < boundary.index(),
            SelectionTrim::After => anchor.index() > boundary.index(),
        })
        .map(WorkRef::whole)
        .collect();
    if dropped.is_empty() {
        return false;
    }
    for record in dropped {
        rows.selection.exclude(&record);
    }
    true
}

pub(super) struct SelectionContext<'a> {
    pub(super) rows: &'a mut Rows,
    pub(super) sources: &'a [WorkspaceSource],
    pub(super) sessions: &'a [WorkspaceSession],
    pub(super) session_records: &'a [Vec<sivtr_core::record::WorkRecord>],
    pub(super) dialogues: &'a [WorkspaceDialogue],
    pub(super) content_blocks: (&'a [BlockText], &'a [BlockText]),
    pub(super) content_cursor: &'a mut super::nav::ContentBlockCursor,
}

pub(super) fn apply_selection_action(
    action: SelectionAction,
    focus: WorkspaceFocus,
    context: SelectionContext<'_>,
) -> bool {
    let SelectionContext {
        rows,
        sources,
        sessions,
        session_records,
        dialogues,
        content_blocks,
        content_cursor,
    } = context;
    match action {
        SelectionAction::Toggle => {
            if focus == WorkspaceFocus::Content {
                if let Some(block) = content_cursor.get() {
                    toggle_block_selection(rows, dialogues, block);
                }
                return false;
            }
            let idx = match focus {
                WorkspaceFocus::Dialogues => rows.dialogues.cursor(),
                WorkspaceFocus::Source | WorkspaceFocus::Sessions => {
                    rows.scope_pane(focus).map_or(0, |pane| pane.cursor())
                }
                WorkspaceFocus::Content => 0,
            };
            toggle_row_selection(
                focus,
                idx,
                rows,
                sources,
                sessions,
                session_records,
                dialogues,
            );
            matches!(focus, WorkspaceFocus::Source | WorkspaceFocus::Sessions)
        }
        SelectionAction::ToggleAll => {
            match focus {
                WorkspaceFocus::Content => {
                    if let Some(record) = dialogues
                        .get(rows.dialogues.cursor())
                        .and_then(|dialogue| dialogue.record.as_ref())
                    {
                        rows.selection.apply_target(
                            WorkSelectionAction::Toggle,
                            WorkSelectionTarget::Whole(record.clone()),
                            [],
                        );
                    }
                }
                WorkspaceFocus::Dialogues => rows.selection.apply_target(
                    WorkSelectionAction::Toggle,
                    WorkSelectionTarget::Many(
                        dialogues
                            .iter()
                            .filter_map(|dialogue| dialogue.record.clone())
                            .map(WorkSelectionTarget::Whole)
                            .collect(),
                    ),
                    session_records.iter().flatten().cloned(),
                ),
                WorkspaceFocus::Sessions => rows.selection.apply_target(
                    WorkSelectionAction::Toggle,
                    WorkSelectionTarget::Many(
                        sessions
                            .iter()
                            .map(|session| {
                                session.source.selection_target(Some(&session.session_id))
                            })
                            .collect(),
                    ),
                    session_records.iter().flatten().cloned(),
                ),
                WorkspaceFocus::Source => rows.selection.apply_target(
                    WorkSelectionAction::Toggle,
                    WorkSelectionTarget::Many(
                        sources
                            .iter()
                            .map(|source| source.selection_target(None))
                            .collect(),
                    ),
                    session_records.iter().flatten().cloned(),
                ),
            }
            if matches!(focus, WorkspaceFocus::Source | WorkspaceFocus::Sessions) {
                if let Some(list) = rows.scope_pane_mut(focus) {
                    list.toggle_scope_all();
                    rows.close_ranges();
                    return true;
                }
            }
            false
        }
        SelectionAction::Range => {
            match focus {
                WorkspaceFocus::Content => {
                    let Some(cursor_block) = content_cursor.get() else {
                        return false;
                    };
                    let Some(span) = rows.range(focus, cursor_block) else {
                        return false;
                    };
                    let mut record = None;
                    let mut parts = Vec::new();
                    for id in content_blocks
                        .0
                        .iter()
                        .chain(content_blocks.1)
                        .map(|block| block.id)
                        .filter(|id| span.contains(id))
                    {
                        if let Some((_, selected, block_parts)) =
                            super::content::workspace_block_parts(
                                dialogues,
                                rows.dialogues.cursor(),
                                id,
                            )
                        {
                            record = Some(selected);
                            parts.extend(block_parts);
                        }
                    }
                    if let Some(record) = record {
                        rows.selection.apply_target(
                            WorkSelectionAction::Toggle,
                            WorkSelectionTarget::Parts { record, parts },
                            [],
                        );
                    }
                }
                WorkspaceFocus::Dialogues => {
                    if let Some(span) = rows.range(focus, rows.dialogues.cursor()) {
                        rows.selection.apply_target(
                            WorkSelectionAction::Toggle,
                            WorkSelectionTarget::Many(
                                dialogues
                                    .iter()
                                    .enumerate()
                                    .filter(|(idx, _)| span.contains(idx))
                                    .filter_map(|(_, dialogue)| dialogue.record.clone())
                                    .map(WorkSelectionTarget::Whole)
                                    .collect(),
                            ),
                            session_records.iter().flatten().cloned(),
                        );
                    }
                }
                WorkspaceFocus::Sessions => {
                    if let Some(span) = rows.range(focus, rows.sessions.cursor()) {
                        let targets: Vec<_> = sessions
                            .iter()
                            .enumerate()
                            .filter(|(idx, _)| span.contains(idx))
                            .map(|(_, session)| {
                                session.source.selection_target(Some(&session.session_id))
                            })
                            .collect();
                        rows.selection.apply_target(
                            WorkSelectionAction::Toggle,
                            WorkSelectionTarget::Many(targets),
                            session_records.iter().flatten().cloned(),
                        );
                    }
                }
                WorkspaceFocus::Source => {
                    if let Some(span) = rows.range(focus, rows.source.cursor()) {
                        let targets: Vec<_> = sources
                            .iter()
                            .enumerate()
                            .filter(|(idx, _)| span.contains(idx))
                            .map(|(_, source)| source.selection_target(None))
                            .collect();
                        rows.selection.apply_target(
                            WorkSelectionAction::Toggle,
                            WorkSelectionTarget::Many(targets),
                            session_records.iter().flatten().cloned(),
                        );
                    }
                }
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sivtr_core::archive::{schema, store};
    use sivtr_core::cloud::{
        open_hosted_share, prepare_hosted_share, recipient_public_key, ShareSelection,
    };
    use sivtr_core::record::model::{MessageRole, WorkRecord, WorkSessionRef, WorkTime};
    use sivtr_core::record::refs::WorkRef;
    use std::path::Path;
    use std::time::UNIX_EPOCH;

    fn terminal_record(session: &str, index: usize, marker: &str) -> WorkRecord {
        WorkRecord {
            schema_version: sivtr_core::record::RECORD_SCHEMA_VERSION,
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
                marker,
            )],
        }
    }

    fn seed(conn: &rusqlite::Connection, session: &str, records: &[WorkRecord]) {
        store::upsert_session(
            conn,
            &store::SessionUpsert {
                provider: "terminal",
                session_id: session,
                source_path: Path::new(&format!("memory://{session}")),
                cwd: None,
                workspace_key: "",
                title: Some(session),
                stamp: (0, 0, 1),
                fingerprint: 1,
                records,
                usage_events: &[],
            },
        )
        .expect("seed session");
    }

    fn session(session: &str, records: &[WorkRecord]) -> WorkspaceSession {
        WorkspaceSession {
            source: WorkspaceSource::terminal(),
            session_id: session.to_string(),
            modified: UNIX_EPOCH,
            title: session.to_string(),
            search_title: session.to_string(),
            records: records.to_vec(),
            body_loaded: true,
        }
    }

    fn dialogue(source: &WorkspaceSource, record: &WorkRecord) -> WorkspaceDialogue {
        WorkspaceDialogue {
            source: source.clone(),
            work_ref: Some(record.work_ref.clone()),
            record: Some(record.clone()),
        }
    }

    #[test]
    fn share_request_falls_back_to_the_focused_session_without_marks() {
        let records = vec![terminal_record("alpha", 1, "alpha marker")];
        let sessions = vec![session("alpha", &records)];
        let rows = Rows::default();
        let request = crate::commands::browse::help::share_request(
            &rows,
            WorkspaceFocus::Sessions,
            &sessions,
        )
        .expect("share request")
        .expect("share action");
        match request {
            crate::commands::browse::ShareRequest::Session(id) => assert_eq!(id, "alpha"),
            crate::commands::browse::ShareRequest::Selection(_) => {
                panic!("no marks must share the focused session")
            }
        }
    }

    #[test]
    fn share_selection_marks_whole_sessions() {
        let alpha: Vec<WorkRecord> = (1..=2)
            .map(|index| terminal_record("alpha", index, &format!("alpha marker {index}")))
            .collect();
        let beta: Vec<WorkRecord> = vec![terminal_record("beta", 1, "beta marker 1")];
        let source = WorkspaceSource::terminal();
        let sessions = vec![session("alpha", &alpha), session("beta", &beta)];
        let session_records = vec![alpha.clone(), beta.clone()];
        let mut rows = Rows::default();
        toggle_row_selection(
            WorkspaceFocus::Sessions,
            0,
            &mut rows,
            std::slice::from_ref(&source),
            &sessions,
            &session_records,
            &[],
        );
        toggle_row_selection(
            WorkspaceFocus::Sessions,
            1,
            &mut rows,
            std::slice::from_ref(&source),
            &sessions,
            &session_records,
            &[],
        );

        let anchors = match crate::commands::browse::help::share_request(
            &rows,
            WorkspaceFocus::Sessions,
            &sessions,
        )
        .expect("share request")
        .expect("share action")
        {
            crate::commands::browse::ShareRequest::Selection(anchors) => anchors,
            crate::commands::browse::ShareRequest::Session(_) => {
                panic!("session marks must select the record-level share path")
            }
        };
        assert_eq!(anchors.len(), 3);

        let conn = rusqlite::Connection::open_in_memory().expect("in-memory archive");
        schema::init_schema(&conn).expect("archive schema");
        seed(&conn, "alpha", &alpha);
        seed(&conn, "beta", &beta);
        let service_secret = [70_u8; 32];
        let selection = ShareSelection::from_anchors(&conn, &anchors).expect("normalize anchors");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-tui-sessions",
            None,
            1,
        )
        .expect("prepare session selection bundle");
        let shared = open_hosted_share(&bundle, &service_secret).expect("open session bundle");
        assert_eq!(shared.len(), 2);
        assert_eq!(
            shared
                .iter()
                .find(|view| view.session_id == "alpha")
                .expect("alpha view")
                .record_count,
            2
        );
        assert_eq!(
            shared
                .iter()
                .find(|view| view.session_id == "beta")
                .expect("beta view")
                .record_count,
            1
        );
    }

    #[test]
    fn share_selection_marks_dialogues_across_sessions() {
        let alpha: Vec<WorkRecord> = (1..=3)
            .map(|index| terminal_record("alpha", index, &format!("alpha marker {index}")))
            .collect();
        let beta: Vec<WorkRecord> = (1..=3)
            .map(|index| terminal_record("beta", index, &format!("beta marker {index}")))
            .collect();
        let source = WorkspaceSource::terminal();
        let sessions = vec![session("alpha", &alpha), session("beta", &beta)];
        let mut rows = Rows::default();

        let alpha_dialogues = vec![dialogue(&source, &alpha[1])];
        let beta_dialogues = vec![dialogue(&source, &beta[0])];
        toggle_row_selection(
            WorkspaceFocus::Dialogues,
            0,
            &mut rows,
            std::slice::from_ref(&source),
            &sessions,
            &[],
            &alpha_dialogues,
        );
        toggle_row_selection(
            WorkspaceFocus::Dialogues,
            0,
            &mut rows,
            std::slice::from_ref(&source),
            &sessions,
            &[],
            &beta_dialogues,
        );

        let anchors = match crate::commands::browse::help::share_request(
            &rows,
            WorkspaceFocus::Dialogues,
            &sessions,
        )
        .expect("share request")
        .expect("share action")
        {
            crate::commands::browse::ShareRequest::Selection(anchors) => anchors,
            crate::commands::browse::ShareRequest::Session(_) => {
                panic!("marks must select the record-level share path")
            }
        };
        assert_eq!(anchors.len(), 2);

        let conn = rusqlite::Connection::open_in_memory().expect("in-memory archive");
        schema::init_schema(&conn).expect("archive schema");
        seed(&conn, "alpha", &alpha);
        seed(&conn, "beta", &beta);
        let service_secret = [66_u8; 32];
        let selection = ShareSelection::from_anchors(&conn, &anchors).expect("normalize anchors");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-tui-selection",
            None,
            1,
        )
        .expect("prepare TUI selection bundle");
        let shared = open_hosted_share(&bundle, &service_secret).expect("open TUI bundle");
        assert_eq!(shared.len(), 2);
        let alpha_view = shared
            .iter()
            .find(|view| view.session_id == "alpha")
            .expect("alpha view");
        assert_eq!(alpha_view.record_count, 1);
        assert_eq!(alpha_view.records[0].work_ref.index(), 2);
        let beta_view = shared
            .iter()
            .find(|view| view.session_id == "beta")
            .expect("beta view");
        assert_eq!(beta_view.record_count, 1);
        assert_eq!(beta_view.records[0].work_ref.index(), 1);
    }

    #[test]
    fn share_selection_keeps_part_only_marks() {
        let mut record = terminal_record("parted", 1, "parted marker");
        record.parts.push(crate::test_fixtures::message_part(
            2,
            MessageRole::Assistant,
            "part-only marker",
        ));
        let sessions = vec![session("parted", &[record.clone()])];
        let mut rows = Rows::default();
        rows.selection.apply_target(
            sivtr_core::workset::WorkSelectionAction::Toggle,
            sivtr_core::workset::WorkSelectionTarget::Parts {
                record: record.clone(),
                parts: vec![2],
            },
            [],
        );

        let anchors = match crate::commands::browse::help::share_request(
            &rows,
            WorkspaceFocus::Content,
            &sessions,
        )
        .expect("share request")
        .expect("share action")
        {
            crate::commands::browse::ShareRequest::Selection(anchors) => anchors,
            crate::commands::browse::ShareRequest::Session(_) => {
                panic!("part marks must select the record-level share path")
            }
        };
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchors[0].part(), Some(2));

        let conn = rusqlite::Connection::open_in_memory().expect("in-memory archive");
        schema::init_schema(&conn).expect("archive schema");
        seed(&conn, "parted", &[record]);
        let service_secret = [67_u8; 32];
        let selection =
            ShareSelection::from_anchors(&conn, &anchors).expect("normalize part anchors");
        let bundle = prepare_hosted_share(
            &selection,
            &recipient_public_key(&service_secret),
            "cap-tui-part-selection",
            None,
            1,
        )
        .expect("prepare part selection bundle");
        let shared = open_hosted_share(&bundle, &service_secret).expect("open TUI part bundle");
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].record_count, 1);
        let parts = &shared[0].records[0].parts;
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].seq, 2);
        assert!(parts[0].text().contains("part-only marker"));
    }

    fn selected_work_set(records: Vec<WorkRecord>) -> sivtr_core::workset::WorkSet {
        let anchors = records
            .iter()
            .map(|record| record.work_ref.whole())
            .collect();
        sivtr_core::workset::WorkSet::from_parts(".", records, anchors)
    }

    fn selected_refs(rows: &Rows) -> Vec<String> {
        rows.selection
            .anchors()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn trim_selection_drops_marks_before_the_focused_turn() {
        let alpha: Vec<WorkRecord> = (1..=4)
            .map(|index| terminal_record("alpha", index, &format!("alpha marker {index}")))
            .collect();
        let beta = [terminal_record("beta", 1, "beta marker")];
        let source = WorkspaceSource::terminal();
        let dialogues: Vec<WorkspaceDialogue> = alpha
            .iter()
            .map(|record| dialogue(&source, record))
            .collect();
        let mut records = alpha.clone();
        records.extend(beta.iter().cloned());
        let mut rows = Rows::default();
        rows.selection = selected_work_set(records);
        rows.dialogues.reset(dialogues.len());
        rows.dialogues.select(1);

        assert!(trim_selection(&mut rows, &dialogues, SelectionTrim::Before));
        assert_eq!(
            selected_refs(&rows),
            vec![
                alpha[1].work_ref.to_string(),
                alpha[2].work_ref.to_string(),
                alpha[3].work_ref.to_string(),
                beta[0].work_ref.to_string(),
            ]
        );
    }

    #[test]
    fn trim_selection_drops_marks_after_the_focused_turn() {
        let alpha: Vec<WorkRecord> = (1..=4)
            .map(|index| terminal_record("alpha", index, &format!("alpha marker {index}")))
            .collect();
        let beta = [terminal_record("beta", 1, "beta marker")];
        let source = WorkspaceSource::terminal();
        let dialogues: Vec<WorkspaceDialogue> = alpha
            .iter()
            .map(|record| dialogue(&source, record))
            .collect();
        let mut records = alpha.clone();
        records.extend(beta.iter().cloned());
        let mut rows = Rows::default();
        rows.selection = selected_work_set(records);
        rows.dialogues.reset(dialogues.len());
        rows.dialogues.select(1);

        assert!(trim_selection(&mut rows, &dialogues, SelectionTrim::After));
        assert_eq!(
            selected_refs(&rows),
            vec![
                alpha[0].work_ref.to_string(),
                alpha[1].work_ref.to_string(),
                beta[0].work_ref.to_string(),
            ]
        );
    }

    #[test]
    fn trim_selection_without_a_focused_turn_is_a_no_op() {
        let record = terminal_record("alpha", 1, "alpha marker");
        let mut rows = Rows::default();
        rows.selection = selected_work_set(vec![record]);
        assert!(!trim_selection(&mut rows, &[], SelectionTrim::Before));
        assert!(!trim_selection(&mut rows, &[], SelectionTrim::After));
        assert_eq!(rows.selection.anchors().len(), 1);
    }
}
