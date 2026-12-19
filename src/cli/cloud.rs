use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser, Debug)]
pub struct SyncCommand {
    #[command(subcommand)]
    pub action: SyncAction,
}

#[derive(Subcommand, Debug)]
pub enum SyncAction {
    /// Configure the cloud remote and library key
    Init(SyncInitArgs),
    /// Show Thread cloud sync state
    Status(SyncRemoteArgs),
    /// Verify the remote backend and show capacity
    Doctor(SyncRemoteArgs),
    /// Export or import the library key
    Key(SyncKeyCommand),
    /// Manage S3 credentials in the OS keychain
    Credentials(SyncCredentialsCommand),
}

#[derive(Args, Debug)]
pub struct SyncCredentialsCommand {
    #[command(subcommand)]
    pub action: SyncCredentialsAction,
}

#[derive(Subcommand, Debug)]
pub enum SyncCredentialsAction {
    /// Store credentials from a JSON file
    Set(SyncCredentialsSetArgs),
    /// Report whether a profile is configured, without revealing secrets
    Status(SyncCredentialsStatusArgs),
    /// Delete a stored profile
    Delete(SyncCredentialsDeleteArgs),
}

#[derive(Args, Debug)]
pub struct SyncCredentialsSetArgs {
    /// Profile name used by cloud.toml credential_profile
    #[arg(long, default_value = "default")]
    pub profile: String,

    /// JSON file containing access_key_id, secret_access_key, and optional session_token
    #[arg(long)]
    pub from_file: PathBuf,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncCredentialsStatusArgs {
    #[arg(long, default_value = "default")]
    pub profile: String,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncCredentialsDeleteArgs {
    #[arg(long, default_value = "default")]
    pub profile: String,

    #[arg(long)]
    pub json: bool,
}

#[derive(Parser, Debug)]
pub struct SyncKeyCommand {
    #[command(subcommand)]
    pub action: SyncKeyAction,
}

#[derive(Subcommand, Debug)]
pub enum SyncKeyAction {
    /// Copy the library key to a separate backup path
    Export(SyncKeyExportArgs),
    /// Install a backed-up library key
    Import(SyncKeyImportArgs),
}

#[derive(Args, Debug)]
pub struct SyncKeyExportArgs {
    /// Destination for the 32-byte key file
    pub path: PathBuf,

    /// Source key path; defaults to cloud.toml's key_file
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncKeyImportArgs {
    /// Backed-up 32-byte key file
    pub path: PathBuf,

    /// Destination key path; defaults to cloud.toml's key_file
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    #[arg(long)]
    pub json: bool,
}

#[derive(Parser, Debug)]
pub struct ShareCommand {
    #[command(subcommand)]
    pub action: ShareAction,
}

#[derive(Subcommand, Debug)]
pub enum ShareAction {
    /// Register this device's public key on the remote
    Register(ShareRegisterArgs),
    /// Create a peer workspace share invite
    Create(ShareCreateArgs),
    /// Attach a shared capability and hydrate its disclosed records
    Attach(ShareAttachArgs),
    /// Accept a shared capability id or peer invite
    Accept(ShareAcceptArgs),
    /// Revoke a capability on the remote
    Revoke(ShareRevokeArgs),
    /// List local hosted links, device capabilities and peer shares
    List(ShareListArgs),
    /// Show local control records and server-observed access for one share
    Audit(ShareAuditArgs),
    /// Manage registered recipient devices
    Device(ShareDeviceCommand),
    /// List peers granted access to this workspace's peer share
    Grants,
    /// Revoke locally expired hosted links and device capabilities
    PruneExpired(SharePruneArgs),
}

#[derive(Args, Debug)]
pub struct SharePruneArgs {
    #[arg(long)]
    pub json: bool,
}

#[derive(Parser, Debug)]
pub struct ShareDeviceCommand {
    #[command(subcommand)]
    pub action: ShareDeviceAction,
}

#[derive(Subcommand, Debug)]
pub enum ShareDeviceAction {
    /// List devices registered on the remote
    List(ShareDeviceListArgs),
    /// Remove a device's registered public key
    Revoke(ShareDeviceRevokeArgs),
}

#[derive(Args, Debug)]
pub struct ShareDeviceListArgs {
    /// Remote URL override
    #[arg(long)]
    pub remote: Option<String>,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareDeviceRevokeArgs {
    /// Device name registered on the remote
    pub device: String,

    /// Remote URL override
    #[arg(long)]
    pub remote: Option<String>,

    /// Revoke even when live capabilities target the device
    #[arg(long)]
    pub force: bool,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareListArgs {
    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareAuditArgs {
    /// Hosted share capability id
    pub capability_id: String,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncInitArgs {
    /// Remote URL: file://path or s3://bucket/prefix
    #[arg(long)]
    pub remote: String,

    /// Library key path; defaults to <SIVTR_HOME>/cloud.key
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Keychain profile for S3 credentials
    #[arg(long)]
    pub credential_profile: Option<String>,

    /// S3 region override
    #[arg(long)]
    pub s3_region: Option<String>,

    /// S3-compatible endpoint override
    #[arg(long)]
    pub s3_endpoint: Option<String>,

    /// Exclude image/attachment payloads from the encrypted cloud copy
    #[arg(long = "no-attachments")]
    pub no_attachments: bool,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncRemoteArgs {
    /// Override the saved remote URL
    #[arg(long)]
    pub remote: Option<String>,

    /// Override the saved library key path
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareRegisterArgs {
    /// Device name published on the remote
    #[arg(long)]
    pub device: String,

    /// Remote URL when this home has no sync settings
    #[arg(long)]
    pub remote: Option<String>,

    /// Recipient private key path; defaults to <SIVTR_HOME>/recipient.key
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareCreateArgs {
    /// WorkRefs or a saved WorkSet (`@name`) to share instead of the whole workspace
    #[arg(long = "refs", num_args = 1..)]
    pub refs: Vec<String>,

    /// Delivery target; only `peer` is supported (Version snapshots use `sivtr thread share`)
    #[arg(long, default_value = "peer")]
    pub to: String,

    /// Peer share name; defaults to the workspace directory name
    #[arg(long)]
    pub share_name: Option<String>,

    /// Invite lifetime: 10m, 2h, 1d, ...
    #[arg(long)]
    pub expires: Option<String>,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareAttachArgs {
    /// Capability id published on the remote
    pub capability_id: String,

    /// Remote URL when this home has no sync settings
    #[arg(long)]
    pub remote: Option<String>,

    /// Recipient private key path; defaults to <SIVTR_HOME>/recipient.key
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareAcceptArgs {
    /// Hosted URL, device capability id, or peer invite key
    pub target: String,

    /// Local remote name for a peer invite
    #[arg(long = "as")]
    pub alias: Option<String>,

    /// Remote URL when this home has no sync settings (device capability)
    #[arg(long)]
    pub remote: Option<String>,

    /// Recipient private key path; defaults to <SIVTR_HOME>/recipient.key
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ShareRevokeArgs {
    /// Capability id to remove from the remote
    pub capability_id: Option<String>,

    /// Peer name whose grant should be revoked
    #[arg(long)]
    pub peer: Option<String>,

    /// Remote URL override; defaults to the attached or configured remote
    #[arg(long)]
    pub remote: Option<String>,

    /// Hosted service origin for a manual recovery revoke
    #[arg(long)]
    pub service: Option<String>,

    /// Hosted revoke token for a manual recovery revoke
    #[arg(long)]
    pub token: Option<String>,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}
