//! Archived session labels and listings.

use anyhow::Result;

use crate::cli::{SessionAction, SessionCommand};
use crate::output;

pub fn execute(command: &SessionCommand) -> Result<()> {
    match &command.action {
        SessionAction::Star { source } => set_starred(source, true),
        SessionAction::Unstar { source } => set_starred(source, false),
        SessionAction::List { starred, json } => list(*starred, *json),
        SessionAction::Offload { source, json } => offload(source, *json),
        SessionAction::Restore { source, json } => restore(source, *json),
        SessionAction::Offloaded { json } => offloaded(*json),
    }
}

fn set_starred(source: &str, starred: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebSessionStar {
        provider: provider.to_string(),
        session_id: session_id.to_string(),
        starred,
    })?;
    output::success(format!(
        "{} {}",
        if starred { "starred" } else { "unstarred" },
        source
    ));
    Ok(())
}

fn offload(source: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let value =
        crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebSessionOffload {
            provider: provider.to_string(),
            session_id: session_id.to_string(),
        })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    let offloaded = &value["offloaded"];
    output::success(format!(
        "offloaded {}/{} from the local archive",
        offloaded["provider"].as_str().unwrap_or(provider),
        offloaded["session_id"].as_str().unwrap_or(session_id)
    ));
    output::detail(
        "released",
        format!(
            "{} bytes of archive rows (native source untouched)",
            offloaded["size_bytes"].as_u64().unwrap_or(0)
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
    let value =
        crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebSessionRestore {
            provider: provider.to_string(),
            session_id: session_id.to_string(),
        })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    output::success(format!("restored {source} from the cloud catalog"));
    Ok(())
}

fn offloaded(json: bool) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebStorage)?;
    let sessions = value["offloaded_sessions"].as_array();
    if json {
        println!("{}", serde_json::to_string_pretty(&sessions)?);
        return Ok(());
    }
    for session in sessions.into_iter().flatten() {
        println!(
            "{} {} {} ({} bytes, offloaded {})",
            session["provider"].as_str().unwrap_or(""),
            session["session_id"].as_str().unwrap_or(""),
            session["title"].as_str().unwrap_or(""),
            session["size_bytes"].as_u64().unwrap_or(0),
            session["offloaded_at"].as_str().unwrap_or("")
        );
    }
    Ok(())
}

fn list(starred: bool, json: bool) -> Result<()> {
    let value =
        crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebSessionList { starred })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    for session in value.as_array().into_iter().flatten() {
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
