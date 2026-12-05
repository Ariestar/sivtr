//! The one provider → source/decoder registry.
//!
//! Native providers keep their own source reader; generic providers use the
//! shared layout discovery. Every provider resolves through [`source`], so
//! callers never branch on native vs generic tables.

use anyhow::Result;
use std::path::Path;

use crate::agents::{
    acp, claude, cmdc, codex, cursor, dsh, gemini, generic, goose, grok, hermes, openclaw,
    opencode, pi, qoder, qwen, t3, zcode, AgentProvider, AgentSession, SessionListing,
};

pub(crate) type ListFn = fn(AgentProvider, Option<&Path>) -> Result<SessionListing>;
pub(crate) type ParseFn = fn(AgentProvider, &Path) -> Result<AgentSession>;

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
    Generic(&'static generic::GenericProfile),
}

/// Resolve every registered provider to exactly one source. `None` means this
/// build cannot read that provider.
pub(crate) fn source(provider: AgentProvider) -> Option<ProviderSource> {
    let native = match provider {
        AgentProvider::Acp => Some(NativeSource {
            merge_siblings: false,
            list: acp::list_transcripts,
            parse: acp::parse_transcript,
        }),
        AgentProvider::Claude => Some(NativeSource {
            merge_siblings: false,
            list: claude::list_transcripts,
            parse: claude::parse_transcript,
        }),
        AgentProvider::Codex => Some(NativeSource {
            merge_siblings: true,
            list: codex::list_transcripts,
            parse: codex::parse_transcript,
        }),
        AgentProvider::CommandCode => Some(NativeSource {
            merge_siblings: false,
            list: cmdc::list_transcripts,
            parse: cmdc::parse_transcript,
        }),
        AgentProvider::Cursor => Some(NativeSource {
            merge_siblings: false,
            list: cursor::list_transcripts,
            parse: cursor::parse_transcript,
        }),
        AgentProvider::Dsh => Some(NativeSource {
            merge_siblings: false,
            list: dsh::list_transcripts,
            parse: dsh::parse_transcript,
        }),
        AgentProvider::Gemini => Some(NativeSource {
            merge_siblings: false,
            list: gemini::list_transcripts,
            parse: gemini::parse_transcript,
        }),
        AgentProvider::Goose => Some(NativeSource {
            merge_siblings: false,
            list: goose::list_transcripts,
            parse: goose::parse_transcript,
        }),
        AgentProvider::Grok => Some(NativeSource {
            merge_siblings: false,
            list: grok::list_transcripts,
            parse: grok::parse_transcript,
        }),
        AgentProvider::Hermes => Some(NativeSource {
            merge_siblings: false,
            list: hermes::list_transcripts,
            parse: hermes::parse_transcript,
        }),
        AgentProvider::OpenClaw => Some(NativeSource {
            merge_siblings: false,
            list: openclaw::list_transcripts,
            parse: openclaw::parse_transcript,
        }),
        AgentProvider::OpenCode => Some(NativeSource {
            merge_siblings: false,
            list: opencode::list_transcripts,
            parse: opencode::parse_transcript,
        }),
        AgentProvider::Pi => Some(NativeSource {
            merge_siblings: false,
            list: pi::list_transcripts,
            parse: pi::parse_transcript,
        }),
        AgentProvider::Qoder => Some(NativeSource {
            merge_siblings: false,
            list: qoder::list_transcripts,
            parse: qoder::parse_transcript,
        }),
        AgentProvider::QoderCn => Some(NativeSource {
            merge_siblings: false,
            list: qoder::list_cn_outcome,
            parse: qoder::parse_transcript,
        }),
        AgentProvider::Qwen => Some(NativeSource {
            merge_siblings: false,
            list: qwen::list_transcripts,
            parse: qwen::parse_transcript,
        }),
        AgentProvider::T3Code => Some(NativeSource {
            merge_siblings: false,
            list: t3::list_transcripts,
            parse: t3::parse_transcript,
        }),
        AgentProvider::Zcode => Some(NativeSource {
            merge_siblings: false,
            list: zcode::list_transcripts,
            parse: zcode::parse_transcript,
        }),
        _ => None,
    };
    native
        .map(ProviderSource::Native)
        .or_else(|| generic::profile_for(provider).map(ProviderSource::Generic))
}

pub(crate) fn list(provider: AgentProvider, cwd: Option<&Path>) -> Result<SessionListing> {
    match source(provider) {
        Some(ProviderSource::Native(source)) => (source.list)(provider, cwd),
        Some(ProviderSource::Generic(_)) => generic::list_provider(provider, cwd),
        None => Ok((Vec::new(), Vec::new())),
    }
}

pub(crate) fn parse(provider: AgentProvider, path: &Path) -> Result<AgentSession> {
    let parsed = match source(provider) {
        Some(ProviderSource::Native(source)) => (source.parse)(provider, path)?,
        Some(ProviderSource::Generic(_)) => generic::parse_provider(provider, path)?,
        None => anyhow::bail!("{} has no registered decoder", provider.command_name()),
    };
    Ok(through_assembler(parsed))
}

/// Every provider output goes through the shared assembler. Native readers
/// still materialize blocks internally; routing them through `NormalizedEvent`
/// keeps final ordering/merging in one place while they are ported.
fn through_assembler(session: AgentSession) -> AgentSession {
    use crate::agents::assemble::AgentAssembler;
    use crate::agents::events::NormalizedEvent;

    let mut assembler = AgentAssembler::new(session.path.clone());
    assembler.apply(NormalizedEvent::SessionMeta {
        id: session.id.clone(),
        title: session.title.clone(),
        cwd: session.cwd.clone(),
    });
    for block in session.blocks {
        assembler.apply(NormalizedEvent::Block(block));
    }
    assembler.finish()
}

pub(crate) fn merges_siblings(provider: AgentProvider) -> bool {
    matches!(
        source(provider),
        Some(ProviderSource::Native(NativeSource {
            merge_siblings: true,
            ..
        }))
    )
}

#[cfg(test)]
mod tests {
    use super::{source, ProviderSource};
    use crate::agents::generic;
    use crate::agents::AgentProvider;
    use std::collections::HashSet;

    #[test]
    fn every_registered_provider_has_exactly_one_source() {
        let mut seen = HashSet::new();
        for spec in AgentProvider::all() {
            let provider = spec.provider;
            let Some(source) = source(provider) else {
                continue;
            };
            assert!(seen.insert(provider), "duplicate source for {provider:?}");
            match source {
                ProviderSource::Native(_) => {
                    assert!(
                        !generic::is_supported(provider),
                        "{provider:?} is both native and generic"
                    );
                }
                ProviderSource::Generic(_) => {
                    assert!(generic::is_supported(provider));
                }
            }
        }
        assert_eq!(
            seen.len(),
            AgentProvider::all()
                .iter()
                .filter(|spec| source(spec.provider).is_some())
                .count()
        );
    }

    #[test]
    fn generic_layouts_still_resolve_through_the_registry() {
        for provider in [
            AgentProvider::Zed,
            AgentProvider::Aider,
            AgentProvider::Windsurf,
        ] {
            assert!(source(provider).is_some(), "{provider:?} did not resolve");
        }
    }
}
