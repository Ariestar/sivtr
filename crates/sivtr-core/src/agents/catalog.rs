//! The one declarative provider catalog.
//!
//! Every provider that can read sessions has exactly one [`ProviderReader`]
//! here: how to discover its transcripts ([`Listing`]) and how to decode one
//! ([`DecodeFn`]). Providers without an entry are launch-only. Callers resolve
//! through [`reader`], so no code branches on native vs. declared formats.

use anyhow::Result;
use std::path::Path;

use super::{
    acp, claude, cmdc, codex, cursor, dsh, gemini, generic, goose, grok, hermes, openclaw,
    opencode, pi, qoder, qwen, t3, zcode, AgentDraft, AgentProvider, SessionInfo, SessionListing,
};

pub(crate) type ListFn = fn(Option<&Path>) -> Result<SessionListing>;
pub(crate) type DecodeFn = fn(&Path) -> Result<AgentDraft>;
pub(crate) type ListSessionsFn = fn(&Path) -> Result<Vec<SessionInfo>>;

/// How one provider finds its sessions.
pub(crate) enum Listing {
    /// A declared transcript layout handled by the generic discovery engine.
    Generic,
    /// A format-specific reader (SQLite store, protocol stream, custom tree).
    Custom(ListFn),
}

pub(crate) struct ProviderReader {
    pub provider: AgentProvider,
    /// One physical stop may hold sibling runs that form one session.
    pub merge_siblings: bool,
    pub listing: Listing,
    pub decode: DecodeFn,
}

const fn entry(provider: AgentProvider, listing: Listing, decode: DecodeFn) -> ProviderReader {
    ProviderReader {
        provider,
        merge_siblings: false,
        listing,
        decode,
    }
}

static READERS: &[ProviderReader] = &[
    entry(
        AgentProvider::Acp,
        Listing::Custom(acp::list),
        acp::decode_transcript,
    ),
    entry(
        AgentProvider::Claude,
        Listing::Custom(claude::list),
        claude::decode_transcript,
    ),
    ProviderReader {
        provider: AgentProvider::Codex,
        merge_siblings: true,
        listing: Listing::Custom(codex::list),
        decode: codex::decode_transcript,
    },
    entry(
        AgentProvider::CommandCode,
        Listing::Custom(cmdc::list),
        cmdc::decode_transcript,
    ),
    entry(
        AgentProvider::Cursor,
        Listing::Custom(cursor::list),
        cursor::decode_transcript,
    ),
    entry(
        AgentProvider::Dsh,
        Listing::Custom(dsh::list),
        dsh::decode_transcript,
    ),
    entry(
        AgentProvider::Gemini,
        Listing::Custom(gemini::list),
        gemini::decode_transcript,
    ),
    entry(
        AgentProvider::Goose,
        Listing::Custom(goose::list),
        goose::decode_transcript,
    ),
    entry(
        AgentProvider::Grok,
        Listing::Custom(grok::list),
        grok::decode_transcript,
    ),
    entry(
        AgentProvider::Hermes,
        Listing::Custom(hermes::list),
        hermes::decode_transcript,
    ),
    entry(
        AgentProvider::OpenClaw,
        Listing::Custom(openclaw::list),
        openclaw::decode_transcript,
    ),
    entry(
        AgentProvider::OpenCode,
        Listing::Custom(opencode::list),
        opencode::decode_transcript,
    ),
    entry(
        AgentProvider::Pi,
        Listing::Custom(pi::list),
        pi::decode_transcript,
    ),
    entry(
        AgentProvider::Qoder,
        Listing::Custom(qoder::list),
        qoder::decode_transcript,
    ),
    entry(
        AgentProvider::QoderCn,
        Listing::Custom(qoder::list_cn_outcome),
        qoder::decode_transcript,
    ),
    entry(
        AgentProvider::Qwen,
        Listing::Custom(qwen::list),
        qwen::decode_transcript,
    ),
    entry(
        AgentProvider::T3Code,
        Listing::Custom(t3::list),
        t3::decode_transcript,
    ),
    entry(
        AgentProvider::Zcode,
        Listing::Custom(zcode::list),
        zcode::decode_transcript,
    ),
    entry(AgentProvider::Aider, Listing::Generic, generic::parse_aider),
    entry(AgentProvider::Kimi, Listing::Generic, generic::parse_kimi),
    entry(
        AgentProvider::KimiWork,
        Listing::Generic,
        generic::parse_kimi,
    ),
    entry(AgentProvider::Kiro, Listing::Generic, generic::parse_kiro),
    entry(
        AgentProvider::OpenHands,
        Listing::Generic,
        generic::parse_openhands,
    ),
    entry(
        AgentProvider::Poolside,
        Listing::Generic,
        generic::parse_poolside,
    ),
    entry(
        AgentProvider::RooCode,
        Listing::Generic,
        generic::parse_roocode,
    ),
    entry(
        AgentProvider::Trae,
        Listing::Generic,
        generic::parse_vscode_session,
    ),
    entry(
        AgentProvider::TraeX,
        Listing::Generic,
        generic::parse_codex_rollout,
    ),
    entry(
        AgentProvider::VSCodeCopilot,
        Listing::Generic,
        generic::parse_vscode_session,
    ),
    entry(
        AgentProvider::Windsurf,
        Listing::Generic,
        generic::parse_windsurf,
    ),
    entry(AgentProvider::Zed, Listing::Generic, generic::parse_zed),
];

/// The reader for one provider, or `None` when this build only launches it.
pub(crate) fn reader(provider: &AgentProvider) -> Option<&'static ProviderReader> {
    READERS.iter().find(|reader| reader.provider == *provider)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_provider_has_at_most_one_reader() {
        let mut seen = HashSet::new();
        for reader in READERS {
            assert!(
                seen.insert(reader.provider.clone()),
                "duplicate reader for {:?}",
                reader.provider
            );
            assert_eq!(
                reader.provider,
                AgentProvider::from_command_name(reader.provider.command_name())
                    .expect("provider command name resolves")
            );
        }
        assert_eq!(
            seen.len(),
            READERS.len(),
            "catalog must not repeat a provider"
        );
    }

    #[test]
    fn only_codex_merges_sibling_sources() {
        for reader in READERS {
            assert_eq!(
                reader.merge_siblings,
                reader.provider == AgentProvider::Codex,
                "{:?}",
                reader.provider
            );
        }
    }

    #[test]
    fn generic_rows_and_declared_profiles_agree() {
        let declared: HashSet<_> = generic::declared_profiles().collect();
        let rows: HashSet<_> = READERS
            .iter()
            .filter(|reader| matches!(reader.listing, Listing::Generic))
            .map(|reader| reader.provider.clone())
            .collect();
        assert_eq!(
            declared, rows,
            "every declared generic layout needs exactly one catalog row"
        );
    }

    #[test]
    fn web_export_providers_stay_launch_only() {
        for provider in [
            AgentProvider::ClaudeAi,
            AgentProvider::ChatGpt,
            AgentProvider::GeminiApps,
        ] {
            assert!(reader(&provider).is_none(), "{provider:?}");
        }
    }
}
