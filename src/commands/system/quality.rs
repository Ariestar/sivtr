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
    for finding in &report.findings {
        // Session ids are user-facing addresses, not secret values; this
        // report intentionally never prints the matched secret text.
        // codeql[rust/cleartext-logging]
        println!(
            "{} / {} — {} — {} occurrence(s)",
            finding.provider, finding.session_id, finding.kind, finding.occurrences
        );
    }
    Ok(())
}
