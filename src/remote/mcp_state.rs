use crate::commands::memory::{filter, search, show, zoom};
use crate::mcp::server::collect_status;
use crate::mcp::types::*;
pub fn run(tool: &str, params: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    match tool {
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
            let args = to_show_args(&params).map_err(anyhow::Error::msg)?;
            let set = show::run(&args)?;
            Ok(serde_json::to_value(show_result(&set, mode.as_deref())?)?)
        }
        "zoom" => {
            let params: ZoomParams = serde_json::from_value(params)?;
            let detail = params.detail.clone();
            let save = params.save.clone();
            let args = to_zoom_args(&params);
            let set = zoom::run(&args)?;
            Ok(serde_json::to_value(memory_result(
                &set,
                detail.as_deref(),
                save,
            )?)?)
        }
        "filter" => {
            let params: FilterParams = serde_json::from_value(params)?;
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
            query.validate()?;
            let conn = sivtr_core::archive::open()?;
            let skipped = sivtr_core::archive::sync::ensure_fresh_with_conn(&conn)?;
            let summary = sivtr_core::usage::summarize(&conn, &query)?;
            Ok(serde_json::to_value(sivtr_core::usage::UsageResult {
                summary,
                warnings: sivtr_core::usage::warnings_from_sync(&skipped),
            })?)
        }
        "stats" => {
            let params: StatsParams = serde_json::from_value(params)?;
            let query = sivtr_core::archive::stats::StatsQuery {
                provider: params.provider,
                since: params.since,
                until: params.until,
            };
            query.validate()?;
            let conn = sivtr_core::archive::open()?;
            let skipped = sivtr_core::archive::sync::ensure_fresh_with_conn(&conn)?;
            let report = sivtr_core::archive::stats::compute(&conn, &query)?;
            Ok(serde_json::json!({
                "stats": report,
                "warnings": sivtr_core::usage::warnings_from_sync(&skipped),
            }))
        }
        other => anyhow::bail!("Unknown MCP state tool `{other}`"),
    }
}
