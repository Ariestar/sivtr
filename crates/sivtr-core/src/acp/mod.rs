//! Agent Client Protocol client core.

pub mod agent;
mod interaction;
pub mod mcp;
pub mod process;
pub mod runtime;

pub use agent::{resume, run, AgentTurn};
pub use interaction::{interaction_ended, with_interaction};
pub use mcp::McpServerStdio;
pub use process::AcpProcess;
pub use runtime::{AcpClient, AcpResponse};

pub(crate) use interaction::is_cancelled as interaction_cancelled;
