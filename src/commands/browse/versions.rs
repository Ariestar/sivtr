//! Thread Version overlay for the workspace picker.
//!
//! Lists immutable Thread Versions, opens their body items, diffs a Version
//! against the current Thread head, forks a new Thread at a Version, and
//! restores an earlier Version as a new Version through the Thread core.

use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::prelude::{Frame, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};
use rusqlite::Connection;

use crate::commands::thread_versions::{self as bridge, RevisionDiff, ShownRevision, VersionEntry};
use crate::tui::pane::{panel_block, render_list_panel, Panel};
use crate::tui::theme;

pub(super) struct VersionPanel {
    all: Vec<VersionEntry>,
    visible: Vec<usize>,
    pub(super) cursor: usize,
    filter: String,
    filter_editing: bool,
    pub(super) detail_title: String,
    pub(super) detail: Vec<String>,
    pub(super) error: Option<String>,
}

/// What the picker should do after one overlay key press.
pub(super) enum OverlayOutcome {
    Continue,
    Close,
}

impl VersionPanel {
    /// Open the overlay against the Thread store.
    pub(super) fn open(conn: &Connection) -> Self {
        let mut panel = Self {
            all: Vec::new(),
            visible: Vec::new(),
            cursor: 0,
            filter: String::new(),
            filter_editing: false,
            detail_title: "Thread Versions".to_owned(),
            detail: vec![
                "Enter opens the selected Version.".to_owned(),
                "d diffs it against the Thread head.".to_owned(),
                "r restores it as a new Version; b forks a new Thread.".to_owned(),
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
            detail_title: "Thread Versions".to_owned(),
            detail: Vec::new(),
            error: Some(error.to_string()),
        }
    }

    /// True while typing into the filter.
    pub(super) fn is_text_editing(&self) -> bool {
        self.filter_editing
    }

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
        self.visible = self
            .all
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                needle.is_empty()
                    || entry.name.to_lowercase().contains(&needle)
                    || entry.op.to_lowercase().contains(&needle)
                    || entry.revision.to_lowercase().contains(&needle)
                    || entry.thread_id.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
        if self.visible.is_empty() {
            self.cursor = 0;
        } else if self.cursor >= self.visible.len() {
            self.cursor = self.visible.len() - 1;
        }
    }

    fn refresh(&mut self, conn: &Connection, select: Option<(&str, &str)>) -> Result<()> {
        self.all = bridge::catalog(conn)?;
        self.apply_filter();
        if let Some((thread_id, revision)) = select {
            if let Some(position) = self.visible.iter().position(|index| {
                let entry = &self.all[*index];
                entry.thread_id == thread_id && entry.revision == revision
            }) {
                self.cursor = position;
            }
        }
        Ok(())
    }

    fn reload(&mut self, conn: &Connection, select: Option<(&str, &str)>) {
        if let Err(error) = self.refresh(conn, select) {
            self.show_error(format!("{error:#}"));
        }
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.visible.is_empty() {
            return;
        }
        let last = self.visible.len() as isize - 1;
        self.cursor = (self.cursor as isize + delta).clamp(0, last) as usize;
    }

    fn move_from_edge(&mut self, end: bool) {
        if !self.visible.is_empty() {
            self.cursor = if end { self.visible.len() - 1 } else { 0 };
        }
    }

    fn open_selected(&mut self, conn: &Connection) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no Thread Version selected");
            return;
        };
        match bridge::show_revision(conn, &entry.revision) {
            Ok(shown) => {
                self.error = None;
                self.detail_title = format!("Opened Version `{}`", short_revision(&entry.revision));
                self.detail = shown_lines(&shown);
            }
            Err(error) => self.show_error(format!("{error:#}")),
        }
    }

    fn preview_diff(&mut self, conn: &Connection) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no Thread Version selected");
            return;
        };
        let outcome = (|| -> Result<(RevisionDiff, String)> {
            let thread_id = bridge::owner_thread(conn, &entry.revision)?;
            let thread = sivtr_core::thread::store::get_thread(conn, &thread_id)?;
            let diff = bridge::diff_revisions(conn, &entry.revision, &thread.head_version)?;
            Ok((diff, thread.head_version))
        })();
        match outcome {
            Ok((diff, head)) => {
                self.error = None;
                self.detail_title = format!(
                    "Version diff: {} -> head {}",
                    short_revision(&diff.left),
                    short_revision(&head)
                );
                self.detail = diff_lines(&diff);
            }
            Err(error) => self.show_error(format!("{error:#}")),
        }
    }

    fn restore_selected(&mut self, conn: &Connection) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no Thread Version selected");
            return;
        };
        match bridge::restore_version(conn, &entry.revision) {
            Ok((thread_id, revision)) => {
                self.error = None;
                self.detail_title = "Restored a new Thread Version".to_owned();
                self.detail = vec![
                    format!("thread {thread_id}"),
                    format!("restored_from {}", entry.revision),
                    format!("new_version {revision}"),
                    "history unchanged; new immutable Version".to_owned(),
                ];
                self.reload(conn, Some((&thread_id, &revision)));
            }
            Err(error) => self.show_error(format!("{error:#}")),
        }
    }

    fn fork_selected(&mut self, conn: &Connection) {
        let Some(entry) = self.current().cloned() else {
            self.show_error("no Thread Version selected");
            return;
        };
        match bridge::fork(conn, &entry.revision) {
            Ok(thread_id) => {
                self.error = None;
                self.detail_title = "Forked a new Thread".to_owned();
                self.detail = vec![
                    format!("thread {thread_id}"),
                    format!("revision {}", entry.revision),
                    "zero body copy; no inherited Runs".to_owned(),
                ];
                self.reload(conn, Some((&thread_id, &entry.revision)));
            }
            Err(error) => self.show_error(format!("{error:#}")),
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
}

/// Handle one key press while the Version overlay is open.
pub(super) fn handle_key(
    panel: &mut VersionPanel,
    conn: &Connection,
    key: KeyEvent,
) -> OverlayOutcome {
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
        KeyCode::Char('d') => panel.preview_diff(conn),
        KeyCode::Char('r') | KeyCode::Char('R') => panel.restore_selected(conn),
        KeyCode::Char('b') | KeyCode::Char('f') => panel.fork_selected(conn),
        _ => {}
    }
    OverlayOutcome::Continue
}

/// Append pasted text to the active filter.
pub(super) fn handle_paste(panel: &mut VersionPanel, text: &str) {
    if panel.filter_editing {
        let clean: String = text
            .replace("\r\n", " ")
            .replace(['\r', '\n'], " ")
            .chars()
            .filter(|ch| !ch.is_control())
            .collect();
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
        format!("version {}", shown.revision),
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
            (Some(before), Some(after)) => format!("#{} ~ {before} -> {after}", change.index),
            (None, Some(after)) => format!("#{} + {after}", change.index),
            (Some(before), None) => format!("#{} - {before}", change.index),
            (None, None) => format!("#{} changed", change.index),
        };
        lines.push(line);
    }
    lines
}

/// Paint the overlay over the whole workspace frame, including its footer.
pub(super) fn render_overlay(frame: &mut Frame, panel: &VersionPanel) {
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
        format!("Thread Versions  filter> {}", panel.filter)
    } else if panel.filter.trim().is_empty() {
        "Thread Versions".to_owned()
    } else {
        format!("Thread Versions  filter: {}", panel.filter)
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
                    .fg(theme::accent())
                    .add_modifier(Modifier::BOLD);
                ratatui::widgets::ListItem::new(Line::from(vec![
                    Span::styled(format!("{:<10} ", entry.kind.label()), kind_style),
                    Span::styled(entry.name.clone(), Style::default().fg(theme::help_text())),
                    Span::styled(
                        format!("  {} · {}", entry.op, short_revision(&entry.revision)),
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
    lines.push(Line::from(Span::styled(
        panel.detail_title.clone(),
        Style::default()
            .fg(theme::accent())
            .add_modifier(Modifier::BOLD),
    )));
    if let Some(error) = &panel.error {
        lines.push(Line::from(Span::styled(
            format!("error: {error}"),
            Style::default().fg(theme::failure()),
        )));
    }
    if let Some(entry) = panel.current() {
        lines.push(Line::from(Span::styled(
            format!("thread {} · {}", entry.thread_id, entry.created),
            Style::default().fg(theme::dim()),
        )));
    }
    for line in &panel.detail {
        lines.push(Line::from(Span::styled(
            line.clone(),
            Style::default().fg(theme::help_text()),
        )));
    }
    let detail = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(panel_block(&Panel::new(
            "I",
            "Version detail".to_owned(),
            true,
        )));
    frame.render_widget(detail, body[1]);

    let footer = Line::from(vec![
        Span::styled(
            " Enter ",
            Style::default()
                .fg(theme::accent())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("open  ", Style::default().fg(theme::dim())),
        Span::styled(
            " d ",
            Style::default()
                .fg(theme::accent())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("diff head  ", Style::default().fg(theme::dim())),
        Span::styled(
            " r ",
            Style::default()
                .fg(theme::accent())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("restore  ", Style::default().fg(theme::dim())),
        Span::styled(
            " b ",
            Style::default()
                .fg(theme::accent())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("fork  ", Style::default().fg(theme::dim())),
        Span::styled(" / filter  Esc close", Style::default().fg(theme::dim())),
    ]);
    frame.render_widget(Paragraph::new(footer), chunks[1]);
}
