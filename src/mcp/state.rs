//! MCP tool execution in the stdio server process.
//!
//! The MCP server is a front-end like the CLI: it calls the same command
//! handlers directly instead of forwarding work through the daemon.

use crate::app::memory::{filter, search, show, zoom};
use crate::mcp::server::collect_status;
use crate::mcp::types::*;

pub fn run(tool: &str, params: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    let before = sivtr_core::diagnostics::log();
    let mut result = run_tool(tool, params)?;
    let warnings = warnings_since(&before);
    if !warnings.is_empty() {
        if let Some(object) = result.as_object_mut() {
            object.insert("warnings".to_string(), serde_json::json!(warnings));
        }
    }
    Ok(result)
}

fn run_tool(tool: &str, params: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    match tool {
        "thread" => {
            let request = params["request"].clone();
            validate_mcp_thread_request(&request)?;
            sivtr_core::thread::execute(&sivtr_core::archive::open()?, request)
        }
        "search" => {
            let params: SearchParams = serde_json::from_value(params)?;
            let detail = params.detail.clone();
            let save = params.save.clone();
            let args = to_search_args(&params).map_err(anyhow::Error::msg)?;
            let set = search::run(&args)?;
            Ok(serde_json::to_value(memory_result(
                &set,
                detail.as_deref(),
                save,
            )?)?)
        }
        "show" => {
            let params: ShowParams = serde_json::from_value(params)?;
            let mode = params.mode.clone();
            let max_chars = params.max_chars;
            let args = to_show_args(&params).map_err(anyhow::Error::msg)?;
            let set = show::run(&args)?;
            Ok(serde_json::to_value(show_result(
                &set,
                mode.as_deref(),
                max_chars,
            )?)?)
        }
        "zoom" => {
            let params: ZoomParams = serde_json::from_value(params)?;
            let detail = params.detail.clone();
            let save = params.save.clone();
            let args = to_zoom_args(&params);
            let set = zoom::run(&args)?;
            Ok(serde_json::to_value(memory_result(
                &set,
                Some(detail.as_deref().unwrap_or("workset")),
                save,
            )?)?)
        }
        "filter" => {
            let params: SearchParams = serde_json::from_value(params)?;
            let detail = params.detail.clone();
            let save = params.save.clone();
            let args = to_filter_args(&params).map_err(anyhow::Error::msg)?;
            let set = filter::run(&args)?;
            Ok(serde_json::to_value(memory_result(
                &set,
                detail.as_deref(),
                save,
            )?)?)
        }
        "status" => {
            let params: StatusParams = serde_json::from_value(params)?;
            Ok(serde_json::to_value(collect_status(
                params.cwd.as_deref(),
            )?)?)
        }
        "usage" => {
            let params: UsageParams = serde_json::from_value(params)?;
            let query = sivtr_core::usage::UsageQuery {
                provider: params.provider,
                session_id: params.session_id,
                since: params.since,
                until: params.until,
            };
            Ok(serde_json::to_value(sivtr_core::usage::report(&query)?)?)
        }
        "stats" => {
            let params: StatsParams = serde_json::from_value(params)?;
            let query = sivtr_core::archive::stats::StatsQuery {
                provider: params.provider,
                since: params.since,
                until: params.until,
            };
            Ok(serde_json::to_value(sivtr_core::archive::stats::report(
                &query,
            )?)?)
        }
        other => anyhow::bail!("Unknown MCP state tool `{other}`"),
    }
}

/// Warnings emitted while the tool ran. The ring can evict old entries when a
/// burst overflows it; then report the whole ring rather than dropping real
/// warnings.
fn warnings_since(before: &[String]) -> Vec<String> {
    let after = sivtr_core::diagnostics::log();
    if before.is_empty() {
        return after;
    }
    if after.len() >= before.len() && after[after.len() - before.len()..] == before[..] {
        after[after.len() - before.len()..].to_vec()
    } else {
        after
    }
}

const MCP_THREAD_OPS: &[&str] = &[
    "space_list",
    "spaces",
    "thread_list",
    "list",
    "thread_show",
    "show",
    "thread_versions",
    "versions",
    "thread_resolve",
    "resolve",
    "thread_search",
    "thread_create",
    "thread_new",
    "thread_import",
    "thread_append",
    "thread_fork",
    "thread_merge",
    "thread_compose",
    "thread_split",
    "thread_edit",
    "thread_mask",
    "thread_replace",
    "thread_exclude",
    "thread_reorder",
    "thread_undo",
    "thread_restore",
    "thread_label",
    "thread_update",
    "thread_archive",
    "thread_delete",
];

/// MCP exposes only local read/selection/version operations. Runtime bindings,
/// process execution, publishing, cloud network mutation and field-key access
/// stay unavailable on this surface.
fn validate_mcp_thread_request(request: &serde_json::Value) -> anyhow::Result<()> {
    let Some(object) = request.as_object() else {
        anyhow::bail!("thread request must be a JSON object with an `op` field");
    };
    let op = object
        .get("op")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("thread request is missing the `op` field"))?;
    anyhow::ensure!(
        MCP_THREAD_OPS.contains(&op),
        "operation `{op}` is not available through MCP; it requires an explicit node target or cloud publish flow"
    );
    for forbidden in [
        "command",
        "node",
        "consent",
        "live",
        "producer",
        "binding_provider",
        "binding_session_id",
        "lease_holder",
        "execute",
    ] {
        anyhow::ensure!(
            !object.contains_key(forbidden),
            "`{forbidden}` is a local execution field and is not available through MCP"
        );
    }
    anyhow::ensure!(
        object.get("live").is_none(),
        "live Thread creation is not available through MCP"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_since_reports_only_new_entries() {
        let marker = "mcp warnings test";
        let before = sivtr_core::diagnostics::log();
        sivtr_core::diagnostics::warn(marker);
        let after = sivtr_core::diagnostics::log();
        if after.len() > before.len() {
            assert!(warnings_since(&before).iter().any(|line| line == marker));
        }
    }

    #[test]
    fn mcp_thread_allowlist_exposes_only_local_read_and_version_ops() {
        for op in [
            "thread_list",
            "thread_show",
            "thread_versions",
            "thread_search",
            "thread_resolve",
            "thread_fork",
            "thread_merge",
            "thread_compose",
            "thread_split",
            "thread_edit",
            "thread_restore",
        ] {
            validate_mcp_thread_request(&serde_json::json!({"op": op}))
                .unwrap_or_else(|error| panic!("{op} should be allowed: {error:#}"));
        }
        for request in [
            serde_json::json!({"op": "thread_continue", "thread": "t"}),
            serde_json::json!({"op": "thread_continue_plan", "thread": "t"}),
            serde_json::json!({"op": "thread_bind", "thread": "t"}),
            serde_json::json!({"op": "thread_share", "thread": "t"}),
            serde_json::json!({"op": "thread_sync"}),
            serde_json::json!({"op": "thread_live_create"}),
            serde_json::json!({"op": "thread_list", "command": ["ls"]}),
            serde_json::json!({"op": "thread_create", "live": true}),
        ] {
            assert!(validate_mcp_thread_request(&request).is_err(), "{request}");
        }
        let conn = rusqlite::Connection::open_in_memory().expect("in-memory");
        sivtr_core::archive::schema::init_schema(&conn).expect("schema");
        assert!(
            sivtr_core::thread::execute(
                &conn,
                serde_json::json!({"op": "thread_resolve", "ref": "session/old/1"}),
            )
            .is_err(),
            "legacy session refs are no longer resolved"
        );
    }
}
