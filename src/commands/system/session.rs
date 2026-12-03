//! Archived session labels and listings.

use anyhow::Result;

use crate::cli::{SessionAction, SessionCommand};
use crate::output;

pub fn execute(command: &SessionCommand) -> Result<()> {
    match &command.action {
        SessionAction::Star { source } => set_starred(source, true),
        SessionAction::Unstar { source } => set_starred(source, false),
        SessionAction::List { starred, json } => list(*starred, *json),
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
