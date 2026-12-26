//! Agent Client Protocol client core.

pub mod agent;
mod interaction;
pub mod process;
pub mod runtime;

pub use agent::{resume, run, AgentTurn};
pub use interaction::with_interaction;
pub use process::AcpProcess;
pub use runtime::{AcpClient, AcpResponse};
