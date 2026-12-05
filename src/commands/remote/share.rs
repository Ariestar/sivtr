//! Workspace share helpers used by `sivtr group`.
//!
//! The daemon owns share state; these helpers only resolve or create the
//! local share that represents one workspace's contribution to a group.
//! `sivtr share` itself is the cloud/hosted share surface.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use sivtr_core::workspace::{self, WorkspaceMetadata};

use crate::remote::ipc;
use crate::remote::protocol::{LocalRequest, LocalResponse, ShareInfo};

#[derive(Clone)]
pub(crate) struct WorkspaceChoice {
    pub(crate) key: String,
    pub(crate) root: String,
    pub(crate) name: String,
    pub(crate) current: bool,
}

impl WorkspaceChoice {
    pub(crate) fn label(&self) -> String {
        let marker = if self.current { " [current]" } else { "" };
        format!("{}  {}{marker}", self.name, self.root)
    }
}

/// Enumerate registered workspaces, current first then by recency. Used by
/// `sivtr group join` to build the contribution picker.
pub(crate) fn list_workspace_choices() -> Result<Vec<WorkspaceChoice>> {
    let current = workspace::resolve_current_workspace()?;
    // Ensure the current repo is registered so it appears in the list.
    if let Some(ref paths) = current {
        let _ = workspace::ensure_workspace_for_dir(&paths.root)?;
    }

    let mut metas = workspace::list_workspaces()?;
    if let Some(ref paths) = current {
        if !metas.iter().any(|meta| meta.key == paths.key) {
            metas.insert(
                0,
                WorkspaceMetadata {
                    key: paths.key.clone(),
                    root: paths.root.display().to_string(),
                    alias: None,
                    created_at: String::new(),
                    last_seen_at: String::new(),
                },
            );
        }
    }
    if metas.is_empty() {
        bail!("no workspaces recorded yet; run inside a git repo first");
    }

    // Current first, then recent.
    let current_key = current.as_ref().map(|paths| paths.key.as_str());
    metas.sort_by(|a, b| {
        let a_cur = Some(a.key.as_str()) == current_key;
        let b_cur = Some(b.key.as_str()) == current_key;
        b_cur
            .cmp(&a_cur)
            .then_with(|| b.last_seen_at.cmp(&a.last_seen_at))
    });

    Ok(metas
        .into_iter()
        .map(|meta| {
            let current = Some(meta.key.as_str()) == current_key;
            WorkspaceChoice {
                name: workspace::workspace_alias(&meta),
                key: meta.key,
                root: meta.root,
                current,
            }
        })
        .collect())
}

/// Resolve or create the share for a workspace: reuse an existing enabled
/// share, re-enable a disabled one, or add a new one. Silent (no output);
/// shared by `sivtr group create` and `sivtr group join`.
pub(crate) fn ensure_share(
    path: Option<PathBuf>,
    share_name: Option<String>,
    redact: bool,
) -> Result<(ShareInfo, PathBuf)> {
    let path = match path {
        Some(path) => path,
        None => std::env::current_dir().context("Failed to resolve current directory")?,
    };
    let paths = workspace::ensure_workspace_for_dir(&path)?
        .with_context(|| format!("{} is not inside a git workspace", path.display()))?;
    let name = share_name.unwrap_or_else(|| default_share_name(&paths.root));
    let share = match find_share_for_workspace(&paths.key) {
        Ok(existing) => {
            anyhow::ensure!(
                existing.redact == redact,
                "workspace is already shared as `{}` with redaction {}; remove the share before changing redaction",
                existing.name,
                if existing.redact { "enabled" } else { "disabled" }
            );
            if existing.enabled {
                existing
            } else {
                // Re-enable a disabled share: a contributed workspace must be
                // queryable, or members' `authorize` would deny every read.
                match ipc::call(LocalRequest::ShareSetEnabled {
                    share: existing.id,
                    enabled: true,
                })? {
                    LocalResponse::Share(share) => share,
                    response => bail!("Unexpected daemon response: {response:?}"),
                }
            }
        }
        Err(_) => match ipc::call(LocalRequest::ShareAdd {
            workspace_key: paths.key,
            root: paths.root.display().to_string(),
            name,
            redact,
        })? {
            LocalResponse::Share(share) => share,
            response => bail!("Unexpected daemon response: {response:?}"),
        },
    };
    Ok((share, paths.root))
}

/// Find the share for a workspace, if any. Shared with group join.
pub(crate) fn find_share_for_workspace(workspace_key: &str) -> Result<ShareInfo> {
    match ipc::call(LocalRequest::ShareList)? {
        LocalResponse::Shares(shares) => shares
            .into_iter()
            .find(|share| share.workspace_key == workspace_key)
            .context("current workspace is not shared"),
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

pub(crate) fn default_share_name(root: &Path) -> String {
    root.file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("workspace")
        .to_string()
}

/// Parse an invitation lifetime such as `10m`, `2h`, or `1d`.
pub(crate) fn parse_duration(value: &str) -> Result<i64> {
    let split = value
        .find(|character: char| !character.is_ascii_digit())
        .context("Duration must include a unit, such as 10m, 2h, or 1d")?;
    let amount: i64 = value[..split].parse().context("Invalid duration amount")?;
    let multiplier = match &value[split..] {
        "s" => 1,
        "m" => 60,
        "h" => 60 * 60,
        "d" => 24 * 60 * 60,
        _ => bail!("Unsupported duration unit; use s, m, h, or d"),
    };
    amount
        .checked_mul(multiplier)
        .filter(|seconds| *seconds > 0)
        .context("Invitation duration must be positive")
}

#[cfg(test)]
mod tests {
    use super::parse_duration;

    #[test]
    fn parses_invite_duration() {
        assert_eq!(parse_duration("10m").unwrap(), 600);
        assert_eq!(parse_duration("2h").unwrap(), 7200);
        assert_eq!(parse_duration("1d").unwrap(), 86400);
        assert!(parse_duration("10").is_err());
    }
}
