//! Strict RFC 6901 JSON Pointer resolution for derived edits.
//!
//! `serde_json::Value::pointer_mut` silently accepts non-canonical escapes and
//! cannot describe why a path is missing. Edits need actionable failures, so
//! this module validates and resolves one token at a time.

use anyhow::{bail, Context, Result};
use serde_json::Value;

/// Reject malformed pointers before the edit runs. `allow_root` accepts the
/// empty pointer, which addresses the whole document.
pub(crate) fn validate(path: &str, allow_root: bool) -> Result<()> {
    if path.is_empty() {
        if allow_root {
            return Ok(());
        }
        bail!("`path` must address a field inside the item; an empty JSON Pointer is not allowed");
    }
    if !path.starts_with('/') {
        bail!("JSON Pointer `{path}` must be empty or start with '/'");
    }
    for token in path.split('/').skip(1) {
        unescape(token).with_context(|| format!("invalid JSON Pointer `{path}`"))?;
    }
    Ok(())
}

/// Resolve a mutable reference to the value addressed by `path`.
pub(crate) fn resolve_mut<'a>(value: &'a mut Value, path: &str) -> Result<&'a mut Value> {
    validate(path, true)?;
    if path.is_empty() {
        return Ok(value);
    }

    let mut current = value;
    let mut traversed = String::new();
    for raw in path.split('/').skip(1) {
        let token = unescape(raw).with_context(|| format!("invalid JSON Pointer `{path}`"))?;
        traversed.push('/');
        traversed.push_str(raw);
        current = match current {
            Value::Object(fields) => fields.get_mut(&token).with_context(|| {
                format!("JSON Pointer `{path}` does not resolve: no field at `{traversed}`")
            })?,
            Value::Array(items) => {
                let index = array_index(&token).with_context(|| {
                    format!("JSON Pointer `{path}` does not resolve: `{raw}` is not an array index")
                })?;
                items.get_mut(index).with_context(|| {
                    format!(
                        "JSON Pointer `{path}` does not resolve: index {index} is out of range at `{traversed}`"
                    )
                })?
            }
            _ => bail!(
                "JSON Pointer `{path}` does not resolve: the parent of `{traversed}` is not an object or array"
            ),
        };
    }
    Ok(current)
}

pub(crate) fn unescape(token: &str) -> Result<String> {
    let mut result = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(character) = chars.next() {
        if character != '~' {
            result.push(character);
            continue;
        }
        match chars.next() {
            Some('0') => result.push('~'),
            Some('1') => result.push('/'),
            Some(other) => bail!("invalid `~{other}` escape"),
            None => bail!("trailing `~` escape"),
        }
    }
    Ok(result)
}

fn array_index(token: &str) -> Result<usize> {
    if token.is_empty() {
        bail!("empty array index");
    }
    if token.len() > 1 && token.starts_with('0') {
        bail!("array index `{token}` must not have leading zeros");
    }
    if !token.bytes().all(|byte| byte.is_ascii_digit()) {
        bail!("array index `{token}` must be decimal digits");
    }
    token.parse::<usize>().context("array index is too large")
}
