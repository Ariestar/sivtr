//! Attached capability state: which incoming shares this home has hydrated.
//!
//! The registry in [`super::registry`] records shares this home created.
//! This module records the opposite direction, plus the global set of session
//! keys that must not be pushed back to a library remote.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

use crate::workspace;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachedCapability {
    pub remote: String,
    pub scope: String,
    pub sessions: Vec<(String, String)>,
}

fn state_path(id: &str) -> Result<PathBuf> {
    ensure!(
        !id.is_empty() && id != "." && id != ".." && !id.contains('/') && !id.contains('\\'),
        "invalid capability id `{id}`"
    );
    Ok(workspace::home_dir()
        .join("caps")
        .join(format!("{id}.toml")))
}

fn sessions_path() -> PathBuf {
    workspace::home_dir().join("attached-sessions.json")
}

pub fn load(id: &str) -> Result<AttachedCapability> {
    let path = state_path(id)?;
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("capability `{id}` is not attached"))?;
    toml::from_str(&text).context("Failed to read attached capability")
}

pub fn list() -> Result<Vec<(String, AttachedCapability)>> {
    let directory = workspace::home_dir().join("caps");
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("Failed to read {}", directory.display()));
        }
    };
    let mut attached = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("Failed to read {}", directory.display()))?;
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("toml") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        attached.push((id.to_string(), load(id)?));
    }
    attached.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(attached)
}

pub fn attached_remote(id: &str) -> Result<Option<String>> {
    if state_path(id)?.exists() {
        Ok(Some(load(id)?.remote))
    } else {
        Ok(None)
    }
}

pub fn forget(id: &str) {
    if let Ok(path) = state_path(id) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn write(id: &str, attached: &AttachedCapability) -> Result<()> {
    let path = state_path(id)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    std::fs::write(&path, toml::to_string(attached)?)
        .with_context(|| format!("Failed to write {}", path.display()))
}

pub fn load_sessions() -> Result<BTreeSet<(String, String)>> {
    let path = sessions_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeSet::new());
        }
        Err(error) => {
            return Err(error).with_context(|| format!("Failed to read {}", path.display()));
        }
    };
    serde_json::from_str(&text).with_context(|| format!("Failed to parse {}", path.display()))
}

pub fn record_sessions(sessions: &[(String, String)]) -> Result<()> {
    let path = sessions_path();
    let mut known = load_sessions()?;
    known.extend(sessions.iter().cloned());
    let entries: Vec<serde_json::Value> = known
        .iter()
        .map(|(provider, session_id)| serde_json::json!([provider, session_id]))
        .collect();
    std::fs::write(&path, serde_json::to_string_pretty(&entries)?)
        .with_context(|| format!("Failed to write {}", path.display()))
}
