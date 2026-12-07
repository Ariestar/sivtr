//! Import durable Claude.ai and ChatGPT conversation exports into archive.db.

use anyhow::Result;

use crate::cli::{ImportArchiveArgs, ImportProvider, ImportSessionsArgs};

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
