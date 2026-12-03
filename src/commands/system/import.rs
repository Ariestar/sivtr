//! Import durable Claude.ai and ChatGPT conversation exports into archive.db.

use anyhow::Result;

use crate::cli::{ImportProvider, ImportSessionsArgs};

pub fn execute(args: &ImportSessionsArgs) -> Result<()> {
    let provider = match args.provider {
        ImportProvider::ClaudeAi => "claude-ai",
        ImportProvider::ChatGpt => "chatgpt",
    };
    let value =
        crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebImportSessions {
            provider: provider.to_string(),
            path: args.path.display().to_string(),
        })?;
    println!(
        "imported {} {} sessions from {}",
        value["imported"].as_u64().unwrap_or(0),
        value["provider"].as_str().unwrap_or(provider),
        args.path.display()
    );
    Ok(())
}
