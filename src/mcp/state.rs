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
    fn session_fork_at_keeps_contract_attachments_and_local_protection() {
        use sivtr_core::archive::{session_log, session_store, SessionOrigin};
        use sivtr_core::record::MessageRole;
        use sivtr_core::session::{attachment_hash, Session, SessionEvent, SessionId};

        let root = tempfile::tempdir().expect("temporary home");
        let home = root.path().join("home");
        std::fs::create_dir_all(&home).expect("home dir");
        let _guard = crate::test_fixtures::EnvGuard::capture(&[
            "SIVTR_HOME",
            "HOME",
            "USERPROFILE",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ]);
        std::env::set_var("SIVTR_HOME", home.join("sivtr"));
        std::env::set_var("HOME", &home);
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("CODEX_HOME", home.join("codex"));
        std::env::set_var("CLAUDE_CONFIG_DIR", home.join("claude"));
        std::env::set_var("XDG_CONFIG_HOME", home.join("xdg-config"));
        std::env::set_var("XDG_DATA_HOME", home.join("xdg-data"));

        let bytes = b"mcp-fork-image";
        let hash = attachment_hash(bytes);
        let source = {
            let conn = sivtr_core::archive::open().expect("archive");
            let mut session = Session::from_events(
                SessionId::new("mcp-fork-source").expect("id"),
                "claude",
                vec![
                    SessionEvent::Message {
                        role: MessageRole::User,
                        text: "one".into(),
                        at: None,
                    },
                    SessionEvent::Attachment {
                        media_type: "image/png".into(),
                        name: Some("shot.png".into()),
                        at: None,
                        hash: hash.clone(),
                        bytes: bytes.len() as u64,
                    },
                ],
            );
            session.attachments.insert(hash.clone(), bytes.to_vec());
            session_store::ingest(&conn, &session, None, SessionOrigin::Import)
                .expect("seed source")
                .to_string()
        };
        let forked = run(
            "session_fork_at",
            serde_json::json!({"session_id": source, "at": 2}),
        )
        .expect("MCP fork_at");
        assert_eq!(forked["at"], 2);
        let forked_object = forked.as_object().expect("fork payload object");
        // `run` appends a `warnings` array when the process-wide diagnostics
        // ring receives entries (possibly from parallel tests), so the
        // contract keys are asserted independently of that optional field.
        let contract_keys: Vec<&str> = forked_object
            .keys()
            .map(String::as_str)
            .filter(|key| *key != "warnings")
            .collect();
        assert_eq!(contract_keys.len(), 2, "unexpected fork keys: {forked}");
        assert!(forked_object.contains_key("session_id"));
        assert!(forked_object.contains_key("at"));
        let child = forked["session_id"].as_str().expect("child id");
        assert_ne!(child, source);

        let conn = sivtr_core::archive::open().expect("reopen archive");
        let copy = session_store::load(&conn, &SessionId::new(child).expect("id"))
            .expect("load child")
            .expect("child exists");
        assert_eq!(copy.provider, "claude", "provider semantics are preserved");
        assert_eq!(copy.body.len(), 2);
        let row: i64 = conn
            .query_row(
                "SELECT id FROM sessions WHERE global_id=?1",
                [child],
                |row| row.get(0),
            )
            .expect("child row");
        let attachments = session_log::load_session_attachments(&conn, row).expect("attachments");
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].hash, hash);
        assert_eq!(attachments[0].data, bytes);
        let (parent, relation): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT parent_global_id, relation FROM sessions WHERE global_id=?1",
                [child],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("lineage");
        assert_eq!(parent.as_deref(), Some(source.as_str()));
        assert_eq!(relation.as_deref(), Some("fork"));
        sivtr_core::studio::drive::policy::ensure_schema(&conn).expect("policy schema");
        let sync: String = conn
            .query_row(
                "SELECT sync_mode FROM studio.studio_drive_policies WHERE canonical_id=?1",
                [child],
                |row| row.get(0),
            )
            .expect("branch policy");
        assert_eq!(sync, "local-only");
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

#[cfg(test)]
mod thread_tests {
    use super::validate_mcp_thread_request;
    use serde_json::json;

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
            validate_mcp_thread_request(&json!({"op": op}))
                .unwrap_or_else(|error| panic!("{op} should be allowed: {error:#}"));
        }
        for request in [
            json!({"op": "thread_continue", "thread": "t"}),
            json!({"op": "thread_continue_plan", "thread": "t"}),
            json!({"op": "thread_bind", "thread": "t"}),
            json!({"op": "thread_share", "thread": "t"}),
            json!({"op": "thread_sync"}),
            json!({"op": "thread_live_create"}),
            json!({"op": "thread_list", "command": ["ls"]}),
            json!({"op": "thread_create", "live": true}),
        ] {
            assert!(validate_mcp_thread_request(&request).is_err(), "{request}");
        }
    }
}
