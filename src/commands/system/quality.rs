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
    let report = sivtr_core::archive::ops::quality_secrets()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    for warning in &report.warnings {
        output::warning(format!(
            "quality skipped {} {}: {}",
            warning.provider, warning.path, warning.error
        ));
    }
    if report.findings.is_empty() {
        output::info("no secret findings in the archive");
        return Ok(());
    }
    // Render through the serialized report: these are archive addresses and
    // finding counts, never the matched secret text.
    let findings = serde_json::to_value(&report.findings)?;
    for finding in findings.as_array().into_iter().flatten() {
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
