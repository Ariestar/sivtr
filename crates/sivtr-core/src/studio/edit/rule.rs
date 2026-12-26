//! Structural rule filtering for [`Edit::Filter`](super::Edit::Filter).
//!
//! Rules inspect the derived item JSON without understanding provider
//! payloads. A rule field that is absent from an item simply does not match;
//! only malformed rule definitions are errors.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Item;

/// Conjunctive structural rule. Every present field must match.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Item provenance kind: `event` or `record`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Event `kind` field or any record part `kind` (e.g. `message`,
    /// `tool_call`, `action`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_kind: Option<String>,
    /// Session event `role` or any record part `role`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Event `status`, record outcome, or any record part `status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Minimum serialized JSON size of the item value, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_bytes: Option<u64>,
    /// Maximum serialized JSON size of the item value, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

impl Rule {
    /// Reject an empty discriminator or an impossible size interval.
    pub fn validate(&self) -> Result<()> {
        if let Some(kind) = self.kind.as_deref() {
            if !matches!(kind, "event" | "record") {
                bail!("rule `kind` must be `event` or `record`, got `{kind}`");
            }
        }
        for (name, value) in [
            ("part_kind", &self.part_kind),
            ("role", &self.role),
            ("status", &self.status),
        ] {
            if value.as_deref().is_some_and(str::is_empty) {
                bail!("rule `{name}` must not be empty");
            }
        }
        if let (Some(min), Some(max)) = (self.min_bytes, self.max_bytes) {
            if min > max {
                bail!("rule `min_bytes` ({min}) must not exceed `max_bytes` ({max})");
            }
        }
        Ok(())
    }

    pub(crate) fn matches(&self, item: &Item) -> bool {
        if let Some(kind) = self.kind.as_deref() {
            if item.kind.as_str() != kind {
                return false;
            }
        }
        if let Some(part_kind) = self.part_kind.as_deref() {
            if !matches_part_kind(item, part_kind) {
                return false;
            }
        }
        if let Some(role) = self.role.as_deref() {
            if !matches_role(item, role) {
                return false;
            }
        }
        if let Some(status) = self.status.as_deref() {
            if !matches_status(item, status) {
                return false;
            }
        }
        let bytes = item.value.to_string().len() as u64;
        if self.min_bytes.is_some_and(|min| bytes < min) {
            return false;
        }
        if self.max_bytes.is_some_and(|max| bytes > max) {
            return false;
        }
        true
    }
}

fn parts(value: &Value) -> &[Value] {
    match value.get("parts").and_then(Value::as_array) {
        Some(parts) => parts.as_slice(),
        None => &[],
    }
}

fn matches_part_kind(item: &Item, expected: &str) -> bool {
    if item.value.get("kind").and_then(Value::as_str) == Some(expected) {
        return true;
    }
    parts(&item.value)
        .iter()
        .any(|part| part.get("kind").and_then(Value::as_str) == Some(expected))
}

fn matches_role(item: &Item, expected: &str) -> bool {
    item.value.get("role").and_then(Value::as_str) == Some(expected)
        || parts(&item.value)
            .iter()
            .any(|part| part.get("role").and_then(Value::as_str) == Some(expected))
}

fn matches_status(item: &Item, expected: &str) -> bool {
    if item.value.get("status").and_then(Value::as_str) == Some(expected) {
        return true;
    }
    if item
        .value
        .pointer("/status/outcome")
        .and_then(Value::as_str)
        == Some(expected)
    {
        return true;
    }
    parts(&item.value)
        .iter()
        .any(|part| part.get("status").and_then(Value::as_str) == Some(expected))
}
