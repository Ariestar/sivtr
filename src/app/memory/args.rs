//! Shared query request types for CLI and MCP front-ends.

use std::path::PathBuf;

use clap::Args;
use sivtr_core::record::WorkOutcome;
use sivtr_core::search::{Field, PartKind, Sort};

use crate::app::memory::show::WorkSetOutputFormat;

pub(crate) const TIME_FILTER_HELP: &str = "Accepts RFC3339 timestamps, Unix seconds/milliseconds, relative durations like 30m, 2h, 7d, or aliases like today, yesterday, tomorrow, this morning, this afternoon, this evening, tonight, and now.";

#[derive(Args, Debug, Clone)]
pub struct SearchArgs {
    /// Source selector: memory (terminal + every agent provider), terminal, agent, pi, pi/<session>/<turn>, terminal/<session>/<record>, @last, or @ctx[1,3].
    /// Prefix with `all:` (e.g. all:memory) to search every origin — all local workspaces plus the current workspace's remote mounts — as one corpus
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// Plain-text search query: BM25 ranks the source by these terms (no
    /// regex). With --match present, the regex still bounds the set and this
    /// query ranks it.
    #[arg(value_name = "QUERY")]
    pub query: Option<String>,

    /// Rank results with configured embeddings instead of BM25
    #[arg(long, conflicts_with = "hybrid")]
    pub semantic: bool,

    /// Fuse BM25 and embedding ranks with reciprocal rank fusion
    #[arg(long, conflicts_with = "semantic")]
    pub hybrid: bool,

    /// Case-insensitive regex content filter (optional refinement; bounds
    /// the set before relevance ranking)
    #[arg(short = 'm', long = "match", value_name = "REGEX")]
    pub match_: Option<String>,

    /// Case-insensitive regex exclusion filter
    #[arg(short = 'v', long, value_name = "REGEX")]
    pub exclude: Option<String>,

    /// Field to match: content, title, session, input, output, command, or all
    #[arg(short = 'i', long = "in", default_value_t = Field::default(), value_name = "FIELD")]
    pub in_field: Field,

    /// Part kind filter: prompt, command, user, assistant, tool, tool_call, tool_result, skill, thinking, output, or error
    #[arg(long, value_name = "KIND")]
    pub kind: Option<PartKind>,

    /// Record status filter: success, failure, or unknown
    #[arg(long, value_name = "STATUS")]
    pub status: Option<WorkOutcome>,

    /// Exact terminal process exit code filter
    #[arg(long, value_name = "CODE")]
    pub exit_code: Option<i32>,

    /// Minimum command duration filter, e.g. 500ms, 2s, 1m
    #[arg(long, value_name = "DURATION")]
    pub min_duration: Option<String>,

    /// Maximum command duration filter, e.g. 500ms, 2s, 1m
    #[arg(long, value_name = "DURATION")]
    pub max_duration: Option<String>,

    /// Result sort: newest (default), relevance (default with a QUERY or --match), oldest, duration, duration-asc, exit-code, or exit-code-asc
    #[arg(long, value_name = "SORT")]
    pub sort: Option<Sort>,

    /// Workspace directory used to resolve current AI sessions
    #[arg(long, value_name = "PATH")]
    pub cwd: Option<PathBuf>,

    /// Only search content at or after this time.
    #[arg(long, value_name = "TIME", help = TIME_FILTER_HELP)]
    pub since: Option<String>,

    /// Only search content at or before this time.
    #[arg(long, value_name = "TIME", help = TIME_FILTER_HELP)]
    pub until: Option<String>,

    /// Only search content within this recent duration, e.g. 30m, 2h, 7d.
    #[arg(long, value_name = "DURATION")]
    pub last: Option<String>,

    /// Return the latest N matching anchors. Defaults to 5 when neither --latest nor --limit is set.
    #[arg(long, value_name = "N")]
    pub latest: Option<usize>,

    /// Maximum number of result anchors to print (hard ceiling after latest/sort)
    #[arg(short = 'l', long, value_name = "N")]
    pub limit: Option<usize>,

    /// Exclude the current agent session from agent searches
    #[arg(long = "exclude-current", alias = "other")]
    pub exclude_current: bool,

    /// Agent session id to exclude from the search (for example the host session)
    #[arg(long = "exclude-session", value_name = "ID")]
    pub current_session: Option<String>,

    /// WorkSet output format: full, timeline, compact, md, refs, or workset.
    /// Defaults to full when stdout is a terminal and workset when piped.
    #[arg(short = 'f', long, value_name = "FORMAT")]
    pub format: Option<WorkSetOutputFormat>,

    /// Alias for --format workset
    #[arg(long, conflicts_with = "format")]
    pub json: bool,

    /// Alias for --format refs
    #[arg(long, conflicts_with_all = ["format", "json"])]
    pub refs: bool,

    /// Save the result WorkSet as @name
    #[arg(long, value_name = "NAME")]
    pub save: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct FilterArgs {
    /// Source selector, WorkSet reference, or `@` for WorkSet JSON from stdin.
    #[arg(default_value = "@")]
    pub source: String,

    /// Select matching parts instead of preserving matching anchors
    #[arg(long)]
    pub parts: bool,

    /// Case-insensitive regex content filter
    #[arg(short = 'm', long = "match", value_name = "REGEX")]
    pub match_: Option<String>,

    /// Case-insensitive regex exclusion filter
    #[arg(short = 'v', long, value_name = "REGEX")]
    pub exclude: Option<String>,

    /// Field to match: content, title, session, input, output, command, or all
    #[arg(short = 'i', long = "in", default_value_t = Field::default(), value_name = "FIELD")]
    pub in_field: Field,

    /// Part kind filter: prompt, command, user, assistant, tool, tool_call, tool_result, skill, thinking, output, or error
    #[arg(long, value_name = "KIND")]
    pub kind: Option<PartKind>,

    /// Record status filter: success, failure, or unknown
    #[arg(long, value_name = "STATUS")]
    pub status: Option<WorkOutcome>,

    /// Exact terminal process exit code filter
    #[arg(long, value_name = "CODE")]
    pub exit_code: Option<i32>,

    /// Minimum command duration filter, e.g. 500ms, 2s, 1m
    #[arg(long, value_name = "DURATION")]
    pub min_duration: Option<String>,

    /// Maximum command duration filter, e.g. 500ms, 2s, 1m
    #[arg(long, value_name = "DURATION")]
    pub max_duration: Option<String>,

    /// Result sort: newest, oldest, duration, duration-asc, exit-code, or exit-code-asc
    #[arg(long, value_name = "SORT")]
    pub sort: Option<Sort>,

    /// Workspace directory used to resolve current AI sessions
    #[arg(long, value_name = "PATH")]
    pub cwd: Option<PathBuf>,

    /// Only search content at or after this time.
    #[arg(long, value_name = "TIME", help = TIME_FILTER_HELP)]
    pub since: Option<String>,

    /// Only search content at or before this time.
    #[arg(long, value_name = "TIME", help = TIME_FILTER_HELP)]
    pub until: Option<String>,

    /// Only search content within this recent duration, e.g. 30m, 2h, 7d.
    #[arg(long, value_name = "DURATION")]
    pub last: Option<String>,

    /// Return the latest N matching anchors before final sort
    #[arg(long, value_name = "N")]
    pub latest: Option<usize>,

    /// Maximum number of result anchors to print
    #[arg(short = 'l', long, value_name = "N")]
    pub limit: Option<usize>,

    /// Exclude the current agent session from agent searches
    #[arg(long = "exclude-current", alias = "other")]
    pub exclude_current: bool,

    /// WorkSet output format: full, timeline, compact, md, refs, or workset.
    /// Defaults to full when stdout is a terminal and workset when piped.
    #[arg(short = 'f', long, value_name = "FORMAT")]
    pub format: Option<WorkSetOutputFormat>,

    /// Alias for --format workset
    #[arg(long, conflicts_with = "format")]
    pub json: bool,

    /// Alias for --format refs
    #[arg(long, conflicts_with_all = ["format", "json"])]
    pub refs: bool,

    /// Save the result WorkSet as @name
    #[arg(long, value_name = "NAME")]
    pub save: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct ZoomArgs {
    /// Source WorkSet reference or WorkRef. Defaults to @last.
    #[arg(default_value = "@last")]
    pub source: String,

    /// Set both --before and --after.
    #[arg(short = 'C', long, value_name = "N")]
    pub context: Option<usize>,

    /// Records before each target record.
    #[arg(long, value_name = "N")]
    pub before: Option<usize>,

    /// Records after each target record.
    #[arg(long, value_name = "N")]
    pub after: Option<usize>,

    /// Workspace directory used to resolve current AI sessions
    #[arg(long, value_name = "PATH")]
    pub cwd: Option<PathBuf>,

    /// WorkSet output format: full, timeline, compact, md, refs, or workset.
    /// Defaults to full when stdout is a terminal and workset when piped.
    #[arg(short = 'f', long, value_name = "FORMAT")]
    pub format: Option<WorkSetOutputFormat>,

    /// Alias for --format workset
    #[arg(long, conflicts_with = "format")]
    pub json: bool,

    /// Alias for --format refs
    #[arg(long, conflicts_with_all = ["format", "json"])]
    pub refs: bool,

    /// Save the result WorkSet as @name
    #[arg(long, value_name = "NAME")]
    pub save: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct ShowArgs {
    /// Source ref or WorkSet reference to show, for example `pi/019e4f40/3`, `terminal/current/12/p2`, `@last`, or `@ctx[1,3]`.
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// Workspace directory used to resolve current AI sessions
    #[arg(long, value_name = "PATH")]
    pub cwd: Option<PathBuf>,

    /// WorkSet output format: full, timeline, compact, md, refs, or workset
    #[arg(short = 'f', long, value_name = "FORMAT")]
    pub format: Option<WorkSetOutputFormat>,

    /// Alias for --format full
    #[arg(long, conflicts_with_all = ["format", "refs", "json"])]
    pub full: bool,

    /// Alias for --format refs
    #[arg(long, conflicts_with_all = ["format", "full", "json"])]
    pub refs: bool,

    /// Alias for --format workset
    #[arg(long, conflicts_with = "format")]
    pub json: bool,
}

#[derive(Args, Debug, Clone)]
pub struct WorkPartsArgs {
    /// Source selector, WorkSet reference, or record ref.
    pub source: String,

    /// Part kind filter: prompt, command, user, assistant, tool, tool_call, tool_result, skill, thinking, output, or error
    #[arg(long, value_name = "KIND")]
    pub kind: Option<PartKind>,

    /// Case-insensitive regex part text filter
    #[arg(short = 'm', long = "match", value_name = "REGEX")]
    pub match_: Option<String>,

    /// Workspace directory used to resolve current AI sessions
    #[arg(long, value_name = "PATH")]
    pub cwd: Option<PathBuf>,

    /// WorkSet output format: full, timeline, compact, md, refs, or workset.
    #[arg(short = 'f', long, value_name = "FORMAT")]
    pub format: Option<WorkSetOutputFormat>,

    /// Alias for --format workset
    #[arg(long, conflicts_with = "format")]
    pub json: bool,

    /// Alias for --format refs
    #[arg(long, conflicts_with_all = ["format", "json"])]
    pub refs: bool,

    /// Save the result WorkSet as @name
    #[arg(long, value_name = "NAME")]
    pub save: Option<String>,
}
