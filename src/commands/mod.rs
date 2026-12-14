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

use anyhow::{Context, Result};
use dialoguer::Input;

use crate::output;

pub mod browse;
pub mod interactive;
pub mod memory;
pub mod remote;
pub mod select;
pub(crate) mod studio_selection;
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
            let (id, url, expires) = match share_request_to_web(&request, true) {
                Ok(shared) => shared,
                Err(error) if error.to_string().contains("share payload is") => {
                    output::warning(
                        "share exceeds the attachment limit; retrying without attachments",
                    );
                    share_request_to_web(&request, false)?
                }
                Err(error) => return Err(error),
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
        browse::PickerResult::Lifecycle(request) => run_lifecycle(request),
        browse::PickerResult::Studio(request) => run_studio(request),
    }
}

fn share_request_to_web(
    request: &browse::ShareRequest,
    include_attachments: bool,
) -> Result<(String, String, String)> {
    match request {
        browse::ShareRequest::Session(session_id) => {
            system::cloud::share_session_to_web_with(session_id, include_attachments)
        }
        browse::ShareRequest::Selection(anchors) => {
            system::cloud::share_selection_to_web_with(anchors, include_attachments)
        }
    }
}

fn run_lifecycle(request: browse::LifecycleRequest) -> Result<()> {
    let conn = sivtr_core::archive::open()?;
    match request {
        browse::LifecycleRequest::Export(session_id) => {
            let providers = sivtr_core::agents::writer::native_writer_providers()
                .iter()
                .map(|provider| provider.command_name())
                .collect::<Vec<_>>()
                .join(", ");
            let provider = prompt(&format!("Provider ({providers})"), "claude")?;
            let provider = sivtr_core::agents::AgentProvider::parse(provider.trim())
                .with_context(|| format!("unknown agent provider `{}`", provider.trim()))?;
            let default_root = std::env::current_dir()
                .context("failed to resolve the current directory")?
                .display()
                .to_string();
            let root = prompt("Provider store root", &default_root)?;
            let path = sivtr_core::archive::session_store::export_session(
                &conn,
                &sivtr_core::archive::session_store::ExportRequest {
                    query: sivtr_core::archive::session_store::SessionQuery::Canonical(
                        sivtr_core::session::SessionId::new(session_id)?,
                    ),
                    provider,
                    root: std::path::PathBuf::from(root.trim()),
                },
            )?;
            output::success(format!("exported to {}", path.display()));
            Ok(())
        }
        browse::LifecycleRequest::Fork(session_id) => {
            let command = prompt("ACP agent command", "")?;
            let argv: Vec<String> = command.split_whitespace().map(str::to_string).collect();
            anyhow::ensure!(!argv.is_empty(), "ACP agent command is empty");
            let cwd = std::env::current_dir().context("failed to resolve the current directory")?;
            let source = sivtr_core::archive::session_store::SessionQuery::Canonical(
                sivtr_core::session::SessionId::new(session_id)?,
            )
            .load(&conn)?
            .context("session has no archived event log")?;
            let child =
                sivtr_core::archive::session_store::replay_into_agent(&conn, &source, &argv, &cwd)?;
            output::success(format!("forked into {}", child.as_str()));
            Ok(())
        }
        browse::LifecycleRequest::Resume(session_id) => {
            let command = prompt(
                "ACP agent command",
                "npx -y @zed-industries/claude-code-acp",
            )?;
            let argv: Vec<String> = command.split_whitespace().map(str::to_string).collect();
            anyhow::ensure!(!argv.is_empty(), "ACP agent command is empty");
            let prompt_text = prompt("Prompt", "")?;
            anyhow::ensure!(!prompt_text.trim().is_empty(), "prompt is empty");
            let requested = sivtr_core::session::SessionId::new(session_id)?;
            let agent_id =
                sivtr_core::archive::session_store::native_link(&conn, &requested, "acp")?
                    .map(|link| link.native_id)
                    .unwrap_or_else(|| requested.as_str().to_string());
            let cwd = std::env::current_dir().context("failed to resolve the current directory")?;
            let turn = sivtr_core::acp::resume(&argv, &agent_id, &cwd, &prompt_text)?;
            output::success(format!(
                "resumed {} ({} updates)",
                turn.session_id,
                turn.updates.len()
            ));
            Ok(())
        }
    }
}

/// Save or branch a work version from the picker's WorkSet selection or the
/// focused session. The picker has already rejected remote mounts; studio
/// itself only writes the local archive.
fn run_studio(request: browse::StudioRequest) -> Result<()> {
    match request {
        browse::StudioRequest::Save(target) => {
            let name = prompt("Work version name", "")?;
            let conn =
                sivtr_core::archive::open().context("failed to open the workspace archive")?;
            let saved = studio_selection::save(&conn, &target, &name)?;
            output::success(format!("saved work version `{}`", name.trim()));
            output::detail("revision", &saved.revision);
            output::detail("items", saved.item_count);
            output::hint("the revision is frozen; forks read it by this id");
            Ok(())
        }
        browse::StudioRequest::Branch(target) => {
            let name = prompt("Branch name", "")?;
            let conn =
                sivtr_core::archive::open().context("failed to open the workspace archive")?;
            let saved = studio_selection::save(&conn, &target, &name)?;
            let session_id = studio_selection::fork(&conn, &saved.revision)?;
            output::success(format!("branched a new session from `{}`", name.trim()));
            output::detail("revision", &saved.revision);
            output::detail("session", &session_id);
            Ok(())
        }
    }
}

fn prompt(label: &str, default: &str) -> Result<String> {
    Input::<String>::new()
        .with_prompt(label)
        .default(default.to_string())
        .interact_text()
        .context("failed to read the lifecycle input")
}
