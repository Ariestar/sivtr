mod crud;
mod entry;
mod import;
mod ingest;
mod log;
mod native_link;
mod project;
mod transcript;

use anyhow::Result;
use std::path::PathBuf;

use crate::workspace;

pub use crud::{
    content_hash, delete, export_native, fork_at, resolve_reference, DeleteReport, DeleteScope,
};
pub use entry::{
    append_entry, load_entries, load_state, render_entries, render_entries_ansi, render_entry,
    render_entry_ansi, render_input, save_state, LoadedEntry, SessionEntry, SessionState,
};
pub use import::replay_into_agent;
pub use ingest::{ingest, ingest_with_link};
pub use log::{load, load_for, replace_events, replay};
pub(crate) use native_link::upsert_in_tx as upsert_native_link_in_tx;
pub use native_link::{
    for_session as native_link, session_for_native, upsert as upsert_native_link, NativeLink,
};
pub use project::{events_from_records, project};
pub use transcript::{EventSeq, PermissionDecision, Session, SessionEvent, SessionId, ToolStatus};

/// Session log for the terminal running this process, when it is inside a repo.
pub fn current_log_path() -> Result<Option<PathBuf>> {
    workspace::current_terminal_log_path()
}
