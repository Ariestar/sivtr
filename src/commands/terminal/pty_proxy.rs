use anyhow::{Context, Result};
use sivtr_core::config::SivtrConfig;
use std::io::Write;

use crate::cli::PtyProxyAction;
use crate::output;
use crate::pty::{Pending, PROXIED_ENV, PROXY_ENV};

pub fn execute(action: &PtyProxyAction) -> Result<()> {
    match action {
        PtyProxyAction::Run { command, args } => run(command, args),
        PtyProxyAction::Report {
            command_id,
            command,
            prompt,
            cwd,
            exit,
            echoed_input,
            no_marker,
        } => report(
            command_id,
            command,
            prompt,
            cwd,
            *exit,
            *echoed_input,
            *no_marker,
        ),
    }
}

/// Run the shell inside the capture pty.
///
/// Any failure falls back to an ordinary shell, so a broken proxy can never
/// cost the user their terminal — just their capture.
fn run(program: &str, args: &[String]) -> Result<()> {
    let enabled = match SivtrConfig::load() {
        Ok(config) => config.pty_proxy.enabled,
        Err(error) => {
            output::warning(format!("cannot read capture settings: {error:#}"));
            output::hint(
                "starting the shell without capture; fix settings with `sivtr config edit`",
            );
            return spawn_shell(program, args);
        }
    };
    if !enabled {
        // Capture is off: the rc block is either stale or deliberately kept.
        // Hand the terminal straight to the shell.
        return spawn_shell(program, args);
    }

    match crate::pty::run(program, args) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            output::warning(format!("pty-proxy unavailable: {error:#}"));
            output::hint("starting the shell without capture");
            spawn_shell(program, args)
        }
    }
}

/// Start the shell as a child and exit with its status.
///
/// Marks the child as running *inside* a proxy; without that the rc guard would
/// exec the proxy again and loop forever.
fn spawn_shell(program: &str, args: &[String]) -> Result<()> {
    let status = std::process::Command::new(program)
        .args(args)
        .env(PROXIED_ENV, "1")
        .env_remove(PROXY_ENV)
        .status()
        .with_context(|| format!("failed to start {program}"))?;
    std::process::exit(status.code().unwrap_or(1));
}

/// Hand one finished command to the proxy, then close its block.
///
/// The metadata is appended to the terminal's pending journal *before* the `D`
/// marker reaches the pty: the marker is the proxy's cue to read the next entry,
/// so writing first removes any race between the two processes. The marker
/// carries a random token (never command metadata) so the proxy binds it to
/// exactly this report even if an earlier `D` was lost. With `no_marker`,
/// fish's own OSC 133 `C`/`D` markers bound the block and only the metadata
/// needs to be prepared.
fn report(
    command_id: &str,
    command: &str,
    prompt: &str,
    cwd: &str,
    exit: i32,
    echoed_input: bool,
    no_marker: bool,
) -> Result<()> {
    let Some(terminal_id) = std::env::var("SIVTR_TERMINAL_ID")
        .ok()
        .filter(|id| !id.trim().is_empty())
    else {
        return Ok(());
    };

    let pending = Pending {
        command_id: non_empty(command_id),
        prompt: prompt.to_string(),
        command: command.to_string(),
        cwd: non_empty(cwd),
        echoed_input,
    };
    if no_marker {
        crate::pty::append_pending_queued_at_start(&terminal_id, &pending)
            .context("failed to write pty-proxy report")?;
        return Ok(());
    }
    let token = new_report_token()?;
    crate::pty::append_pending_with_token(&terminal_id, &pending, &token)
        .context("failed to write pty-proxy report")?;
    let mut stdout = std::io::stdout();
    write!(stdout, "{}", end_marker(exit, &token)).context("failed to write completion marker")?;
    stdout
        .flush()
        .context("failed to flush completion marker")?;
    Ok(())
}

fn end_marker(exit: i32, token: &str) -> String {
    format!("\x1b]133;D;{exit};sivtr={token}\x1b\\")
}

fn new_report_token() -> Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).context("failed to generate a report token")?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut token = String::with_capacity(random.len() * 2);
    for byte in random {
        token.push(HEX[(byte >> 4) as usize] as char);
        token.push(HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(token)
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::{end_marker, new_report_token};

    #[test]
    fn report_tokens_are_unique_random_hex_and_markers_carry_only_the_token() {
        let first = new_report_token().expect("token");
        let second = new_report_token().expect("token");
        assert_eq!(first.len(), 32);
        assert_eq!(second.len(), 32);
        assert_ne!(first, second);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));

        let marker = end_marker(7, &first);
        assert_eq!(marker, format!("\x1b]133;D;7;sivtr={first}\x1b\\"));
        assert!(!marker.contains("command"));
    }
}
