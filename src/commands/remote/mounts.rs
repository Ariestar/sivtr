use anyhow::{bail, Context, Result};
use chrono::{TimeZone, Utc};
use sivtr_core::workspace;

use crate::cli::{RemoteAction, RemoteCommand};
use crate::output;
use crate::remote::ipc;
use crate::remote::protocol::{LocalRequest, LocalResponse};

use crate::remote::launch;

pub fn execute(command: RemoteCommand) -> Result<()> {
    launch::ensure_running()?;
    let workspace_key = current_workspace_key()?;
    match command.action {
        RemoteAction::List => list(&workspace_key),
        RemoteAction::Invite {
            expires,
            share_name,
            refs,
        } => invite(&expires, share_name, &refs),
        RemoteAction::Grants => grants(&workspace_key),
        RemoteAction::Revoke { peer } => revoke(&workspace_key, &peer),
        RemoteAction::Add { alias, invite } => add(&workspace_key, &alias, &invite),
        RemoteAction::Remove { alias } => remove(&workspace_key, &alias),
        RemoteAction::Rename { alias, new_alias } => rename(&workspace_key, &alias, &new_alias),
        RemoteAction::Test { alias } => test(&workspace_key, &alias),
    }
}

fn current_workspace_key() -> Result<String> {
    workspace::resolve_current_workspace()?
        .map(|paths| paths.key)
        .context("Remotes require a git workspace")
}

fn invite(expires: &str, share_name: Option<String>, refs: &[String]) -> Result<()> {
    let valid_for_seconds = super::share::parse_duration(expires)?;
    let selection = resolve_selection(refs)?;
    let (share, root) = super::share::ensure_share(None, share_name, true, selection.as_deref())?;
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
            // Keep stdout clean for copy: the bare invite key is the only line.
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

fn grants(workspace_key: &str) -> Result<()> {
    let share = super::share::find_share_for_workspace(workspace_key)?;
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

fn revoke(workspace_key: &str, peer: &str) -> Result<()> {
    let share = super::share::find_share_for_workspace(workspace_key)?;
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

fn list(workspace_key: &str) -> Result<()> {
    match ipc::call(LocalRequest::RemoteList {
        workspace_key: workspace_key.to_string(),
    })? {
        LocalResponse::Mounts(mounts) => {
            if mounts.is_empty() {
                output::plain("no remotes in this workspace");
            }
            for mount in mounts {
                // Git-style: name → peer / share
                output::detail(
                    mount.alias,
                    format!(
                        "{} / {} ({} / {})",
                        mount.peer_name, mount.share_name, mount.peer_id, mount.share_id
                    ),
                );
            }
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

fn add(workspace_key: &str, alias: &str, invite: &str) -> Result<()> {
    match ipc::call(LocalRequest::RemoteAdd {
        workspace_key: workspace_key.to_string(),
        alias: alias.to_string(),
        invite: invite.to_string(),
    })? {
        LocalResponse::RemoteAdded { mount } => {
            output::success(format!("added remote `{}`", mount.alias));
            output::detail("peer", mount.peer_name);
            output::detail("share", mount.share_name);
            output::hint(format!(
                "try: sivtr s '{}:agent' --latest 5 --refs",
                mount.alias
            ));
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

fn remove(workspace_key: &str, alias: &str) -> Result<()> {
    match ipc::call(LocalRequest::RemoteRemove {
        workspace_key: workspace_key.to_string(),
        alias: alias.to_string(),
    })? {
        LocalResponse::Mount(mount) => {
            output::success(format!("removed remote `{}`", mount.alias));
            output::info("the remote grant remains until the share owner revokes it");
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

fn rename(workspace_key: &str, alias: &str, new_alias: &str) -> Result<()> {
    match ipc::call(LocalRequest::RemoteRename {
        workspace_key: workspace_key.to_string(),
        alias: alias.to_string(),
        new_alias: new_alias.to_string(),
    })? {
        LocalResponse::Mount(mount) => {
            output::success(format!("renamed remote to `{}`", mount.alias));
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

fn test(workspace_key: &str, alias: &str) -> Result<()> {
    match ipc::call(LocalRequest::RemoteTest {
        workspace_key: workspace_key.to_string(),
        alias: alias.to_string(),
    })? {
        LocalResponse::RemoteTested {
            peer_name,
            share_name,
        } => {
            output::success(format!(
                "remote `{alias}` reachable ({peer_name} / {share_name})"
            ));
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}
