//! Import durable Claude.ai and ChatGPT conversation exports into archive.db.

use anyhow::Result;

use crate::cli::{
    ImportArchiveArgs, ImportHistoryArgs, ImportHistoryShell, ImportProvider, ImportSessionsArgs,
};

pub fn execute(args: &ImportSessionsArgs) -> Result<()> {
    let provider = match args.provider {
        ImportProvider::ClaudeAi => "claude-ai",
        ImportProvider::ChatGpt => "chatgpt",
    };
    let report =
        sivtr_core::archive::ops::import_sessions(provider, &args.path.display().to_string())?;
    println!(
        "imported {} {} sessions from {}",
        report.imported,
        report.provider,
        args.path.display()
    );
    Ok(())
}

pub fn execute_archive(args: &ImportArchiveArgs) -> Result<()> {
    let report = sivtr_core::archive::ops::import_archive(&args.path)?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "imported {} archived sessions ({} skipped) from {}",
            report.imported,
            report.skipped,
            args.path.display()
        );
    }
    Ok(())
}

pub fn execute_history(args: &ImportHistoryArgs) -> Result<()> {
    let shell = match args.shell {
        ImportHistoryShell::Bash => sivtr_core::history::HistoryShell::Bash,
        ImportHistoryShell::Zsh => sivtr_core::history::HistoryShell::Zsh,
        ImportHistoryShell::Fish => sivtr_core::history::HistoryShell::Fish,
        ImportHistoryShell::Powershell => sivtr_core::history::HistoryShell::PowerShell,
    };
    let report = sivtr_core::history::import_history(shell, args.path.as_deref(), args.limit)?;
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "shell": report.shell,
                "path": report.path.display().to_string(),
                "commands": report.commands,
                "session_id": report.session_id,
            }))?
        );
    } else {
        println!(
            "imported {} {} commands from {} into session {}",
            report.commands,
            report.shell,
            report.path.display(),
            report.session_id
        );
    }
    Ok(())
}
