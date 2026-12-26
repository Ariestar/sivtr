mod entry;
mod native_link;
mod project;
mod transcript;

use anyhow::Result;
use std::path::PathBuf;

use crate::workspace;

pub use entry::{
    append_entry, load_entries, load_state, render_entries, render_entries_ansi, render_entry,
    render_entry_ansi, render_input, save_state, LoadedEntry, SessionEntry, SessionState,
};
pub use native_link::NativeLink;
pub(crate) use project::block_from_event;
pub use project::project;
pub use transcript::{
    attachment_hash, EventSeq, PermissionDecision, Session, SessionBody, SessionEvent, SessionId,
    ToolStatus,
};

/// Session log for the terminal running this process, when it is inside a repo.
pub fn current_log_path() -> Result<Option<PathBuf>> {
    workspace::current_terminal_log_path()
}
