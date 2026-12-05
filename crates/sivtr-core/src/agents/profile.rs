//! Provider registry façade.
//!
//! The descriptor table lives in [`super::registry`]; this module exposes the
//! lookup, listing, parsing, and session-id helpers used by archive sync.

use anyhow::Result;
use std::path::{Path, PathBuf};

use super::{codex, goose, opencode, registry, AgentProvider, AgentSession, SessionListing};

/// A provider whose current format this build can read.
pub fn is_registered(provider: AgentProvider) -> bool {
    matches!(
        registry::source(provider),
        registry::ProviderSource::Native(_) | registry::ProviderSource::Generic
    )
}

pub fn merges_siblings(provider: AgentProvider) -> bool {
    registry::merges_siblings(provider)
}

/// Resolve a session id. Codex, Goose, and OpenCode keep a direct lookup;
/// everyone else matches the listing.
pub fn find_session_by_id(provider: AgentProvider, id: &str) -> Result<Option<PathBuf>> {
    match provider {
        AgentProvider::Codex => codex::find_session_by_id(id),
        AgentProvider::Goose => goose::find_session_by_id(id),
        AgentProvider::OpenCode => opencode::find_session_by_id(id),
        _ => find_listed_id(provider, id),
    }
}

/// The newest workspace session. Codex also honors its current thread id.
pub fn find_current_session(provider: AgentProvider, cwd: &Path) -> Result<Option<PathBuf>> {
    if provider == AgentProvider::Codex {
        return codex::find_current_session(cwd);
    }
    Ok(list(provider, Some(cwd))?
        .0
        .into_iter()
        .next()
        .map(|session| session.path))
}

fn find_listed_id(provider: AgentProvider, id: &str) -> Result<Option<PathBuf>> {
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
pub fn list(provider: AgentProvider, cwd: Option<&Path>) -> Result<SessionListing> {
    registry::list(provider, cwd)
}

/// Parse one provider transcript with its registered decoder.
pub fn parse(provider: AgentProvider, path: &Path) -> Result<AgentSession> {
    registry::parse(provider, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::generic;

    #[test]
    fn generic_layouts_are_registered() {
        assert!(is_registered(AgentProvider::Zed));
        assert!(is_registered(AgentProvider::Aider));
        assert!(generic::is_supported(AgentProvider::Zed));
    }

    #[test]
    fn every_registered_provider_resolves_once() {
        for spec in AgentProvider::all() {
            let provider = spec.provider;
            let registered = matches!(
                registry::source(provider),
                registry::ProviderSource::Native(_) | registry::ProviderSource::Generic
            );
            assert_eq!(registered, is_registered(provider), "{provider:?}");
        }
    }
}
