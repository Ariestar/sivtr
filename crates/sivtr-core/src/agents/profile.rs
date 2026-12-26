//! Provider registry façade.
//!
//! The reader table lives in [`super::catalog`]; this module exposes the
//! lookup, listing, parsing, and session-id helpers used by archive sync.

use anyhow::Result;
use std::path::{Path, PathBuf};

use super::{
    catalog, codex, goose, opencode, registry, AgentProvider, AgentSession, SessionListing,
};

/// A provider whose current format this build can read.
pub fn is_registered(provider: &AgentProvider) -> bool {
    catalog::reader(provider).is_some()
}

pub fn merges_siblings(provider: &AgentProvider) -> bool {
    registry::merges_siblings(provider)
}

/// Resolve a session id. Codex, Goose, and OpenCode keep a direct lookup;
/// everyone else matches the listing.
pub fn find_session_by_id(provider: &AgentProvider, id: &str) -> Result<Option<PathBuf>> {
    if provider == &AgentProvider::Codex {
        return codex::find_session_by_id(id);
    }
    if provider == &AgentProvider::Goose {
        return goose::find_session_by_id(id);
    }
    if provider == &AgentProvider::OpenCode {
        return opencode::find_session_by_id(id);
    }
    find_listed_id(provider, id)
}

/// The newest workspace session. Codex also honors its current thread id.
pub fn find_current_session(provider: &AgentProvider, cwd: &Path) -> Result<Option<PathBuf>> {
    if provider == &AgentProvider::Codex {
        return codex::find_current_session(cwd);
    }
    Ok(list(provider, Some(cwd))?
        .0
        .into_iter()
        .next()
        .map(|session| session.path))
}

fn find_listed_id(provider: &AgentProvider, id: &str) -> Result<Option<PathBuf>> {
    for session in list(provider, None)?.0 {
        let name_hit = session
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.contains(id));
        if name_hit || session.id.as_deref() == Some(id) {
            return Ok(Some(session.path));
        }
    }
    Ok(None)
}

/// List one provider. An unregistered provider contributes nothing.
pub fn list(provider: &AgentProvider, cwd: Option<&Path>) -> Result<SessionListing> {
    registry::list(provider, cwd)
}

/// Parse one provider transcript with its registered decoder.
pub fn parse(provider: &AgentProvider, path: &Path) -> Result<AgentSession> {
    registry::parse(provider, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_layouts_are_registered() {
        assert!(is_registered(&AgentProvider::Zed));
        assert!(is_registered(&AgentProvider::Aider));
        assert!(!is_registered(&AgentProvider::Amp));
    }
}
