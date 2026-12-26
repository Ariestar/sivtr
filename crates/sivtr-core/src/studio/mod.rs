//! Shared content-addressed revision/cell/blob/attachment engine reused by the
//! Thread model, disclosure projection and cloud replication internals.
//!
//! The old Studio command surface was removed; Thread is the only product
//! model. Modules here expose engine primitives only.

pub mod disclose;
pub mod edit;
pub(crate) mod field;
pub(crate) mod store;

use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{Map, Value};

/// Split an internal `{op, ...}` request map for engine adapters.
pub(crate) fn split_request(request: Value) -> Result<(String, Map<String, Value>)> {
    let Value::Object(mut fields) = request else {
        anyhow::bail!("request must be a JSON object with an `op` field");
    };
    let op = match fields.remove("op") {
        Some(Value::String(op)) => op,
        Some(_) => anyhow::bail!("`op` must be a string"),
        None => anyhow::bail!("request is missing the `op` field"),
    };
    Ok((op, fields))
}

pub(crate) fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn require_sha256(value: &str, field: &str) -> Result<()> {
    ensure!(
        is_sha256_hex(value),
        "{field} must be a 64-character lowercase hex SHA-256 hash"
    );
    Ok(())
}

pub(crate) fn validate_text(
    value: &str,
    field: &str,
    max_bytes: usize,
    context: &str,
) -> Result<()> {
    ensure!(
        !value.trim().is_empty(),
        "{context} {field} must not be empty"
    );
    ensure!(
        value.len() <= max_bytes,
        "{context} {field} is too long ({} bytes, over the {max_bytes} byte limit)",
        value.len()
    );
    ensure!(
        !value.chars().any(char::is_control),
        "{context} {field} contains control characters"
    );
    Ok(())
}

pub(crate) fn validate_attachment_name(value: &str, context: &str) -> Result<()> {
    validate_text(value, "attachment `name`", 255, context)?;
    ensure!(
        !value.contains('/') && !value.contains('\\'),
        "{context} attachment `name` must be a single path component"
    );
    ensure!(
        value != "." && value != "..",
        "{context} attachment `name` must not be a relative path"
    );
    ensure!(
        !value.contains(':'),
        "{context} attachment `name` must not contain a drive or stream separator"
    );
    Ok(())
}

pub(crate) fn validate_typed_item(item: &edit::Item) -> Result<()> {
    match item.kind.as_str() {
        "event" => {
            crate::session::SessionEvent::deserialize(&item.value)
                .context("edited event does not match the typed event schema")?;
        }
        "record" => {
            crate::record::WorkRecord::deserialize(&item.value)
                .context("edited record does not match the typed record schema")?;
        }
        _ => {}
    }
    Ok(())
}
