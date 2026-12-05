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

use crate::output;

pub mod browse;
pub mod interactive;
pub mod memory;
pub mod remote;
pub mod select;
pub mod system;
pub mod terminal;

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
        browse::PickerResult::Share(request) => {
            let (id, url, expires) = match request {
                browse::ShareRequest::Session(session_id) => {
                    system::cloud::share_session_to_web(&session_id)?
                }
                browse::ShareRequest::Selection(anchors) => {
                    system::cloud::share_selection_to_web(&anchors)?
                }
            };
            if let Err(error) = sivtr_core::export::clipboard::copy_to_clipboard(&url) {
                output::warning(format!("shared, but the link was not copied: {error}"));
            }
            output::success(format!("shared conversation for {expires}"));
            output::detail("capability", &id);
            output::detail("url", &url);
            output::hint("`sivtr share revoke <capability>` stops the link");
            Ok(())
        }
    }
}
