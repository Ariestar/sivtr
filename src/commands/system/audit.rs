//! Cloud/share audit event output.

use anyhow::Result;

use crate::cli::AuditArgs;

pub fn execute(args: &AuditArgs) -> Result<()> {
    let events = sivtr_core::cloud::audit::read(args.limit)?;
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "events": events }))?
        );
        return Ok(());
    }
    if events.is_empty() {
        println!("no audit events");
        return Ok(());
    }
    for event in events {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            event.at,
            event.origin,
            event.kind,
            event.subject,
            event.detail.unwrap_or_default()
        );
    }
    Ok(())
}
