//! Agent Client Protocol client core.

pub mod agent;
mod interaction;
pub mod process;
pub mod runtime;

pub use agent::{resume, run, AgentTurn};
pub use interaction::{interaction_ended, with_interaction};
pub use process::AcpProcess;
pub use runtime::{AcpClient, AcpResponse};
