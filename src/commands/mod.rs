//! Command modules grouped by product domain.
//!
//! ```text
//! terminal/  write terminal memory (init/flush/clear + run/pipe/import ingest)
//! memory/    read surface: workset + search/show/… + copy + terminal-only diff
//! browse/    workspace TUI product surface
//! select     relative dialogue selection (1 / A..B)
//! remote/    share/mount/serve CLI
//! system/    doctor/hotkey/mcp/…
//! ```

use anyhow::Result;

pub mod browse;
pub mod interactive;
pub mod memory;
pub mod remote;
pub mod select;
pub mod system;
pub mod terminal;
pub(crate) mod thread_versions;

pub(crate) fn finish_picker(
    result: browse::PickerResult,
    print_full: bool,
    regex: Option<&str>,
    lines: Option<&str>,
    ansi: bool,
) -> Result<()> {
    match result {
        browse::PickerResult::Picked(picked) => {
            memory::copy::export_picked(&picked, print_full, regex, lines, ansi)
        }
    }
}
