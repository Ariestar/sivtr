//! Native session writers and their capability matrix.

use anyhow::Result;
use std::path::{Path, PathBuf};

use super::{claude, AgentProvider};
use crate::session::Session;

/// Writes one provider-neutral session into a provider's native store.
pub trait AgentWriter {
    fn write(&self, session: &Session, root: &Path) -> Result<PathBuf>;
}

pub struct ClaudeWriter;

impl AgentWriter for ClaudeWriter {
    fn write(&self, session: &Session, root: &Path) -> Result<PathBuf> {
        claude::write_transcript(session, root)
    }
}

/// Resolve a native writer. `None` means the provider is read-only.
pub fn writer_for(provider: AgentProvider) -> Option<Box<dyn AgentWriter>> {
    if provider == AgentProvider::Claude {
        Some(Box::new(ClaudeWriter))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_is_writable_and_codex_is_read_only_for_now() {
        assert!(writer_for(AgentProvider::Claude).is_some());
        assert!(writer_for(AgentProvider::Codex).is_none());
    }
}
