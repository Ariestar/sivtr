//! Session Studio overlay for the workspace picker.
//!
//! The overlay is the picker's real keyboard path for saved work versions:
//! it lists views, history, and checkpoints from the local revision store,
//! opens a revision to inspect its items and WorkRefs, previews the current
//! selection diff, restores checkpoints/revisions under CAS, moves view heads
//! with undo/redo, creates checkpoints, and forks saved revisions into local
//! archive branches without launching a provider process.

use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::prelude::{Frame, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Clear, Paragraph, Wrap};
use rusqlite::Connection;

use crate::commands::studio_selection::{
    self as bridge, RevisionDiff, ShownRevision, StudioTarget, VersionEntry, VersionKind,
};
use crate::tui::pane::{panel_block, render_list_panel, Panel};
use crate::tui::theme;

use super::{PickerResult, StudioRequest};

enum NamePurpose {
    Restore(VersionEntry),
    Checkpoint { revision: String },
}

struct NamePrompt {
    purpose: NamePurpose,
    value: String,
}

/// Modal state for the Studio workflow.
pub(super) struct StudioPanel {
    all: Vec<VersionEntry>,
    visible: Vec<usize>,
    pub(super) cursor: usize,
    filter: String,
    filter_editing: bool,
    name_prompt: Option<NamePrompt>,
    pub(super) detail_title: String,
    pub(super) detail: Vec<String>,
    pub(super) error: Option<String>,
}

/// What the picker should do after one overlay key press.
pub(super) enum OverlayOutcome {
    Continue,
    Close,
    Picker(Box<PickerResult>),
}

impl StudioPanel {
    /// Open the overlay against the local archive's revision store.
    pub(super) fn open(conn: &Connection) -> Self {
        let mut panel = Self {
            all: Vec::new(),
            visible: Vec::new(),
            cursor: 0,
            filter: String::new(),
            filter_editing: false,
            name_prompt: None,
            detail_title: "Studio Versions".to_owned(),
            detail: vec![
                "Enter opens the selected revision.".to_owned(),
                "d diffs the current selection against it.".to_owned(),
            ],
            error: None,
        };
        panel.reload(conn, None);
        panel
    }

    /// Show a failed open (for example an unavailable local archive).
    pub(super) fn failed(error: impl std::fmt::Display) -> Self {
        Self {
            all: Vec::new(),
            visible: Vec::new(),
            cursor: 0,
            filter: String::new(),
            filter_editing: false,
            name_prompt: None,
            detail_title: "Studio Versions".to_owned(),
            detail: Vec::new(),
            error: Some(error.to_string()),
        }
    }

    /// True while typing into the filter or a name prompt.
    pub(super) fn is_text_editing(&self) -> bool {
        self.filter_editing || self.name_prompt.is_some()
    }

    /// Record an error without leaving the picker.
    pub(super) fn show_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    fn current(&self) -> Option<&VersionEntry> {
        self.visible
            .get(self.cursor)
            .and_then(|index| self.all.get(*index))
    }

    fn apply_filter(&mut self) {
        let needle = self.filter.trim().to_lowercase();
        let visible: Vec<usize> = self
            .all
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                needle.is_empty()
                    || entry.kind.label().contains(&needle)
                    || entry.name.to_lowercase().contains(&needle)
                    || entry.op.to_lowercase().contains(&needle)
                    || entry.revision.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
        self.visible = visible;
        if self.visible.is_empty() {
            self.cursor = 0;
        } else if self.cursor >= self.visible.len() {
            self.cursor = self.visible.len() - 1;
        }
    }

    fn refresh(
        &mut self,
        conn: &Connection,
        select: Option<(VersionKind, String, String)>,
    ) -> Result<()> {
        self.all = bridge::catalog(conn)?;
        self.apply_filter();
        if let Some((kind, name, revision)) = select {
            let exact = self.visible.iter().position(|index| {
                let entry = &self.all[*index];
                entry.kind == kind && entry.name == name && entry.revision == revision
            });
            let by_name = || {
                self.visible.iter().position(|index| {
                    let entry = &self.all[*index];
                    entry.kind == kind && entry.name == name
                })
            };
            if let Some(position) = exact.or_else(by_name) {
                self.cursor = position;
            }
        }
        Ok(())
    }

    fn reload(&mut self, conn: &Connection, select: Option<(VersionKind, String, String)>) {
        if let Err(error) = self.refresh(conn, select) {
            self.show_error(format!("{error:#}"));
        }
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.visible.is_empty() {
            self.cursor = 0;
            return;
        }
        let last = self.visible.len() - 1;
        let next = if delta < 0 {
            self.cursor.saturating_sub(delta.unsigned_abs())
        } else {
            self.cursor.saturating_add(delta as usize).min(last)
        };
        self.cursor = next;
    }

    fn move_from_edge(&mut self, end: bool) {
        if self.visible.is_empty() {
            self.cursor = 0;
        } else {
            self.cursor = if end { self.visible.len() - 1 } else { 0 };
        }
    }

    fn open_selected(&mut self, conn: &Connection) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no work version selected");
            return;
        };
        match bridge::show_revision(conn, &entry.revision) {
            Ok(shown) => {
                self.error = None;
                self.detail_title = format!("Opened {} `{}`", entry.kind.label(), entry.name);
                self.detail = shown_lines(&shown);
            }
            Err(error) => self.show_error(format!("{error:#}")),
        }
    }

    fn preview_selection_diff(&mut self, conn: &Connection, target: Result<Option<StudioTarget>>) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no work version selected");
            return;
        };
        let target = match target {
            Ok(Some(target)) => target,
            Ok(None) => {
                self.show_error("focus a local session or mark records before comparing");
                return;
            }
            Err(error) => {
                self.show_error(format!("{error:#}"));
                return;
            }
        };
        match bridge::preview_target_diff(conn, &target, &entry.revision) {
            Ok(diff) => {
                self.error = None;
                self.detail_title = format!(
                    "Selection diff: {} -> selection",
                    short_revision(&diff.left)
                );
                self.detail = diff_lines(&diff);
            }
            Err(error) => self.show_error(format!("{error:#}")),
        }
    }

    fn move_view_head(&mut self, conn: &Connection, redo: bool) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no work version selected");
            return;
        };
        if entry.kind != VersionKind::View {
            self.show_error("select a saved view to undo or redo");
            return;
        }
        let result = if redo {
            bridge::redo(conn, &entry.name, &entry.revision)
        } else {
            bridge::undo(conn, &entry.name, &entry.revision)
        };
        let label = if redo { "Redid" } else { "Undid" };
        match result {
            Ok(saved) => {
                self.error = None;
                self.detail_title = format!("{label} `{}`", entry.name);
                self.detail = vec![
                    format!("revision {}", saved.revision),
                    format!("items {}", saved.item_count),
                ];
                if let Err(error) = self.refresh(
                    conn,
                    Some((
                        VersionKind::View,
                        entry.name.clone(),
                        saved.revision.clone(),
                    )),
                ) {
                    self.show_error(format!("{error:#}"));
                }
            }
            Err(error) => {
                self.show_error(format!("{error:#}"));
                if let Err(refresh) = self.refresh(conn, None) {
                    self.show_error(format!("{error:#}\nrefresh failed: {refresh:#}"));
                }
            }
        }
    }

    fn branch_selected(&mut self, conn: &Connection) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no work version selected");
            return;
        };
        match bridge::fork(conn, &entry.revision) {
            Ok(session_id) => {
                self.error = None;
                self.detail_title = format!("Branched {} `{}`", entry.kind.label(), entry.name);
                self.detail = vec![
                    format!("session {session_id}"),
                    format!("revision {}", entry.revision),
                    "local-only branch; no provider process started".to_owned(),
                ];
            }
            Err(error) => self.show_error(format!("{error:#}")),
        }
    }

    fn begin_restore(&mut self) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no work version selected");
            return;
        };
        let default_name = self.unique_name(VersionKind::View, &format!("{}-restored", entry.name));
        self.error = None;
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::Restore(entry),
            value: default_name,
        });
    }

    fn begin_checkpoint(&mut self) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no work version selected");
            return;
        };
        let default_name = self.unique_name(
            VersionKind::Checkpoint,
            &format!("checkpoint-{}", short_revision(&entry.revision)),
        );
        self.error = None;
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::Checkpoint {
                revision: entry.revision,
            },
            value: default_name,
        });
    }

    fn unique_name(&self, kind: VersionKind, base: &str) -> String {
        let taken = |candidate: &str| {
            self.all
                .iter()
                .any(|entry| entry.kind == kind && entry.name == candidate)
        };
        if !taken(base) {
            return base.to_owned();
        }
        let mut suffix = 2usize;
        loop {
            let candidate = format!("{base}-{suffix}");
            if !taken(&candidate) {
                return candidate;
            }
            suffix += 1;
        }
    }

    fn handle_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Enter => self.filter_editing = false,
            KeyCode::Backspace => {
                self.filter.pop();
                self.apply_filter();
                self.cursor = 0;
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.clear();
                self.apply_filter();
                self.cursor = 0;
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.push(ch);
                self.apply_filter();
                self.cursor = 0;
            }
            _ => {}
        }
    }

    fn handle_name_key(&mut self, conn: &Connection, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.name_prompt = None;
                self.error = None;
            }
            KeyCode::Enter => self.submit_name(conn),
            KeyCode::Backspace => {
                if let Some(prompt) = self.name_prompt.as_mut() {
                    prompt.value.pop();
                }
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(prompt) = self.name_prompt.as_mut() {
                    prompt.value.clear();
                }
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(prompt) = self.name_prompt.as_mut() {
                    prompt.value.push(ch);
                }
            }
            _ => {}
        }
    }

    fn submit_name(&mut self, conn: &Connection) {
        let Some(prompt) = self.name_prompt.take() else {
            return;
        };
        let name = prompt.value.trim().to_owned();
        let outcome = match &prompt.purpose {
            NamePurpose::Restore(entry) => {
                let expected = self
                    .all
                    .iter()
                    .find(|view| view.kind == VersionKind::View && view.name == name)
                    .map(|view| view.revision.clone());
                let result = if entry.kind == VersionKind::Checkpoint {
                    bridge::restore_checkpoint(conn, &entry.name, &name, expected.as_deref())
                } else {
                    bridge::save_revision_as_view(conn, &entry.revision, &name, expected.as_deref())
                };
                result.map(|saved| {
                    (
                        format!(
                            "Restored {} `{}` as view `{}`",
                            entry.kind.label(),
                            entry.name,
                            name
                        ),
                        vec![
                            format!("revision {}", saved.revision),
                            format!("items {}", saved.item_count),
                        ],
                        (VersionKind::View, name.clone(), saved.revision.clone()),
                    )
                })
            }
            NamePurpose::Checkpoint { revision } => {
                bridge::create_checkpoint(conn, revision, &name).map(|()| {
                    (
                        format!("Saved checkpoint `{name}`"),
                        vec![
                            format!("revision {revision}"),
                            "checkpoint frozen for later restore".to_owned(),
                        ],
                        (VersionKind::Checkpoint, name.clone(), revision.clone()),
                    )
                })
            }
        };
        match outcome {
            Ok((title, detail, select)) => {
                self.error = None;
                self.detail_title = title;
                self.detail = detail;
                self.filter.clear();
                self.filter_editing = false;
                if let Err(error) = self.refresh(conn, Some(select)) {
                    self.show_error(format!("{error:#}"));
                }
            }
            Err(error) => {
                self.show_error(format!("{error:#}"));
                self.name_prompt = Some(prompt);
            }
        }
    }

    fn return_picker(
        &mut self,
        target: Result<Option<StudioTarget>>,
        branch: bool,
    ) -> OverlayOutcome {
        match target {
            Ok(Some(target)) => {
                let request = if branch {
                    StudioRequest::Branch(target)
                } else {
                    StudioRequest::Save(target)
                };
                OverlayOutcome::Picker(Box::new(PickerResult::Studio(request)))
            }
            Ok(None) => {
                self.show_error("focus a local session or mark records first");
                OverlayOutcome::Continue
            }
            Err(error) => {
                self.show_error(format!("{error:#}"));
                OverlayOutcome::Continue
            }
        }
    }
}

/// Handle one key press while the Studio overlay is open.
pub(super) fn handle_key(
    panel: &mut StudioPanel,
    conn: &Connection,
    key: KeyEvent,
    mut target: impl FnMut() -> Result<Option<StudioTarget>>,
) -> OverlayOutcome {
    if panel.name_prompt.is_some() {
        panel.handle_name_key(conn, key);
        return OverlayOutcome::Continue;
    }
    if panel.filter_editing {
        panel.handle_filter_key(key);
        return OverlayOutcome::Continue;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return OverlayOutcome::Continue;
    }
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => return OverlayOutcome::Close,
        KeyCode::Char('j') | KeyCode::Down => panel.move_cursor(1),
        KeyCode::Char('k') | KeyCode::Up => panel.move_cursor(-1),
        KeyCode::Char('g') | KeyCode::Home => panel.move_from_edge(false),
        KeyCode::Char('G') | KeyCode::End => panel.move_from_edge(true),
        KeyCode::Char('/') => {
            panel.filter_editing = true;
            panel.error = None;
        }
        KeyCode::Enter => panel.open_selected(conn),
        KeyCode::Char('d') => panel.preview_selection_diff(conn, target()),
        KeyCode::Char('u') => panel.move_view_head(conn, false),
        KeyCode::Char('r') => panel.move_view_head(conn, true),
        KeyCode::Char('R') => panel.begin_restore(),
        KeyCode::Char('c') => panel.begin_checkpoint(),
        KeyCode::Char('b') => panel.branch_selected(conn),
        KeyCode::Char('S') => return panel.return_picker(target(), false),
        KeyCode::Char('B') => return panel.return_picker(target(), true),
        _ => {}
    }
    OverlayOutcome::Continue
}

/// Append pasted text to the active filter or name prompt.
pub(super) fn handle_paste(panel: &mut StudioPanel, text: &str) {
    let clean: String = text
        .replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .chars()
        .filter(|ch| !ch.is_control())
        .collect();
    if let Some(prompt) = panel.name_prompt.as_mut() {
        prompt.value.push_str(&clean);
    } else if panel.filter_editing {
        panel.filter.push_str(&clean);
        panel.apply_filter();
        panel.cursor = 0;
    }
}

fn short_revision(revision: &str) -> String {
    revision.chars().take(12).collect()
}

fn shown_lines(shown: &ShownRevision) -> Vec<String> {
    let mut lines = vec![
        format!("revision {}", shown.revision),
        format!("items {}", shown.items.len()),
    ];
    if shown.items.is_empty() {
        lines.push("(no items)".to_owned());
        return lines;
    }
    for item in &shown.items {
        let reference = item.reference.as_deref().unwrap_or("-");
        lines.push(format!(
            "{}. {} #{} {} | {} | {}",
            item.position, item.kind, item.index, item.source, reference, item.summary
        ));
    }
    lines
}

fn diff_lines(diff: &RevisionDiff) -> Vec<String> {
    let mut lines = vec![
        format!("left  {}", diff.left),
        format!("right {}", diff.right),
    ];
    if diff.changes.is_empty() {
        lines.push("no differences".to_owned());
        return lines;
    }
    for change in &diff.changes {
        let line = match (&change.before, &change.after) {
            (Some(before), Some(after)) => {
                format!("#{} ~ {before} -> {after}", change.index)
            }
            (None, Some(after)) => format!("#{} + {after}", change.index),
            (Some(before), None) => format!("#{} - {before}", change.index),
            (None, None) => format!("#{} changed", change.index),
        };
        lines.push(line);
    }
    lines
}

/// Paint the overlay over the whole workspace frame, including its footer.
pub(super) fn render_overlay(frame: &mut Frame, panel: &StudioPanel) {
    let area = frame.area();
    frame.render_widget(Clear, area);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(1)])
        .split(area);
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(chunks[0]);

    let title = if panel.filter_editing {
        format!("Studio Versions  filter> {}", panel.filter)
    } else if panel.filter.trim().is_empty() {
        "Studio Versions".to_owned()
    } else {
        format!("Studio Versions  filter: {}", panel.filter)
    };
    let items: Vec<ratatui::widgets::ListItem<'_>> = if panel.visible.is_empty() {
        vec![ratatui::widgets::ListItem::new(Span::styled(
            "<empty>",
            Style::default().fg(theme::dim()),
        ))]
    } else {
        panel
            .visible
            .iter()
            .filter_map(|index| panel.all.get(*index))
            .map(|entry| {
                let kind_style = Style::default()
                    .fg(if entry.kind == VersionKind::View {
                        theme::accent()
                    } else {
                        theme::muted()
                    })
                    .add_modifier(Modifier::BOLD);
                ratatui::widgets::ListItem::new(Line::from(vec![
                    Span::styled(format!("{:<10} ", entry.kind.label()), kind_style),
                    Span::styled(entry.name.clone(), Style::default().fg(theme::help_text())),
                    Span::styled(
                        format!("  {}", short_revision(&entry.revision)),
                        Style::default().fg(theme::dim()),
                    ),
                ]))
            })
            .collect()
    };
    let mut state = ratatui::widgets::ListState::default();
    state.select(
        (!panel.visible.is_empty())
            .then_some(panel.cursor.min(panel.visible.len().saturating_sub(1))),
    );
    render_list_panel(frame, body[0], Panel::new("V", title, true), items, &state);

    let mut lines: Vec<Line<'_>> = Vec::new();
    if let Some(prompt) = panel.name_prompt.as_ref() {
        let label = match prompt.purpose {
            NamePurpose::Restore(_) => "Restore as view name",
            NamePurpose::Checkpoint { .. } => "Checkpoint name",
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{label}: "),
                Style::default()
                    .fg(theme::accent())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                prompt.value.clone(),
                Style::default().fg(theme::help_text()),
            ),
        ]));
        lines.push(Line::from(""));
    }
    if let Some(error) = panel.error.as_deref() {
        for line in error.lines() {
            lines.push(Line::styled(
                line.to_owned(),
                Style::default().fg(theme::failure()),
            ));
        }
        lines.push(Line::from(""));
    }
    for line in &panel.detail {
        lines.push(Line::styled(
            line.clone(),
            Style::default().fg(theme::help_text()),
        ));
    }
    let detail = Paragraph::new(Text::from(lines))
        .block(panel_block(&Panel::new(
            "",
            panel.detail_title.clone(),
            true,
        )))
        .wrap(Wrap { trim: false });
    frame.render_widget(detail, body[1]);

    let controls = if panel.name_prompt.is_some() {
        "type name  Enter confirm  Esc cancel"
    } else if panel.filter_editing {
        "type to filter  Enter done  Esc finish"
    } else {
        "j/k move  / find  Enter open  d diff  R restore  c checkpoint  u undo  r redo  b branch  S save  B save+branch  Esc close"
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(controls, theme::footer_style()))),
        chunks[1],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use serde_json::json;
    use sivtr_core::archive::{schema, session_store, SessionOrigin};
    use sivtr_core::record::{
        WorkRecord, WorkRef, WorkSessionRef, WorkTime, RECORD_SCHEMA_VERSION,
    };
    use sivtr_core::session::{Session, SessionId};
    use sivtr_core::studio;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl_u() -> KeyEvent {
        KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)
    }

    fn memory_archive() -> (Connection, String, WorkRef) {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        schema::init_schema(&conn).expect("archive schema");
        let record = WorkRecord {
            schema_version: RECORD_SCHEMA_VERSION,
            work_ref: WorkRef::terminal("native-overlay", 1),
            session: WorkSessionRef {
                canonical_id: None,
                path: None,
                provider: None,
            },
            cwd: None,
            time: WorkTime::default(),
            status: None,
            title: "overlay".to_owned(),
            parts: vec![crate::test_fixtures::message_part(
                1,
                sivtr_core::record::MessageRole::User,
                "hello overlay",
            )],
        };
        let reference = record.work_ref.clone();
        let session = Session::from_records(
            SessionId::new("native-overlay").expect("id"),
            "terminal",
            vec![record],
        );
        let canonical = session_store::ingest(&conn, &session, None, SessionOrigin::Import)
            .expect("seed")
            .to_string();
        assert_eq!(reference.session(), canonical);
        (conn, canonical, reference)
    }

    fn press(
        panel: &mut StudioPanel,
        conn: &Connection,
        event: KeyEvent,
        target: &mut impl FnMut() -> Result<Option<StudioTarget>>,
    ) -> OverlayOutcome {
        handle_key(panel, conn, event, target)
    }

    fn selected_revision(panel: &StudioPanel) -> (VersionKind, String, String) {
        let entry = panel.current().expect("selected entry");
        (entry.kind, entry.name.clone(), entry.revision.clone())
    }

    #[test]
    fn overlay_keyboard_finds_opens_diffs_undoes_restores_and_branches() {
        let (conn, canonical, reference) = memory_archive();
        let target = StudioTarget::Selection(vec![reference.clone()]);
        let saved = bridge::save(&conn, &target, "experiment").expect("save experiment");
        let edit = json!({
            "op": "edit",
            "revision": saved.revision,
            "name": "experiment",
            "expected": saved.revision,
            "edits": [{"action": "mask", "index": 1, "path": "/parts/0/content/Text/content"}]
        });
        let edited = studio::execute(&conn, edit).expect("edit experiment");
        let edited_revision = edited["revision"]
            .as_str()
            .expect("edited revision")
            .to_owned();
        bridge::create_checkpoint(&conn, &saved.revision, "before-cut").expect("checkpoint");

        let mut panel = StudioPanel::open(&conn);
        let mut target_provider = || Ok(Some(target.clone()));
        assert_eq!(
            selected_revision(&panel),
            (
                VersionKind::View,
                "experiment".into(),
                edited_revision.clone()
            )
        );

        // `d` previews the current selection against the opened view.
        assert!(matches!(
            press(
                &mut panel,
                &conn,
                key(KeyCode::Char('d')),
                &mut target_provider
            ),
            OverlayOutcome::Continue
        ));
        assert!(panel.detail_title.contains("Selection diff"));
        let diff_text = panel.detail.join("\n");
        assert!(diff_text.contains("[masked]"), "{diff_text}");
        assert!(diff_text.contains("hello overlay"), "{diff_text}");
        assert!(diff_text.contains(&reference.to_string()), "{diff_text}");

        // `u` / `r` move the view head with CAS.
        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('u')),
            &mut target_provider,
        );
        assert!(panel.error.is_none(), "{:?}", panel.error);
        assert_eq!(
            selected_revision(&panel),
            (
                VersionKind::View,
                "experiment".into(),
                saved.revision.clone()
            )
        );
        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('r')),
            &mut target_provider,
        );
        assert!(panel.error.is_none(), "{:?}", panel.error);
        assert_eq!(
            selected_revision(&panel),
            (
                VersionKind::View,
                "experiment".into(),
                edited_revision.clone()
            )
        );

        // `/` finds checkpoints; Enter opens the revision and its WorkRef.
        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('/')),
            &mut target_provider,
        );
        for ch in "before".chars() {
            press(
                &mut panel,
                &conn,
                key(KeyCode::Char(ch)),
                &mut target_provider,
            );
        }
        press(&mut panel, &conn, key(KeyCode::Enter), &mut target_provider);
        assert_eq!(
            selected_revision(&panel),
            (
                VersionKind::Checkpoint,
                "before-cut".into(),
                saved.revision.clone()
            )
        );
        press(&mut panel, &conn, key(KeyCode::Enter), &mut target_provider);
        assert!(
            panel.detail_title.contains("Opened checkpoint"),
            "{}",
            panel.detail_title
        );
        let opened = panel.detail.join("\n");
        assert!(opened.contains(&saved.revision), "{opened}");
        assert!(opened.contains(&reference.to_string()), "{opened}");
        assert!(opened.contains("hello overlay"), "{opened}");

        // `R` restores the checkpoint into a new view.
        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('R')),
            &mut target_provider,
        );
        assert!(panel.name_prompt.is_some());
        press(&mut panel, &conn, key(KeyCode::Enter), &mut target_provider);
        assert!(panel.name_prompt.is_none());
        assert!(panel.error.is_none(), "{:?}", panel.error);
        assert!(
            panel.detail_title.contains("Restored checkpoint"),
            "{}",
            panel.detail_title
        );
        assert!(panel.all.iter().any(|entry| {
            entry.kind == VersionKind::View
                && entry.name == "before-cut-restored"
                && entry.revision == saved.revision
        }));

        // `c` saves a checkpoint at the selected revision.
        let (kind, name, revision) = selected_revision(&panel);
        assert_eq!(kind, VersionKind::View);
        assert_eq!(name, "before-cut-restored");
        assert_eq!(revision, saved.revision);
        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('c')),
            &mut target_provider,
        );
        assert!(panel.name_prompt.is_some());
        press(&mut panel, &conn, key(KeyCode::Enter), &mut target_provider);
        assert!(panel.error.is_none(), "{:?}", panel.error);
        assert!(panel.all.iter().any(|entry| {
            entry.kind == VersionKind::Checkpoint && entry.revision == saved.revision
        }));

        // Find the live view again and fork it into a local archive branch.
        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('/')),
            &mut target_provider,
        );
        press(&mut panel, &conn, ctrl_u(), &mut target_provider);
        for ch in "experiment".chars() {
            press(
                &mut panel,
                &conn,
                key(KeyCode::Char(ch)),
                &mut target_provider,
            );
        }
        press(&mut panel, &conn, key(KeyCode::Enter), &mut target_provider);
        let (kind, name, revision) = selected_revision(&panel);
        assert_eq!(
            (kind, name.as_str(), revision.as_str()),
            (VersionKind::View, "experiment", edited_revision.as_str())
        );
        let before: i64 = conn
            .query_row("SELECT count(*) FROM sessions", [], |row| row.get(0))
            .expect("session count");
        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('b')),
            &mut target_provider,
        );
        assert!(panel.error.is_none(), "{:?}", panel.error);
        assert!(
            panel.detail_title.contains("Branched"),
            "{}",
            panel.detail_title
        );
        let branch_text = panel.detail.join("\n");
        assert!(branch_text.contains("session "));
        assert!(!branch_text
            .to_lowercase()
            .contains("provider process started false"));
        let after: i64 = conn
            .query_row("SELECT count(*) FROM sessions", [], |row| row.get(0))
            .expect("session count");
        assert_eq!(after, before + 1, "fork creates one local archive branch");
        let acp_children: i64 = conn
            .query_row(
                "SELECT count(*) FROM sessions WHERE provider='acp' AND global_id != ?1",
                [canonical],
                |row| row.get(0),
            )
            .expect("acp branch count");
        assert_eq!(acp_children, 1);
    }

    #[test]
    fn overlay_conflict_keeps_the_other_writer_head_and_shows_error() {
        let (conn, _, reference) = memory_archive();
        let target = StudioTarget::Selection(vec![reference.clone()]);
        let saved = bridge::save(&conn, &target, "experiment").expect("save");
        let mut panel = StudioPanel::open(&conn);
        let mut target_provider = || Ok(Some(target.clone()));
        assert_eq!(selected_revision(&panel).2, saved.revision);

        let edit = json!({
            "op": "edit",
            "revision": saved.revision,
            "name": "experiment",
            "expected": saved.revision,
            "edits": [{"action": "mask", "index": 1, "path": "/parts/0/content/Text/content"}]
        });
        let external = studio::execute(&conn, edit).expect("external edit");
        let external_revision = external["revision"].as_str().expect("revision").to_owned();

        press(
            &mut panel,
            &conn,
            key(KeyCode::Char('u')),
            &mut target_provider,
        );
        let error = panel.error.as_deref().expect("conflict must be shown");
        assert!(error.contains("view conflict"), "{error}");
        assert_eq!(selected_revision(&panel).2, external_revision);
        let head = bridge::catalog(&conn)
            .expect("catalog")
            .into_iter()
            .find(|entry| entry.kind == VersionKind::View && entry.name == "experiment")
            .expect("view");
        assert_eq!(head.revision, external_revision);
    }

    #[test]
    fn overlay_remote_target_stays_read_only_and_save_branch_delegate() {
        let (conn, _, reference) = memory_archive();
        let target = StudioTarget::Selection(vec![reference.clone()]);
        let saved = bridge::save(&conn, &target, "experiment").expect("save");
        let mut panel = StudioPanel::open(&conn);
        let mut remote = || Err(anyhow::anyhow!("mounted remote selections cannot be saved"));
        press(&mut panel, &conn, key(KeyCode::Char('d')), &mut remote);
        assert!(panel
            .error
            .as_deref()
            .is_some_and(|error| error.contains("mounted remote")));
        let before = bridge::catalog(&conn).expect("catalog").len();
        match press(&mut panel, &conn, key(KeyCode::Char('S')), &mut remote) {
            OverlayOutcome::Continue => {}
            _ => panic!("remote save must stay in the overlay with an error"),
        }
        assert!(panel
            .error
            .as_deref()
            .is_some_and(|error| error.contains("mounted remote")));
        assert_eq!(bridge::catalog(&conn).expect("catalog").len(), before);

        let mut local = || Ok(Some(target.clone()));
        match press(&mut panel, &conn, key(KeyCode::Char('S')), &mut local) {
            OverlayOutcome::Picker(result) => match *result {
                PickerResult::Studio(StudioRequest::Save(target)) => {
                    assert_eq!(target, StudioTarget::Selection(vec![reference.clone()]));
                }
                _ => panic!("S must delegate to the existing save prompt path"),
            },
            _ => panic!("S must delegate to the existing save prompt path"),
        }
        match press(&mut panel, &conn, key(KeyCode::Char('B')), &mut local) {
            OverlayOutcome::Picker(result) => match *result {
                PickerResult::Studio(StudioRequest::Branch(target)) => {
                    assert_eq!(target, StudioTarget::Selection(vec![reference]));
                }
                _ => panic!("B must delegate to the existing branch prompt path"),
            },
            _ => panic!("B must delegate to the existing branch prompt path"),
        }
        match press(&mut panel, &conn, key(KeyCode::Esc), &mut local) {
            OverlayOutcome::Close => {}
            _ => panic!("Esc closes the overlay"),
        }
        assert_eq!(saved.revision.len(), 64);
    }
}
