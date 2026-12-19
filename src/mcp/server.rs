use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::app::workset;
use crate::remote::ipc;
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::*,
    tool, tool_handler, tool_router,
    transport::stdio,
    ErrorData as McpError, ServerHandler, ServiceExt,
};
use serde::Serialize;

use super::types::{
    ProviderStatus, SearchParams, SessionDeleteParams, SessionExportParams, SessionForkAtParams,
    SessionForkParams, SessionImportParams, SessionResumeParams, ShowParams, StatsParams,
    StatusParams, StatusResult, UsageParams, VarStatus, ZoomParams,
};

#[derive(Clone)]
pub struct SivtrMcp {
    // Used by #[tool_handler] macro-generated ServerHandler methods.
    #[allow(dead_code)]
    tool_router: ToolRouter<Self>,
}

impl Default for SivtrMcp {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
struct StudioParams {
    /// Legacy Studio adapter request over the same revision/Thread core, for example {"op":"views"}.
    request: serde_json::Value,
}

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
struct ThreadParams {
    /// Thread model request, for example {"op":"thread_list"} or {"op":"thread_show","thread":"thread/<id>"}.
    request: serde_json::Value,
}

#[tool_router]
impl SivtrMcp {
    #[tool(
        description = "Local Studio operations on immutable revisions: capture, selection, show, edit, compose, views, history, undo, redo, inspect, diff, checkpoints, checkpoint, mark, marks, pinned, restore, fork, disclose, context, library_list, collection_list, branch_graph, branch_compare, branch_merge, and branch_workspace link/unlink/list. Never launches providers or commands, reads or writes arbitrary files or workspaces, restores workspaces, accesses field protection keys or attachment payloads, publishes, uses the network, or mutates library archive/trash/restore state."
    )]
    fn sivtr_studio(
        &self,
        Parameters(params): Parameters<StudioParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("studio", &params)?)
    }

    #[tool(
        description = "Thread model operations: list/show/spaces/search Threads, inspect Versions, resolve Thread and legacy capture refs, fork/merge/compose/split/edit/exclude/reorder/undo/restore Version manifests, and label/archive/delete Threads. Returns Thread/Version/Turn refs. Never launches providers or commands, reads arbitrary files, accesses field keys, mutates cloud/shares, or publishes."
    )]
    fn sivtr_thread(
        &self,
        Parameters(params): Parameters<ThreadParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("thread", &params)?)
    }

    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "Search local or mounted workspace memory (terminal + AI sessions). Defaults to source=memory (terminal + every agent provider in the current workspace) and latest=5 when neither latest nor limit is set. Excludes the host's current agent session by default; set exclude_current=false or pass current_session to change that. Prefer narrow queries. Returns refs, compact summaries, match evidence, and any sync warnings."
    )]
    fn sivtr_search(
        &self,
        Parameters(params): Parameters<SearchParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("search", &params)?)
    }

    #[tool(
        description = "Delete a canonical session's archive row, events, and native links. Set scope=archive-and-native to remove linked native files too."
    )]
    fn sivtr_session_delete(
        &self,
        Parameters(params): Parameters<SessionDeleteParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("session_delete", &params)?)
    }

    #[tool(
        description = "Export a canonical session to one provider's native store and record its native link. The caller supplies the native store root explicitly."
    )]
    fn sivtr_session_export(
        &self,
        Parameters(params): Parameters<SessionExportParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("session_export", &params)?)
    }

    #[tool(
        description = "Fork an archived session into a new ACP agent session by replaying its event log. The source session is never modified; the caller supplies the agent command explicitly."
    )]
    fn sivtr_session_fork(
        &self,
        Parameters(params): Parameters<SessionForkParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("session_fork", &params)?)
    }

    #[tool(
        description = "Fork a session at an event boundary into a new canonical session. The prefix is copied; the source timeline is never truncated."
    )]
    fn sivtr_session_fork_at(
        &self,
        Parameters(params): Parameters<SessionForkAtParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("session_fork_at", &params)?)
    }

    #[tool(
        description = "Resume an ACP agent session and send one prompt. The caller supplies the agent command explicitly; sivtr does not guess or launch agents on its own."
    )]
    fn sivtr_session_resume(
        &self,
        Parameters(params): Parameters<SessionResumeParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("session_resume", &params)?)
    }

    #[tool(
        description = "Import one native agent transcript file into the sivtr session event log. Returns the session id and event count; the source file is never modified."
    )]
    fn sivtr_session_import(
        &self,
        Parameters(params): Parameters<SessionImportParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("session_import", &params)?)
    }

    #[tool(
        description = "Show exact content for a WorkRef or WorkSet handle (@last, @name, desk:terminal/...). Use after search to expand evidence. Full content is capped per item by max_chars (default 16384; 0 disables); truncated items carry total_chars."
    )]
    fn sivtr_show(
        &self,
        Parameters(params): Parameters<ShowParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("show", &params)?)
    }

    #[tool(
        description = "Expand neighboring records around search hits (default source @last). Useful for handoff context."
    )]
    fn sivtr_zoom(
        &self,
        Parameters(params): Parameters<ZoomParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("zoom", &params)?)
    }

    #[tool(
        description = "Filter/narrow an existing WorkSet or source. Defaults to @last. Prefer this over re-running broad searches."
    )]
    fn sivtr_filter(
        &self,
        Parameters(params): Parameters<SearchParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("filter", &params)?)
    }

    #[tool(
        description = "Environment and origin status: version, hooks, providers, daemon, unified origins (local workspaces + remote mounts), and saved WorkSet vars."
    )]
    fn sivtr_status(
        &self,
        Parameters(params): Parameters<StatusParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("status", &params)?)
    }

    #[tool(
        description = "Read token usage and exact model costs from the unified archive. Supports optional provider, session_id, and inclusive UTC day bounds; unknown model prices are reported as unpriced instead of guessed."
    )]
    fn sivtr_usage(
        &self,
        Parameters(params): Parameters<UsageParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("usage", &params)?)
    }

    #[tool(
        description = "Read activity, outcome, project, privacy, and token-cost statistics from the unified archive."
    )]
    fn sivtr_stats(
        &self,
        Parameters(params): Parameters<StatsParams>,
    ) -> Result<CallToolResult, McpError> {
        ok_json(run_tool("stats", &params)?)
    }
}

/// Execute an MCP state tool in this process. The server validates the wire
/// parameters and delegates to the same command handlers the CLI uses.

#[tool_handler]
impl ServerHandler for SivtrMcp {
    fn get_info(&self) -> InitializeResult {
        let mut info = InitializeResult::default();
        info.instructions = Some(
            "sivtr is local workspace memory for terminal output and AI sessions. \
Search narrowly, expand with show/zoom, and treat results as evidence—verify current files and tests before claiming present state. \
Search defaults to source=memory (terminal + every agent provider in this workspace) and latest=5 when neither latest nor limit is set. \
Any warnings in a result mean history may be incomplete; say so instead of claiming absence. \
Use origin-prefixed sources like desk:terminal only after mounts exist (see sivtr_status)."
                .into(),
        );
        info.capabilities = ServerCapabilities::builder().enable_tools().build();
        info
    }

    /// Wraps every tool call with activity tracking so the idle-exit watchdog
    /// sees it. `#[tool_handler]` skips generating this method because it is
    /// already present.
    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
        let _activity = ActivityGuard::begin();
        let tcc = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        self.tool_router.call(tcc).await
    }
}

pub async fn serve_stdio(idle_exit: Option<Duration>) -> anyhow::Result<()> {
    let server = Arc::new(SivtrMcp::new());
    let service = server.serve(stdio()).await?;
    let Some(idle) = idle_exit else {
        service.waiting().await?;
        return Ok(());
    };

    // Standard idle-exit: the clock starts at spawn, so any server that stays
    // idle for `idle` is killed — whether or not a tool was ever called —
    // and unused servers never linger. Every tool call resets the clock.
    // MCP stdio hosts respawn the server on the next tool use.
    //
    // This uses a hard `process::exit`: returning instead would drop the tokio
    // runtime, whose shutdown joins the blocking pool — and the stdio reader
    // thread is parked on the still-open stdin pipe, so the drop hangs until
    // the host closes stdin. Exiting directly is safe here: no tool call is in
    // flight (BUSY gate) and the last response was flushed seconds ago.
    LAST_ACTIVITY_MS.store(now_ms(), Ordering::Relaxed);
    let wait = service.waiting();
    tokio::pin!(wait);
    let mut ticker = tokio::time::interval(Duration::from_millis(500));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            reason = &mut wait => {
                reason?;
                return Ok(());
            }
            _ = ticker.tick() => {
                if !BUSY.load(Ordering::Relaxed)
                    && idle_elapsed() >= idle.as_millis() as u64
                {
                    std::process::exit(0);
                }
            }
        }
    }
}

/// Milliseconds since the last completed tool call or server start.
fn idle_elapsed() -> u64 {
    now_ms().saturating_sub(LAST_ACTIVITY_MS.load(Ordering::Relaxed))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Last completed tool call or server start (the idle clock base), in epoch
/// milliseconds.
static LAST_ACTIVITY_MS: AtomicU64 = AtomicU64::new(0);
/// A tool call is currently executing; the watchdog must not exit mid-call.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Marks activity at the start of a tool call and again when it completes.
/// Dropped on every exit path, including errors.
struct ActivityGuard;

impl ActivityGuard {
    fn begin() -> Self {
        BUSY.store(true, Ordering::Relaxed);
        LAST_ACTIVITY_MS.store(now_ms(), Ordering::Relaxed);
        Self
    }
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        LAST_ACTIVITY_MS.store(now_ms(), Ordering::Relaxed);
        BUSY.store(false, Ordering::Relaxed);
    }
}

fn ok_json<T: Serialize>(value: T) -> Result<CallToolResult, McpError> {
    let text = serde_json::to_string_pretty(&value)
        .map_err(|error| McpError::internal_error(error.to_string(), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn run_tool<T: Serialize>(tool: &str, params: &T) -> Result<serde_json::Value, McpError> {
    let params = serde_json::to_value(params).map_err(tool_error)?;
    super::state::run(tool, params).map_err(tool_error)
}

fn tool_error(error: impl std::fmt::Display) -> McpError {
    let message = error.to_string();
    // Parse/selection failures are the caller's to fix; everything else is a
    // server-side failure and stays an internal error.
    let user_error = message.starts_with("No record found")
        || message.starts_with("Invalid work ref")
        || message.starts_with("Invalid filter")
        || message.starts_with("unknown scope")
        || message.starts_with("unknown show mode")
        || message.starts_with("Unknown MCP state tool")
        || message.starts_with("semantic and hybrid")
        || message.starts_with("head_conflict")
        || message.starts_with("invalid_")
        || message.starts_with("not_found")
        || message.starts_with("binding_")
        || message.starts_with("lease_")
        || message.starts_with("execution_rejected")
        || message.starts_with("forbidden_scope")
        || message.starts_with("corrupt_content")
        || message.starts_with("operation `");
    if user_error {
        McpError::invalid_params(message, None)
    } else {
        McpError::internal_error(message, None)
    }
}

pub(crate) fn collect_status(cwd: Option<&str>) -> anyhow::Result<StatusResult> {
    let cwd = cwd.map(PathBuf::from).unwrap_or(std::env::current_dir()?);

    let config_path = Some(sivtr_core::workspace::home_dir().join("config.toml"));
    let config_present = config_path.as_ref().is_some_and(|path| path.exists());

    let session_dir = Some(sivtr_core::workspace::home_dir().join("workspaces"));
    let session_dir_present = session_dir.as_ref().is_some_and(|path| path.exists());

    let shell_hooks_installed = shell_hooks_installed();
    let providers = provider_status()?;
    let (daemon_running, daemon_node_id) = daemon_status();
    let origins = crate::origins::collect(&cwd)?.all().cloned().collect();
    let vars = workset::list_saved()?
        .into_iter()
        .map(|var| VarStatus {
            name: var.name,
            items: var.items,
            created_at: var.created_at,
        })
        .collect();

    Ok(StatusResult {
        version: env!("CARGO_PKG_VERSION").to_string(),
        config_path: config_path.map(|path| path.display().to_string()),
        config_present,
        session_dir: session_dir.map(|path| path.display().to_string()),
        session_dir_present,
        shell_hooks_installed,
        providers,
        daemon_running,
        daemon_node_id,
        origins,
        vars,
    })
}

fn shell_hooks_installed() -> bool {
    let Some(home) = dirs::home_dir() else {
        return false;
    };
    let marker = "# >>> sivtr shell integration >>>";
    for rel in [".bashrc", ".zshrc"] {
        let path = home.join(rel);
        if path
            .exists()
            .then(|| std::fs::read_to_string(&path).ok())
            .flatten()
            .is_some_and(|content| content.contains(marker))
        {
            return true;
        }
    }
    if let Some(config_dir) = dirs::config_dir() {
        let nu = config_dir.join("nushell").join("config.nu");
        if nu
            .exists()
            .then(|| std::fs::read_to_string(&nu).ok())
            .flatten()
            .is_some_and(|content| content.contains(marker))
        {
            return true;
        }
    }
    for cmd in ["pwsh", "powershell"] {
        if let Ok(Some(profile)) = crate::commands::terminal::init::shell_printed_path(
            cmd,
            &["-NoProfile", "-Command", "Write-Output $PROFILE"],
        ) {
            let path = Path::new(&profile);
            if path
                .exists()
                .then(|| std::fs::read_to_string(path).ok())
                .flatten()
                .is_some_and(|content| content.contains(marker))
            {
                return true;
            }
        }
    }
    false
}

fn provider_status() -> anyhow::Result<Vec<ProviderStatus>> {
    Ok(sivtr_core::archive::sync::provider_status()?
        .into_iter()
        .map(|status| ProviderStatus {
            name: status.name,
            sessions: status.error.is_none().then_some(status.sessions),
            error: status.error,
        })
        .collect())
}

fn daemon_status() -> (bool, Option<String>) {
    match ipc::read_daemon_info() {
        Ok(info) => (true, Some(info.node_id)),
        Err(_) => (false, None),
    }
}
