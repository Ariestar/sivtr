//! Workspace share helpers used by `sivtr group`.
//!
//! The daemon owns share state; these helpers only resolve or create the
//! local share that represents one workspace's contribution to a group.
//! `sivtr share` itself is the cloud/hosted share surface.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::{TimeZone, Utc};
use sivtr_core::workspace::{self, WorkspaceMetadata};

use crate::output;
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
    selection: Option<&str>,
) -> Result<(ShareInfo, PathBuf)> {
    let path = match path {
        Some(path) => path,
        None => std::env::current_dir().context("Failed to resolve current directory")?,
    };
    let paths = workspace::ensure_workspace_for_dir(&path)?
        .with_context(|| format!("{} is not inside a git workspace", path.display()))?;
    let name = share_name.unwrap_or_else(|| default_share_name(&paths.root));
    if let Some(selection) = selection {
        validate_selection_root(&paths.root, selection)?;
    }
    let share = match find_share_for_workspace(&paths.key) {
        Ok(existing) => {
            anyhow::ensure!(
                existing.redact == redact,
                "workspace is already shared as `{}` with redaction {}; remove the share before changing redaction",
                existing.name,
                if existing.redact { "enabled" } else { "disabled" }
            );
            anyhow::ensure!(
                existing.selection.as_deref() == selection,
                "workspace is already shared as `{}` with a different selection; remove the share before changing it",
                existing.name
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
            selection: selection.map(str::to_string),
        })? {
            LocalResponse::Share(share) => share,
            response => bail!("Unexpected daemon response: {response:?}"),
        },
    };
    Ok((share, paths.root))
}

fn validate_selection_root(root: &Path, selection: &str) -> Result<()> {
    let anchors: Vec<sivtr_core::record::WorkRef> =
        serde_json::from_str(selection).context("Invalid peer share selection")?;
    let conn = sivtr_core::archive::open()?;
    let selected = sivtr_core::cloud::ShareSelection::from_anchors(&conn, &anchors)?;
    let root_text = root
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    for session in selected.sessions {
        let Some(cwd) = session.row.cwd.as_deref() else {
            continue;
        };
        let cwd_text = cwd.replace('\\', "/").to_ascii_lowercase();
        anyhow::ensure!(
            cwd_text == root_text || cwd_text.starts_with(&format!("{root_text}/")),
            "selected session {}/{} is outside the share root {}; run the share from that workspace or choose refs from it",
            session.row.provider,
            session.row.session_id,
            root.display()
        );
    }
    Ok(())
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
    sivtr_core::share::parse_duration_secs(value).context("Invitation duration must be positive")
}

fn current_workspace_key() -> Result<String> {
    workspace::resolve_current_workspace()?
        .map(|paths| paths.key)
        .context("Peer shares require a git workspace")
}

/// Create/reuse the current workspace share and print a single-use invite.
pub(crate) fn invite_peer(
    expires: &str,
    share_name: Option<String>,
    refs: &[String],
) -> Result<()> {
    let valid_for_seconds = parse_duration(expires)?;
    let selection = resolve_selection(refs)?;
    let (share, root) = ensure_share(None, share_name, true, selection.as_deref())?;
    match ipc::call(LocalRequest::ShareInvite {
        share: share.id,
        valid_for_seconds,
    })? {
        LocalResponse::Invitation {
            share_name,
            ticket,
            expires_at,
        } => {
            let expires_at = Utc
                .timestamp_opt(expires_at, 0)
                .single()
                .context("Invalid invitation expiration")?;
            output::info(format!(
                "invite for `{share_name}` at {} (expires {})",
                root.display(),
                expires_at.to_rfc3339()
            ));
            println!("{ticket}");
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

/// List grants on the current workspace's peer share.
pub(crate) fn grants_peer() -> Result<()> {
    let workspace_key = current_workspace_key()?;
    let share = find_share_for_workspace(&workspace_key)?;
    match ipc::call(LocalRequest::ShareGrants { share: share.id })? {
        LocalResponse::Grants(grants) => {
            if grants.is_empty() {
                output::plain(format!("no grants on `{}`", share.name));
            }
            for grant in grants {
                output::detail(
                    grant.peer_name,
                    format!(
                        "{} on `{}` since {} ({})",
                        grant.permission, grant.share_name, grant.created_at, grant.peer_id
                    ),
                );
            }
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

/// Revoke one peer's grant on the current workspace's peer share.
pub(crate) fn revoke_peer(peer: &str) -> Result<()> {
    let workspace_key = current_workspace_key()?;
    let share = find_share_for_workspace(&workspace_key)?;
    match ipc::call(LocalRequest::ShareRevoke {
        share: share.id,
        peer: peer.to_string(),
    })? {
        LocalResponse::Grant(grant) => {
            output::success(format!(
                "revoked `{}` from `{}`",
                grant.peer_name, grant.share_name
            ));
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

fn resolve_selection(refs: &[String]) -> Result<Option<String>> {
    if refs.is_empty() {
        return Ok(None);
    }
    let mut anchors = Vec::new();
    for reference in refs {
        if reference.starts_with('@') {
            let set = crate::app::workset::load_reference(reference)?;
            anchors.extend(set.anchors().iter().cloned());
        } else {
            anchors.push(
                reference
                    .parse()
                    .with_context(|| format!("invalid WorkRef `{reference}`"))?,
            );
        }
    }
    let anchors = crate::app::workset::unique_anchors(anchors);
    Ok(Some(serde_json::to_string(
        &anchors.iter().map(ToString::to_string).collect::<Vec<_>>(),
    )?))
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
