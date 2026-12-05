//! The one provider → source/decoder registry.
//!
//! Native providers keep their own source reader; generic providers use the
//! shared layout discovery. Every provider resolves through [`source`], so
//! callers never branch on native vs generic tables.

use anyhow::Result;
use std::path::Path;

use crate::agents::{
    acp, claude, cmdc, codex, cursor, dsh, gemini, generic, goose, grok, hermes, openclaw,
    opencode, pi, qoder, qwen, t3, zcode, AgentDraft, AgentProvider, AgentSession, SessionListing,
};

pub(crate) type ListFn = fn(AgentProvider, Option<&Path>) -> Result<SessionListing>;
pub(crate) type ParseFn = fn(AgentProvider, &Path) -> Result<AgentDraft>;
pub type DecodeFn = fn(&Path) -> Result<AgentDraft>;
pub type ListSessionsFn = fn(&Path) -> Result<Vec<crate::agents::SessionInfo>>;

/// Bump when a decoder changes how it consumes append-only sources; persisted
/// offsets with another version are ignored.
pub(crate) const DECODER_VERSION: i64 = 1;

pub(crate) struct NativeSource {
    pub(crate) merge_siblings: bool,
    pub(crate) list: ListFn,
    pub(crate) parse: ParseFn,
}

pub(crate) enum ProviderSource {
    Native(NativeSource),
    Generic,
    /// Registered for launching/importing, but this build has no native
    /// transcript reader for it.
    LaunchOnly,
}

/// Resolve every provider to exactly one source descriptor. Providers without
/// a reader resolve to [`ProviderSource::LaunchOnly`] instead of `None`, so the
/// registry remains total and testable.
pub(crate) fn source(provider: AgentProvider) -> ProviderSource {
    let native = match provider {
        AgentProvider::Acp => Some(NativeSource {
            merge_siblings: false,
            list: acp::list_transcripts,
            parse: acp::decode_transcript,
        }),
        AgentProvider::Claude => Some(NativeSource {
            merge_siblings: false,
            list: claude::list_transcripts,
            parse: claude::decode_transcript,
        }),
        AgentProvider::Codex => Some(NativeSource {
            merge_siblings: true,
            list: codex::list_transcripts,
            parse: codex::decode_transcript,
        }),
        AgentProvider::CommandCode => Some(NativeSource {
            merge_siblings: false,
            list: cmdc::list_transcripts,
            parse: cmdc::decode_transcript,
        }),
        AgentProvider::Cursor => Some(NativeSource {
            merge_siblings: false,
            list: cursor::list_transcripts,
            parse: cursor::decode_transcript,
        }),
        AgentProvider::Dsh => Some(NativeSource {
            merge_siblings: false,
            list: dsh::list_transcripts,
            parse: dsh::decode_transcript,
        }),
        AgentProvider::Gemini => Some(NativeSource {
            merge_siblings: false,
            list: gemini::list_transcripts,
            parse: gemini::decode_transcript,
        }),
        AgentProvider::Goose => Some(NativeSource {
            merge_siblings: false,
            list: goose::list_transcripts,
            parse: goose::decode_transcript,
        }),
        AgentProvider::Grok => Some(NativeSource {
            merge_siblings: false,
            list: grok::list_transcripts,
            parse: grok::decode_transcript,
        }),
        AgentProvider::Hermes => Some(NativeSource {
            merge_siblings: false,
            list: hermes::list_transcripts,
            parse: hermes::decode_transcript,
        }),
        AgentProvider::OpenClaw => Some(NativeSource {
            merge_siblings: false,
            list: openclaw::list_transcripts,
            parse: openclaw::decode_transcript,
        }),
        AgentProvider::OpenCode => Some(NativeSource {
            merge_siblings: false,
            list: opencode::list_transcripts,
            parse: opencode::decode_transcript,
        }),
        AgentProvider::Pi => Some(NativeSource {
            merge_siblings: false,
            list: pi::list_transcripts,
            parse: pi::decode_transcript,
        }),
        AgentProvider::Qoder => Some(NativeSource {
            merge_siblings: false,
            list: qoder::list_transcripts,
            parse: qoder::decode_transcript,
        }),
        AgentProvider::QoderCn => Some(NativeSource {
            merge_siblings: false,
            list: qoder::list_cn_outcome,
            parse: qoder::decode_transcript,
        }),
        AgentProvider::Qwen => Some(NativeSource {
            merge_siblings: false,
            list: qwen::list_transcripts,
            parse: qwen::decode_transcript,
        }),
        AgentProvider::T3Code => Some(NativeSource {
            merge_siblings: false,
            list: t3::list_transcripts,
            parse: t3::decode_transcript,
        }),
        AgentProvider::Zcode => Some(NativeSource {
            merge_siblings: false,
            list: zcode::list_transcripts,
            parse: zcode::decode_transcript,
        }),
        _ => None,
    };
    native
        .map(ProviderSource::Native)
        .or_else(|| generic::profile_for(provider).map(|_| ProviderSource::Generic))
        .unwrap_or(ProviderSource::LaunchOnly)
}

pub(crate) fn list(provider: AgentProvider, cwd: Option<&Path>) -> Result<SessionListing> {
    match source(provider) {
        ProviderSource::Native(source) => (source.list)(provider, cwd),
        ProviderSource::Generic => generic::list_provider(provider, cwd),
        ProviderSource::LaunchOnly => Ok((Vec::new(), Vec::new())),
    }
}

pub(crate) fn parse(provider: AgentProvider, path: &Path) -> Result<AgentSession> {
    let parsed = match source(provider) {
        ProviderSource::Native(source) => (source.parse)(provider, path)?,
        ProviderSource::Generic => generic::parse_provider(provider, path)?,
        ProviderSource::LaunchOnly => {
            anyhow::bail!("{} has no registered decoder", provider.command_name())
        }
    };
    Ok(assemble(parsed))
}

/// Every decoder emits events; this is the one place that turns them into an
/// `AgentSession` with final block ordering.
pub(crate) fn assemble(draft: AgentDraft) -> AgentSession {
    draft.assemble()
}

#[cfg(test)]
pub(crate) fn assemble_for_test(draft: AgentDraft) -> AgentSession {
    assemble(draft)
}

pub(crate) fn merges_siblings(provider: AgentProvider) -> bool {
    matches!(
        source(provider),
        ProviderSource::Native(NativeSource {
            merge_siblings: true,
            ..
        })
    )
}

#[cfg(test)]
mod tests {
    use super::{source, ProviderSource};
    use crate::agents::generic;
    use crate::agents::AgentProvider;
    use std::collections::HashSet;

    #[test]
    fn every_provider_has_exactly_one_source() {
        let mut seen = HashSet::new();
        for spec in AgentProvider::all() {
            let provider = spec.provider;
            let source = source(provider);
            assert!(seen.insert(provider), "duplicate source for {provider:?}");
            match source {
                ProviderSource::Native(_) => {
                    assert!(
                        !generic::is_supported(provider),
                        "{provider:?} is both native and generic"
                    );
                }
                ProviderSource::Generic => {
                    assert!(generic::is_supported(provider));
                }
                ProviderSource::LaunchOnly => {
                    assert!(!generic::is_supported(provider));
                    assert!(!crate::agents::profile::is_registered(provider));
                }
            }
        }
        assert_eq!(seen.len(), AgentProvider::all().len());
    }

    #[test]
    fn generic_layouts_still_resolve_through_the_registry() {
        for provider in [
            AgentProvider::Zed,
            AgentProvider::Aider,
            AgentProvider::Windsurf,
        ] {
            assert!(
                !matches!(source(provider), ProviderSource::LaunchOnly),
                "{provider:?} did not resolve"
            );
        }
    }
}
