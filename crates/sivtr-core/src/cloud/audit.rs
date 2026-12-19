//! Local cloud/share audit trail. One JSON object per line, no secret values.

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::workspace;

fn local_origin() -> String {
    "local".to_string()
}

/// One local control-plane event. `origin` distinguishes these device-side
/// records from server-observed receiver access returned by the share service.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub at: String,
    pub kind: String,
    pub subject: String,
    pub detail: Option<String>,
    #[serde(default = "local_origin")]
    pub origin: String,
}

pub fn audit_path() -> PathBuf {
    workspace::home_dir().join("cloud-audit.jsonl")
}

/// Append one event. Audit failures are reported by the caller, never used to
/// fail the user action they describe.
pub fn record(kind: &str, subject: &str, detail: Option<String>) -> Result<()> {
    let path = audit_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    let mut file = options
        .open(&path)
        .with_context(|| format!("Failed to open audit log {}", path.display()))?;
    let event = AuditEvent {
        at: super::now_rfc3339(),
        kind: kind.to_string(),
        subject: subject.to_string(),
        detail,
        origin: local_origin(),
    };
    writeln!(file, "{}", serde_json::to_string(&event)?)
        .with_context(|| format!("Failed to append audit log {}", path.display()))
}

/// Read the newest `limit` events, oldest first.
pub fn read(limit: usize) -> Result<Vec<AuditEvent>> {
    let path = audit_path();
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("Failed to open {}", path.display()))
        }
    };
    let mut events = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line.with_context(|| format!("Failed to read {}", path.display()))?;
        if line.trim().is_empty() {
            continue;
        }
        events.push(
            serde_json::from_str(&line)
                .with_context(|| format!("Invalid audit line in {}", path.display()))?,
        );
    }
    if events.len() > limit {
        events.drain(..events.len() - limit);
    }
    Ok(events)
}

pub fn record_best_effort(kind: &str, subject: &str, detail: Option<String>) {
    if let Err(error) = record(kind, subject, detail) {
        crate::diagnostics::warn(format!("failed to write cloud audit event: {error:#}"));
    }
}

#[cfg(test)]
mod tests {
    use super::{read, record};

    #[test]
    fn audit_events_round_trip_and_truncate_to_newest() {
        let _guard = crate::test_env_lock();
        let home = tempfile::tempdir().expect("temporary home");
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());
        record("share.create", "cap-1", Some("hosted".into())).expect("record");
        record("share.revoke", "cap-1", None).expect("record");
        let events = read(1).expect("read newest");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "share.revoke");
        assert_eq!(events[0].origin, "local");
        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }
}
