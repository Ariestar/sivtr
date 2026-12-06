use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
pub struct ServeCommand {
    #[command(subcommand)]
    pub action: ServeAction,
}

#[derive(Subcommand, Debug)]
pub enum ServeAction {
    /// Start the daemon in the background
    Start,
    /// Stop the running daemon cleanly
    Stop,
    /// Restart the daemon
    Restart,
    /// Start the daemon automatically at login
    Enable,
    /// Stop starting the daemon at login
    Disable,
    /// Show daemon identity and runtime state
    Status,
    /// Print the daemon log path
    Logs,
    /// Run the daemon in the foreground
    Foreground,
}

#[derive(Parser, Debug)]
pub struct PeerCommand {
    #[command(subcommand)]
    pub action: PeerAction,
}

#[derive(Subcommand, Debug)]
pub enum PeerAction {
    /// List known peer identities
    List,
    /// Forget a peer and remove all local mounts and grants involving it
    Forget { peer: String },
}

#[derive(Parser, Debug)]
pub struct RemoteCommand {
    #[command(subcommand)]
    pub action: RemoteAction,
}

#[derive(Subcommand, Debug)]
pub enum RemoteAction {
    /// List remotes in the current workspace (like `git remote -v`)
    List,
    /// Create or reuse this workspace's peer share and print a single-use invite
    Invite {
        /// Invitation lifetime, such as 10m, 2h, or 1d
        #[arg(long, default_value = "1d")]
        expires: String,
        /// Share name; defaults to the workspace directory name
        #[arg(long)]
        share_name: Option<String>,
        /// WorkRefs or a saved WorkSet (`@name`) to share instead of the whole workspace
        #[arg(long = "refs", num_args = 1..)]
        refs: Vec<String>,
    },
    /// List peers granted access to this workspace's peer share
    Grants,
    /// Revoke a peer's grant on this workspace's peer share
    Revoke { peer: String },
    /// Redeem an invitation and name a remote share in this workspace (like `git remote add`)
    Add {
        /// Local remote name used in refs, e.g. `desk:terminal/...`
        alias: String,
        /// Single-use invite key from `sivtr remote invite` (bare key only)
        invite: String,
    },
    /// Remove a remote name from the current workspace
    Remove { alias: String },
    /// Rename a remote in the current workspace
    Rename { alias: String, new_alias: String },
    /// Reachability + authorization probe for a remote
    Test { alias: String },
}

#[derive(Parser, Debug)]
pub struct GroupCommand {
    #[command(subcommand)]
    pub action: GroupAction,
}

#[derive(Subcommand, Debug)]
pub enum GroupAction {
    /// Create a group and share the current workspace with it
    Create {
        /// Group name used in refs, e.g. `team:terminal/...`
        name: String,
        /// Workspace path to contribute; defaults to the current directory
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Share name for the contributed workspace; defaults to the directory name
        #[arg(long)]
        share_name: Option<String>,
    },
    /// Print a reusable join link (expires, optionally capped at max_uses)
    Invite {
        group: String,
        /// Invitation lifetime, such as 10m, 2h, or 1d
        #[arg(long, default_value = "1d")]
        expires: String,
        /// Cap on how many peers may join with this link
        #[arg(long)]
        max_uses: Option<u32>,
    },
    /// Join a group with a join link and contribute the current workspace
    Join {
        /// Join link from `sivtr group invite` (bare key only)
        invite: String,
        /// Workspace path to contribute; defaults to the current directory
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Share name for the contributed workspace; defaults to the directory name
        #[arg(long)]
        share_name: Option<String>,
        /// Disable secret redaction for the contributed workspace
        #[arg(long)]
        no_redact: bool,
    },
    /// List groups this device has joined
    List,
    /// List group members with their last-seen state
    Members { group: String },
    /// Owner only: remove a member from the group
    Remove { group: String, peer: String },
    /// Owner only: rename the group (the new name is the ref segment)
    Rename { group: String, name: String },
    /// Leave a group (owner leaving disbands the group)
    Leave { group: String },
    /// Force a roster refresh from the group owner
    Sync { group: String },
}

#[derive(Parser, Debug)]
pub struct WorkspaceCommand {
    #[command(subcommand)]
    pub action: Option<WorkspaceAction>,
}

#[derive(Subcommand, Debug)]
pub enum WorkspaceAction {
    /// List known local workspaces (origin labels for `name:body` refs)
    List,
}

#[derive(Parser, Debug)]
pub struct OriginCommand {
    #[command(subcommand)]
    pub action: OriginAction,
}

#[derive(Subcommand, Debug)]
pub enum OriginAction {
    /// Rename any origin by name: a local workspace alias or a remote mount
    /// (unified — one command for both, resolved through the origin registry).
    Rename {
        /// Current origin name (from `sivtr ws list` / `sivtr remote list`)
        name: String,
        /// New name used in `name:body` refs
        new_name: String,
    },
}
