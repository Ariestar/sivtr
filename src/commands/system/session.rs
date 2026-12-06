//! Archived session labels, listings, and cloud lifecycle.

use std::path::Path;

use anyhow::{ensure, Context, Result};
use sivtr_core::archive::{ops, store};

use crate::cli::{SessionAction, SessionCommand};
use crate::output;

pub fn execute(command: &SessionCommand) -> Result<()> {
    match &command.action {
        SessionAction::Star { source } => set_starred(source, true),
        SessionAction::Unstar { source } => set_starred(source, false),
        SessionAction::List {
            starred,
            cloud,
            query,
            limit,
            remote,
            key_file,
            json,
        } => {
            if *cloud {
                list_cloud(
                    query.as_deref(),
                    *limit,
                    remote.as_deref(),
                    key_file.as_deref(),
                    *json,
                )
            } else {
                ensure!(!query.is_some(), "--query requires --cloud");
                ensure!(*limit == 50, "--limit requires --cloud");
                ensure!(remote.is_none(), "--remote requires --cloud");
                ensure!(key_file.is_none(), "--key-file requires --cloud");
                list(*starred, *json)
            }
        }
        SessionAction::Offload { source, json } => offload(source, *json),
        SessionAction::Restore { source, json } => restore(source, *json),
        SessionAction::Offloaded { json } => offloaded(*json),
        SessionAction::Delete {
            source,
            yes,
            remote,
            key_file,
            json,
        } => delete(source, *yes, remote.as_deref(), key_file.as_deref(), *json),
        SessionAction::Resolve {
            source,
            policy,
            remote,
            key_file,
            json,
        } => resolve(
            source,
            policy,
            remote.as_deref(),
            key_file.as_deref(),
            *json,
        ),
    }
}

fn cloud_context(
    remote: Option<&str>,
    key_file: Option<&Path>,
) -> Result<(
    sivtr_core::cloud::CloudSettings,
    Box<dyn sivtr_core::cloud::CloudBackend>,
)> {
    let remote = remote.map(sivtr_cloud::normalize_remote).transpose()?;
    let key_file = key_file.and_then(Path::to_str);
    let settings = sivtr_core::cloud::settings_with_overrides(remote.as_deref(), key_file)?;
    let backend = sivtr_cloud::backend_for_settings(&settings)?;
    Ok((settings, backend))
}

fn set_starred(source: &str, starred: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    ops::session_star(provider, session_id, starred)?;
    output::success(format!(
        "{} {}",
        if starred { "starred" } else { "unstarred" },
        source
    ));
    Ok(())
}

fn offload(source: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let (settings, backend) = cloud_context(None, None)?;
    let offloaded = ops::session_offload(&settings, backend.as_ref(), provider, session_id)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&offloaded)?);
        return Ok(());
    }
    output::success(format!("offloaded {source} from the local archive"));
    output::detail(
        "released",
        format!(
            "{} bytes of archive rows (native source untouched)",
            offloaded.size_bytes
        ),
    );
    output::detail(
        "disk",
        "run `sivtr storage vacuum` to return pages to the OS",
    );
    Ok(())
}

fn restore(source: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let (settings, backend) = cloud_context(None, None)?;
    let report = ops::session_restore(&settings, backend.as_ref(), provider, session_id)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    output::success(format!("restored {source} from the cloud catalog"));
    Ok(())
}

fn delete(
    source: &str,
    yes: bool,
    remote: Option<&str>,
    key_file: Option<&Path>,
    json: bool,
) -> Result<()> {
    ensure!(
        yes,
        "delete removes the session from this device and the cloud catalog; pass --yes to confirm"
    );
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let (settings, backend) = cloud_context(remote, key_file)?;
    let removed = sivtr_core::cloud::delete_session_with_settings(
        &settings,
        backend.as_ref(),
        provider,
        session_id,
    )?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "session": format!("{provider}/{session_id}"),
                "deleted": removed,
            }))?
        );
        return Ok(());
    }
    ensure!(
        removed,
        "{provider}/{session_id} is not in the cloud catalog"
    );
    output::success(format!("deleted {provider}/{session_id}"));
    Ok(())
}

fn resolve(
    source: &str,
    policy: &str,
    remote: Option<&str>,
    key_file: Option<&Path>,
    json: bool,
) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let (settings, backend) = cloud_context(remote, key_file)?;
    match policy {
        "take-remote" => {
            let report = sivtr_core::cloud::take_remote_session_with_settings(
                &settings,
                backend.as_ref(),
                provider,
                session_id,
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                output::success(format!("took remote {provider}/{session_id}"));
            }
        }
        "keep-local" => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "provider": provider,
                        "session_id": session_id,
                        "policy": "keep-local",
                    }))?
                );
            } else {
                println!(
                    "kept local {provider}/{session_id}; the next pull will report the conflict again"
                );
            }
        }
        other => anyhow::bail!("unknown conflict policy `{other}`; use take-remote or keep-local"),
    }
    Ok(())
}

fn offloaded(json: bool) -> Result<()> {
    let conn = sivtr_core::archive::open()?;
    let sessions = store::list_offloaded(&conn).context("list offloaded sessions")?;
    if json {
        println!("{}", serde_json::to_string_pretty(&sessions)?);
        return Ok(());
    }
    // Render through the serialized report: session ids are archive
    // addresses, not credentials.
    let sessions = serde_json::to_value(&sessions)?;
    for session in sessions.as_array().into_iter().flatten() {
        println!(
            "{} {} {} ({} bytes, offloaded {})",
            session["provider"].as_str().unwrap_or(""),
            session["session_id"].as_str().unwrap_or(""),
            session["title"].as_str().unwrap_or(""),
            session["size_bytes"].as_i64().unwrap_or(0),
            session["offloaded_at"].as_str().unwrap_or("")
        );
    }
    Ok(())
}

fn list(starred: bool, json: bool) -> Result<()> {
    let sessions = ops::session_list(starred)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&sessions)?);
        return Ok(());
    }
    // Render through the serialized report: session ids are archive
    // addresses, not credentials.
    let sessions = serde_json::to_value(&sessions)?;
    for session in sessions.as_array().into_iter().flatten() {
        println!(
            "{} {} {}{}",
            session["provider"].as_str().unwrap_or(""),
            session["session_id"].as_str().unwrap_or(""),
            session["title"].as_str().unwrap_or(""),
            if session["starred"].as_bool().unwrap_or(false) {
                " ★"
            } else {
                ""
            }
        );
    }
    Ok(())
}

fn list_cloud(
    query: Option<&str>,
    limit: usize,
    remote: Option<&str>,
    key_file: Option<&Path>,
    json: bool,
) -> Result<()> {
    let (settings, backend) = cloud_context(remote, key_file)?;
    let sessions = sivtr_core::cloud::catalog_sessions(&settings, backend.as_ref(), query, limit)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&sessions)?);
        return Ok(());
    }
    if sessions.is_empty() {
        println!("no catalog sessions matched");
        return Ok(());
    }
    for session in sessions {
        println!(
            "{}\t{}/{}\t{} records\t{}\t{}",
            session.state,
            session.provider,
            session.session_id,
            session.record_count,
            session.project,
            session.title.unwrap_or_default()
        );
    }
    Ok(())
}
