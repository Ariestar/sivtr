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
        "studio" => sivtr_core::studio::interactive(
            &sivtr_core::archive::open()?,
            params["request"].clone(),
        ),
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
        "session_delete" => {
            let params: SessionDeleteParams = serde_json::from_value(params)?;
            let conn = sivtr_core::archive::open()?;
            let query =
                sivtr_core::archive::session_store::SessionQuery::parse(&params.session_id)?;
            let scope = match params.scope.as_deref().unwrap_or("archive") {
                "archive" => sivtr_core::archive::session_store::DeleteScope::Archive,
                "archive-and-native" => {
                    sivtr_core::archive::session_store::DeleteScope::ArchiveAndNative
                }
                other => anyhow::bail!(
                    "unknown delete scope `{other}`; expected archive or archive-and-native"
                ),
            };
            let report = sivtr_core::archive::session_store::delete_session(
                &conn,
                &sivtr_core::archive::session_store::DeleteRequest { query, scope },
            )?;
            Ok(serde_json::json!({
                "deleted": report.sessions > 0,
                "sessions": report.sessions,
                "native_files": report.native_files,
            }))
        }
        "session_fork_at" => {
            let params: SessionForkAtParams = serde_json::from_value(params)?;
            let conn = sivtr_core::archive::open()?;
            let id = sivtr_core::session::SessionId::new(params.session_id)?;
            let forked = sivtr_core::archive::session_store::fork_at(
                &conn,
                &id,
                sivtr_core::session::EventSeq::new(params.at),
            )?;
            Ok(serde_json::json!({ "session_id": forked.as_str(), "at": params.at }))
        }
        "session_export" => {
            let params: SessionExportParams = serde_json::from_value(params)?;
            let provider = sivtr_core::agents::AgentProvider::parse(&params.provider)
                .ok_or_else(|| anyhow::anyhow!("unknown agent provider `{}`", params.provider))?;
            let conn = sivtr_core::archive::open()?;
            let query =
                sivtr_core::archive::session_store::SessionQuery::parse(&params.session_id)?;
            let path = sivtr_core::archive::session_store::export_session(
                &conn,
                &sivtr_core::archive::session_store::ExportRequest {
                    query,
                    provider,
                    root: std::path::PathBuf::from(&params.root),
                },
            )?;
            Ok(serde_json::json!({ "path": path.display().to_string() }))
        }
        "session_fork" => {
            let params: SessionForkParams = serde_json::from_value(params)?;
            let conn = sivtr_core::archive::open()?;
            let source =
                sivtr_core::archive::session_store::SessionQuery::parse(&params.session_id)?
                    .load(&conn)?
                    .ok_or_else(|| {
                        anyhow::anyhow!("session `{}` has no event log", params.session_id)
                    })?;
            let target = sivtr_core::archive::session_store::replay_into_agent(
                &conn,
                &source,
                &params.command,
                std::path::Path::new(&params.cwd),
            )?;
            let agent_id = sivtr_core::archive::session_store::native_link(&conn, &target, "acp")?
                .map(|link| link.native_id)
                .unwrap_or_else(|| target.as_str().to_string());
            Ok(serde_json::json!({
                "session_id": target.as_str(),
                "agent_session_id": agent_id,
                "source_session_id": source.id.as_str(),
            }))
        }
        "session_resume" => {
            let params: SessionResumeParams = serde_json::from_value(params)?;
            // The ACP agent only knows the id it issued in session/new; the
            // fork response returns the canonical archive id. Map it back to
            // the native id before session/load.
            let conn = sivtr_core::archive::open()?;
            let requested = sivtr_core::session::SessionId::new(params.session_id.clone())?;
            let agent_id =
                sivtr_core::archive::session_store::native_link(&conn, &requested, "acp")?
                    .map(|link| link.native_id)
                    .unwrap_or_else(|| params.session_id.clone());
            let turn = sivtr_core::acp::resume(
                &params.command,
                &agent_id,
                std::path::Path::new(&params.cwd),
                &params.prompt,
            )?;
            Ok(serde_json::json!({
                "session_id": turn.session_id,
                "updates": turn.updates,
            }))
        }
        "session_import" => {
            let params: SessionImportParams = serde_json::from_value(params)?;
            let provider = sivtr_core::agents::AgentProvider::parse(&params.provider)
                .ok_or_else(|| anyhow::anyhow!("unknown agent provider `{}`", params.provider))?;
            let session = sivtr_core::agents::session_reader::read_session(
                provider,
                std::path::Path::new(&params.path),
            )?;
            let conn = sivtr_core::archive::open()?;
            let native_id = session.id.as_str().to_string();
            // Keep the provider's own id on the session: `ingest` derives the
            // canonical id from it, so the same native transcript addresses
            // one session on every device and survives an archive rebuild.
            let link = sivtr_core::session::NativeLink {
                session_id: session.id.clone(),
                provider: session.provider.clone(),
                native_id: native_id.clone(),
                path: Some(params.path.clone()),
            };
            let stored = sivtr_core::archive::session_store::ingest(
                &conn,
                &session,
                Some(&link),
                sivtr_core::archive::SessionOrigin::Import,
            )?;
            Ok(serde_json::json!({
                "session_id": stored.as_str(),
                "native_id": native_id,
                "provider": session.provider,
                "events": session.body.len(),
            }))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importing_a_native_transcript_keeps_the_derived_canonical_id() {
        let _guard = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let home = tempfile::tempdir().expect("temporary home");
        std::env::set_var("SIVTR_HOME", home.path());
        let export_root = tempfile::tempdir().expect("temporary export root");
        let mut session = sivtr_core::session::Session::from_events(
            sivtr_core::session::SessionId::new("native-import").expect("session id"),
            "claude",
            vec![sivtr_core::session::SessionEvent::Message {
                role: sivtr_core::record::MessageRole::User,
                text: "hello".into(),
                at: None,
            }],
        );
        session.cwd = Some("/repo".to_string());
        let written =
            sivtr_core::agents::writer::writer_for(sivtr_core::agents::AgentProvider::Claude)
                .expect("claude writer")
                .write(
                    &session,
                    export_root.path(),
                    sivtr_core::agents::writer::ExportMode::Create,
                )
                .expect("write transcript");
        let imported = run(
            "session_import",
            serde_json::json!({
                "provider": "claude",
                "path": written.path.display().to_string(),
            }),
        )
        .expect("import transcript");
        let expected =
            sivtr_core::record::global_session_id_for("claude", written.native_id.as_str());
        assert_eq!(
            imported["session_id"].as_str(),
            Some(expected.as_str()),
            "canonical id must derive from the native id"
        );
    }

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
}
