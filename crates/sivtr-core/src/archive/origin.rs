//! How one archived session came to exist.
//!
//! This is typed in the archive (`sessions.origin`); source paths are not
//! parsed to recover it. Cleanup policy keys off the origin, so a fork or an
//! imported session survives losing a source file that never existed for it.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

/// Where a session row came from.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOrigin {
    /// Imported from a provider's own session file.
    #[default]
    Native,
    /// Recorded by the terminal capture proxy; has no re-importable source.
    Capture,
    /// Created by forking an archived session at an event boundary.
    ArchiveFork,
    /// Created by replaying a session into a new agent session (MCP import).
    Import,
}

impl SessionOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Capture => "capture",
            Self::ArchiveFork => "archive_fork",
            Self::Import => "import",
        }
    }

    /// Parse a stored origin value.
    ///
    /// # Errors
    ///
    /// Returns an error for a value this build does not model.
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "native" => Ok(Self::Native),
            "capture" => Ok(Self::Capture),
            "archive_fork" => Ok(Self::ArchiveFork),
            "import" => Ok(Self::Import),
            other => bail!("unknown session origin `{other}`"),
        }
    }

    /// True when the row is re-derivable from a source file.
    pub fn is_native(self) -> bool {
        matches!(self, Self::Native)
    }
}
