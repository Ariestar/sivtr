use anyhow::Result;

use crate::cli::{ServeAction, ServeCommand};
use crate::output;
use crate::remote::{ipc, launch};

/// Run a daemon command, preserving control errors from an active daemon.
pub fn execute(command: &ServeCommand) -> Result<()> {
    match command.action {
        ServeAction::Start => launch::start(true),
        ServeAction::Stop => launch::stop(),
        ServeAction::Restart => {
            if ipc::status()?.is_some() {
                launch::stop()?;
            }
            launch::start(true)
        }
        ServeAction::Status => launch::status(),
        ServeAction::Logs => {
            output::plain(ipc::daemon_log_path().display().to_string());
            Ok(())
        }
        ServeAction::Foreground => crate::remote::daemon::run(),
    }
}
