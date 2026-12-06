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
    /// Synchronize local history with the configured remote
    Now(SyncRemoteArgs),
    /// Show cloud sync state
    Status(SyncRemoteArgs),
    /// Verify the remote backend and show capacity
    Doctor(SyncRemoteArgs),
    /// Browse or search the remote catalog without downloading bodies
    Catalog(SyncCatalogArgs),
    /// Download one catalog session into the local archive
    Pull(SyncPullArgs),
    /// Offload local sessions older than a retention window
    Retention(SyncRetentionArgs),
    /// Resolve one local/remote conflict
    Resolve(SyncResolveArgs),
    /// Delete one session locally and from the cloud catalog
    Delete(SyncDeleteArgs),
    /// Export or import the library key
    Key(SyncKeyCommand),
    /// Re-encrypt the whole cloud library under a new library key
    Rekey(SyncRekeyArgs),
    /// Remove unreferenced encrypted objects from the remote
    Gc(SyncGcArgs),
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

#[derive(Args, Debug)]
pub struct SyncCatalogArgs {
    /// Override the saved remote URL
    #[arg(long)]
    pub remote: Option<String>,

    /// Override the saved library key path
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Match provider, session id, title, project, or preview
    #[arg(long)]
    pub query: Option<String>,

    /// Maximum sessions to print
    #[arg(long, default_value_t = 50)]
    pub limit: usize,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncPullArgs {
    /// Session address: provider/session
    pub source: String,

    /// Override the saved remote URL
    #[arg(long)]
    pub remote: Option<String>,

    /// Override the saved library key path
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncRetentionArgs {
    /// Sessions older than this many days are candidates
    #[arg(long)]
    pub days: u64,

    /// Offload candidates; without this flag, only report them
    #[arg(long)]
    pub apply: bool,

    /// Override the saved remote URL
    #[arg(long)]
    pub remote: Option<String>,

    /// Override the saved library key path
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncResolveArgs {
    /// Session address: provider/session
    pub source: String,

    /// Resolution policy: take-remote or keep-local
    #[arg(long, default_value = "take-remote")]
    pub policy: String,

    /// Override the saved remote URL
    #[arg(long)]
    pub remote: Option<String>,

    /// Override the saved library key path
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncDeleteArgs {
    /// Session address: provider/session
    pub source: String,

    /// Confirm deleting the local and remote session
    #[arg(long)]
    pub yes: bool,

    /// Override the saved remote URL
    #[arg(long)]
    pub remote: Option<String>,

    /// Override the saved library key path
    #[arg(long)]
    pub key_file: Option<PathBuf>,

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

#[derive(Args, Debug)]
pub struct SyncRekeyArgs {
    /// Library key path; defaults to cloud.toml's key_file
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Confirm the re-encryption of the entire remote library
    #[arg(long)]
    pub yes: bool,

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
    /// Share scoped session history (hosted web link by default, or a device)
    Create(ShareCreateArgs),
    /// Attach a capability and hydrate its scoped sessions
    Attach(ShareAttachArgs),
    /// Revoke a capability on the remote
    Revoke(ShareRevokeArgs),
    /// List local hosted links and device capabilities
    List(ShareListArgs),
    /// Manage registered recipient devices
    Device(ShareDeviceCommand),
    /// Show cloud/share audit events
    Audit(ShareAuditArgs),
    /// Revoke locally expired hosted links and device capabilities
    PruneExpired(SharePruneArgs),
}

#[derive(Args, Debug)]
pub struct ShareAuditArgs {
    /// Number of newest events to show
    #[arg(long, default_value_t = 50)]
    pub limit: usize,

    #[arg(long)]
    pub json: bool,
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

    /// Remove cached sessions absent from the remote catalog after refresh
    #[arg(long)]
    pub prune: bool,

    /// Emit the complete machine-readable report
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SyncGcArgs {
    /// Override the saved remote URL
    #[arg(long)]
    pub remote: Option<String>,

    /// Override the saved library key path
    #[arg(long)]
    pub key_file: Option<PathBuf>,

    /// Keep unreferenced objects newer than this many hours
    #[arg(long, default_value_t = 24)]
    pub grace_hours: u64,

    /// Report unreferenced objects without deleting them
    #[arg(long)]
    pub dry_run: bool,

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
    /// Scope: all, session:<id>, or provider:<name>
    #[arg(long)]
    pub scope: Option<String>,

    /// WorkRefs or a saved WorkSet (`@name`) to share instead of a scope
    #[arg(long = "refs", num_args = 1..)]
    pub refs: Vec<String>,

    /// Recipient device name registered on the remote; omit for a hosted web link
    #[arg(long)]
    pub to: Option<String>,

    /// Capability id; generated when omitted
    #[arg(long)]
    pub id: Option<String>,

    /// Read-only web link lifetime: 2h, 1d, 3d, 7d, or 30d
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
pub struct ShareRevokeArgs {
    /// Capability id to remove from the remote
    pub capability_id: String,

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
