//! Archive quality reports that never print secret values.

use anyhow::Result;

use crate::cli::{QualityAction, QualityCommand};
use crate::output;

pub fn execute(command: &QualityCommand) -> Result<()> {
    match &command.action {
        QualityAction::Secrets { json } => secrets(*json),
    }
}

fn secrets(json: bool) -> Result<()> {
    let value = crate::remote::ipc::web(crate::remote::protocol::LocalRequest::WebQualitySecrets)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    for warning in value["warnings"].as_array().into_iter().flatten() {
        output::warning(format!(
            "quality skipped {} {}: {}",
            warning["namespace"].as_str().unwrap_or(""),
            warning["path"].as_str().unwrap_or(""),
            warning["error"].as_str().unwrap_or(""),
        ));
    }
    let findings = value["findings"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if findings.is_empty() {
        output::info("no secret findings in the archive");
        return Ok(());
    }
    for finding in findings {
        println!(
            "{} / {} — {} — {} occurrence(s)",
            finding["provider"].as_str().unwrap_or(""),
            finding["session_id"].as_str().unwrap_or(""),
            finding["kind"].as_str().unwrap_or(""),
            finding["occurrences"].as_u64().unwrap_or(0)
        );
    }
    Ok(())
}
