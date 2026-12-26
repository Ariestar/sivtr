//! Provider → reader resolution.
//!
//! The catalog in [`super::catalog`] is the single source of truth; this
//! module only dispatches a provider to its reader and assembles the decoded
//! draft. Callers never branch on native vs. declared formats.

use anyhow::Result;
use std::path::Path;

use super::{
    catalog::{self, Listing},
    generic, AgentProvider, AgentSession,
};

/// Bump when a decoder changes how it consumes append-only sources; persisted
/// offsets with another version are ignored.
pub(crate) const DECODER_VERSION: i64 = 1;

pub(crate) fn list(
    provider: &AgentProvider,
    cwd: Option<&Path>,
) -> Result<crate::agents::SessionListing> {
    let Some(reader) = catalog::reader(provider) else {
        return Ok((Vec::new(), Vec::new()));
    };
    match reader.listing {
        Listing::Generic => generic::list_provider(provider, cwd),
        Listing::Custom(list) => list(cwd),
    }
}

pub(crate) fn parse(provider: &AgentProvider, path: &Path) -> Result<AgentSession> {
    let reader = catalog::reader(provider)
        .ok_or_else(|| anyhow::anyhow!("{} has no registered decoder", provider.command_name()))?;
    Ok(assemble((reader.decode)(path)?))
}

/// Every decoder emits events; this is the one place that turns them into an
/// `AgentSession` with final block ordering.
pub(crate) fn assemble(draft: super::AgentDraft) -> AgentSession {
    draft.assemble()
}

#[cfg(test)]
pub(crate) fn assemble_for_test(draft: super::AgentDraft) -> AgentSession {
    assemble(draft)
}

pub(crate) fn merges_siblings(provider: &AgentProvider) -> bool {
    catalog::reader(provider).is_some_and(|reader| reader.merge_siblings)
}

#[cfg(test)]
mod tests {
    use super::{catalog, list, parse};
    use crate::agents::AgentProvider;

    #[test]
    fn launch_only_providers_list_empty_and_fail_to_parse() {
        for provider in [AgentProvider::Amp, AgentProvider::ClaudeAi] {
            assert!(list(&provider, None)
                .expect("list launch-only")
                .0
                .is_empty());
            assert!(parse(&provider, std::path::Path::new("missing")).is_err());
        }
    }

    #[test]
    fn generic_layouts_still_resolve_through_the_registry() {
        for provider in [
            AgentProvider::Zed,
            AgentProvider::Aider,
            AgentProvider::Windsurf,
        ] {
            assert!(catalog::reader(&provider).is_some(), "{provider:?}");
        }
    }
}
