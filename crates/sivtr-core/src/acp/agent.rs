//! High-level ACP session operations.

use anyhow::Result;
use serde_json::Value;
use std::path::Path;

use super::process::AcpProcess;

/// Result of one prompt round-trip.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentTurn {
    pub session_id: String,
    pub updates: Vec<Value>,
}

/// Start a fresh ACP session and send one prompt.
///
/// # Errors
///
/// Returns an error when the agent cannot initialize, create a session, or
/// answer the prompt.
pub fn run(argv: &[String], cwd: &Path, prompt: &str) -> Result<AgentTurn> {
    let mut agent = AcpProcess::spawn(argv, Some(cwd))?;
    agent.initialize()?;
    let session_id = agent.new_session(&cwd.display().to_string())?;
    let updates = agent.prompt(&session_id, prompt)?;
    Ok(AgentTurn {
        session_id,
        updates,
    })
}

/// Load an existing ACP session and send one prompt.
///
/// # Errors
///
/// Returns an error when the agent cannot initialize, load the session, or
/// answer the prompt.
pub fn resume(argv: &[String], session_id: &str, cwd: &Path, prompt: &str) -> Result<AgentTurn> {
    let mut agent = AcpProcess::spawn(argv, Some(cwd))?;
    agent.initialize()?;
    agent.load_session(session_id, &cwd.display().to_string())?;
    let updates = agent.prompt(session_id, prompt)?;
    Ok(AgentTurn {
        session_id: session_id.to_string(),
        updates,
    })
}
