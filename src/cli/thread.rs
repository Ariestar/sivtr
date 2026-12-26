use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
pub struct ThreadCommand {
    #[command(subcommand)]
    pub action: ThreadAction,
}

#[derive(Subcommand, Debug)]
pub enum ThreadAction {
    /// List Spaces and Thread counts
    Spaces(ThreadSpacesArgs),
    /// List Threads, optionally filtered by Space or query text
    List(ThreadListArgs),
    /// Show a Thread Version timeline (paginated Turns)
    Show(ThreadShowArgs),
    /// Create a Thread (import a capture source or build from turns/text)
    New(ThreadNewArgs),
    /// Import a capture source as a Thread
    Import(ThreadImportArgs),
    /// Append Turns to a Thread head with compare-and-swap
    Append(ThreadAppendArgs),
    /// Fork a Thread at its head (or a Version) into a new Thread
    Fork(ThreadForkArgs),
    /// Merge/cherry-pick selected Turns from other Threads/Versions
    Merge(ThreadMergeArgs),
    /// Compose a new Thread from selected Turns/Versions
    Compose(ThreadComposeArgs),
    /// Split a Thread Version into a new Thread
    Split(ThreadSplitArgs),
    /// Derive an edited Turn (mask/replace) and a new Version
    Edit(ThreadEditArgs),
    /// Exclude Turns in a new Version
    Exclude(ThreadExcludeArgs),
    /// Reorder Turns in a new Version
    Reorder(ThreadReorderArgs),
    /// Create a new Version restoring the previous Version's Turns
    Undo(ThreadUndoArgs),
    /// Create a new Version restoring an earlier Version's Turns
    Restore(ThreadRestoreArgs),
    /// List Version history for a Thread
    Versions(ThreadVersionsArgs),
    /// Add or remove a Thread or Version label
    Label(ThreadLabelArgs),
    /// Archive or unarchive a Thread
    Archive(ThreadArchiveArgs),
    /// Reversibly delete or undelete a Thread (tombstone)
    Delete(ThreadDeleteArgs),
    /// Preview or create a Version-scoped snapshot share
    Share(ThreadShareArgs),
    /// Bind a Thread to a live ACP/native session
    Bind(ThreadBindArgs),
    /// Clear a Thread binding
    Unbind(ThreadUnbindArgs),
    /// Plan or execute continue/resume/replay on an explicit node target
    Continue(ThreadContinueArgs),
    /// Search Turns and return Thread/Version/Turn refs with provenance facets
    Search(ThreadSearchArgs),
    /// Synchronize the Thread graph with the configured cloud remote
    Sync(ThreadSyncArgs),
    /// Run one-way idempotent legacy migration
    Migrate(ThreadJsonArgs),
}

#[derive(Args, Debug, Clone)]
pub struct ThreadJsonArgs {
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadSpacesArgs {
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadListArgs {
    #[arg(long)]
    pub space: Option<String>,
    #[arg(long)]
    pub query: Option<String>,
    #[arg(long, default_value_t = 0)]
    pub offset: u32,
    #[arg(long, default_value_t = 50)]
    pub limit: u32,
    #[arg(long)]
    pub include_archived: bool,
    #[arg(long)]
    pub include_deleted: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadShowArgs {
    /// Thread ref (`thread/<id>[@<version>][/<turn>]`)
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long = "ref")]
    pub reference: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long)]
    pub turn_id: Option<String>,
    #[arg(long)]
    pub offset: Option<u32>,
    #[arg(long)]
    pub limit: Option<u32>,
    #[arg(long = "no-items")]
    pub no_items: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadNewArgs {
    /// Capture source (`provider/session`, canonical id, or `terminal/...`)
    pub source: Option<String>,
    /// Capture source as a flag
    #[arg(long = "source")]
    pub source_option: Option<String>,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long)]
    pub text: Option<String>,
    #[arg(long)]
    pub response: Option<String>,
    #[arg(long)]
    pub space: Option<String>,
    #[arg(long = "label")]
    pub labels: Vec<String>,
    #[arg(long = "tag")]
    pub tags: Vec<String>,
    #[arg(long)]
    pub policy: Option<String>,
    #[arg(long)]
    pub cwd: Option<String>,
    /// JSON array of SessionEvents or WorkRecords
    #[arg(long)]
    pub events_file: Option<PathBuf>,
    #[arg(long)]
    pub records_file: Option<PathBuf>,
    /// Raw JSON array of SessionEvents
    #[arg(long)]
    pub events: Option<String>,
    /// Raw JSON array of WorkRecords
    #[arg(long)]
    pub records: Option<String>,
    /// Raw JSON array of explicit Turns
    #[arg(long)]
    pub turns: Option<String>,
    /// Create a live Thread through an ACP agent on an explicit node
    #[arg(long)]
    pub live: bool,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub node: Option<String>,
    #[arg(long)]
    pub consent: bool,
    #[arg(long)]
    pub prompt: Option<String>,
    #[arg(long = "command", num_args = 1..)]
    pub command: Vec<String>,
    #[arg(long)]
    pub lease_holder: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadImportArgs {
    pub source: String,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadAppendArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long)]
    pub text: Option<String>,
    #[arg(long)]
    pub response: Option<String>,
    #[arg(long)]
    pub message: Option<String>,
    #[arg(long)]
    pub events_file: Option<PathBuf>,
    #[arg(long)]
    pub records_file: Option<PathBuf>,
    #[arg(long)]
    pub events: Option<String>,
    #[arg(long)]
    pub records: Option<String>,
    #[arg(long)]
    pub turns: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub session_id: Option<String>,
    #[arg(long)]
    pub lease_holder: Option<String>,
    /// Append as external source producer (requires matching binding)
    #[arg(long)]
    pub external: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadForkArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long)]
    pub space: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadMergeArgs {
    pub target: Option<String>,
    /// Source Thread or version ref
    pub source: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    /// Source Thread ref; repeat for multiple sources
    #[arg(long = "from")]
    pub sources: Vec<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long)]
    pub message: Option<String>,
    /// Select Turn ids/positions (applies to the single source)
    #[arg(long = "turn")]
    pub turns: Vec<String>,
    #[arg(long)]
    pub at: Option<u32>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadComposeArgs {
    #[arg(long = "from", required = true)]
    pub sources: Vec<String>,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long)]
    pub space: Option<String>,
    #[arg(long)]
    pub message: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadSplitArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long = "turn", alias = "turns", required = true)]
    pub turns: Vec<String>,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadEditArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long)]
    pub turn_id: Option<String>,
    #[arg(long)]
    pub position: Option<u64>,
    #[arg(long, default_value = "mask")]
    pub action: String,
    #[arg(long)]
    pub index: Option<u64>,
    #[arg(long)]
    pub path: Option<String>,
    #[arg(long)]
    pub value: Option<String>,
    /// Raw JSON array of Studio edit actions
    #[arg(long)]
    pub edits: Option<String>,
    #[arg(long)]
    pub message: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadExcludeArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long = "turn", alias = "turns")]
    pub turns: Vec<String>,
    #[arg(long)]
    pub message: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadReorderArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long = "turn", alias = "turns", alias = "order")]
    pub turns: Vec<String>,
    #[arg(long)]
    pub message: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadUndoArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadVersionsArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadRestoreArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    /// Version id, `thread/<id>@<version>` ref, or `label:<name>`
    pub version: Option<String>,
    #[arg(long)]
    pub target_version: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadLabelArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long)]
    pub label: String,
    #[arg(long)]
    pub remove: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadArchiveArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub unarchive: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadDeleteArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub undelete: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadShareArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long = "no-attachments")]
    pub no_attachments: bool,
    #[arg(long)]
    pub expires: Option<String>,
    #[arg(long)]
    pub confirm: bool,
    #[arg(long)]
    pub preview: Option<String>,
    #[arg(long)]
    pub recipient: Option<String>,
    #[arg(long)]
    pub mode: Option<String>,
    #[arg(long)]
    pub id: Option<String>,
    #[arg(long)]
    pub remote: Option<String>,
    #[arg(long)]
    pub key_file: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadBindArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub provider: String,
    #[arg(long)]
    pub session_id: String,
    #[arg(long)]
    pub cwd: String,
    #[arg(long)]
    pub transport: Option<String>,
    #[arg(long = "capability")]
    pub capabilities: Vec<String>,
    #[arg(long)]
    pub lease_holder: Option<String>,
    #[arg(long)]
    pub until: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long)]
    pub replace: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadTargetArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadUnbindArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub expected: Option<String>,
    #[arg(long)]
    pub lease_holder: Option<String>,
    #[arg(long)]
    pub force: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadContinueArgs {
    pub target: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub node: Option<String>,
    #[arg(long)]
    pub cwd: Option<String>,
    #[arg(long)]
    pub consent: bool,
    #[arg(long)]
    pub prompt: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub transport: Option<String>,
    #[arg(long = "capability")]
    pub capabilities: Vec<String>,
    #[arg(long)]
    pub lease_holder: Option<String>,
    #[arg(long)]
    pub until: Option<String>,
    /// Turn ids/positions selected as replay seed
    #[arg(long = "turn")]
    pub turns: Vec<String>,
    #[arg(long = "command", num_args = 1..)]
    pub command: Vec<String>,
    /// Execute ACP on the explicit node instead of returning only the plan
    #[arg(long)]
    pub execute: bool,
    /// With --execute, stream ACP notifications to stderr as JSON lines
    #[arg(long)]
    pub stream: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadSearchArgs {
    pub query: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub space: Option<String>,
    #[arg(long)]
    pub thread: Option<String>,
    #[arg(long)]
    pub source_kind: Option<String>,
    #[arg(long, default_value_t = 0)]
    pub offset: u32,
    #[arg(long, default_value_t = 20)]
    pub limit: u32,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct ThreadSyncArgs {
    #[arg(long, default_value = "both")]
    pub direction: String,
    #[arg(long)]
    pub push: bool,
    #[arg(long)]
    pub pull: bool,
    #[arg(long)]
    pub status: bool,
    #[arg(long)]
    pub remote: Option<String>,
    #[arg(long)]
    pub key_file: Option<String>,
    #[arg(long)]
    pub json: bool,
}
