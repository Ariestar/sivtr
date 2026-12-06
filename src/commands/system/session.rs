//! Archived session labels and listings.

use anyhow::{Context, Result};
use sivtr_core::archive::{ops, store};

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
    let settings = sivtr_core::cloud::settings_with_overrides(None, None)?;
    let backend = sivtr_cloud::backend_for_settings(&settings)?;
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
    let settings = sivtr_core::cloud::settings_with_overrides(None, None)?;
    let backend = sivtr_cloud::backend_for_settings(&settings)?;
    let report = ops::session_restore(&settings, backend.as_ref(), provider, session_id)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    output::success(format!("restored {source} from the cloud catalog"));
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
