//! Import durable Claude.ai and ChatGPT conversation exports into archive.db.

use anyhow::Result;

use crate::cli::{ImportProvider, ImportSessionsArgs};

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
