//! Session edit kernel.
//!
//! An [`Item`] is one body entry copied out of an immutable revision snapshot:
//! either a native session event or a captured `WorkRecord`. Its `source`,
//! `revision`, `index`, and `kind` fields are provenance. No edit rewrites
//! them; an edit only changes which items the selection keeps and/or the
//! derived `value` copies.
//!
//! Edits address the *current* selection with 1-based positions. They never
//! address `Item::index` directly: that field keeps the position inside the
//! original revision so a selection can be traced back after cuts, reorders,
//! and concatenation.
//!
//! [`apply`] is atomic. It validates the whole edit before touching the
//! selection, so an invalid position, JSON Pointer, or inserted item leaves
//! `items` unchanged. An `Item` is a working value, not a disclosure format;
//! callers must project the result before sharing or exporting it.

pub(super) mod pointer;
mod rule;
mod selection;

#[cfg(test)]
mod tests;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

pub use rule::Rule;
pub use selection::{
    concat, difference, intersect, select_all, select_indices, select_invert, select_range, split,
    union, Position,
};

/// Placeholder written by [`Edit::Mask`].
pub const MASK: &str = "[masked]";

/// One addressable body entry inside an immutable revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Canonical session id.
    pub source: String,
    /// Content hash of the source revision snapshot.
    pub revision: String,
    /// 1-based position inside the original revision, not the selection.
    pub index: u64,
    /// Body kind: `event` or `record`.
    pub kind: String,
    /// Immutable record-reference discriminator captured when the item was
    /// selected. Part selections of one record share source, revision, index,
    /// and kind, so this keeps them distinct without reading editable JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_ref: Option<String>,
    /// Original event / record JSON, or a derived value after an edit.
    pub value: Value,
}

impl Item {
    /// Reject an item that cannot be addressed or deduplicated.
    pub fn validate(&self) -> Result<()> {
        validate_item(self, "item")
    }

    /// Stable identity used by set operations: source, revision, original
    /// index, kind, and the immutable record-reference discriminator. Two
    /// entries with the same identity collapse in set operations but remain
    /// distinct positions in an ordered selection.
    pub fn position(&self) -> Position<'_> {
        Position {
            source: &self.source,
            revision: &self.revision,
            index: self.index,
            kind: &self.kind,
            record_ref: self.record_ref.as_deref(),
        }
    }
}

/// Validate every item in a selection.
pub fn validate_items(items: &[Item]) -> Result<()> {
    for (position, item) in items.iter().enumerate() {
        validate_item(
            item,
            &format!("item at selection position {}", position + 1),
        )?;
    }
    Ok(())
}

fn validate_item(item: &Item, context: &str) -> Result<()> {
    if item.source.is_empty() {
        bail!("{context} has an empty source");
    }
    if item.revision.is_empty() {
        bail!("{context} has an empty revision");
    }
    if item.index == 0 {
        bail!("{context} has index 0; original indices are 1-based");
    }
    match item.kind.as_str() {
        "event" | "record" => Ok(()),
        other => bail!("{context} has unknown kind `{other}`; expected `event` or `record`"),
    }
}

/// One `{action, ...}` edit over the current selection.
///
/// Positions are 1-based positions in that selection. An [`Edit`] can be
/// built directly or parsed from JSON with [`Edit::from_json`] /
/// `serde_json::from_value`; parsing rejects unknown actions and fields.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Edit {
    /// Keep only the named positions, preserving their existing order.
    Keep { indices: Vec<u64> },
    /// Drop the named positions.
    Exclude { indices: Vec<u64> },
    /// Reorder the whole selection; `indices` must be a permutation.
    Order { indices: Vec<u64> },
    /// Replace the value at a JSON Pointer with [`MASK`].
    Mask { index: u64, path: String },
    /// Replace the value at a JSON Pointer with a derived value.
    Replace {
        index: u64,
        path: String,
        value: Value,
    },
    /// Insert prepared items before a 1-based position (`len + 1` appends).
    Insert { at: u64, items: Vec<Item> },
    /// Keep a front / back / explicit range of the selection.
    Trim {
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        to: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        head: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        tail: Option<u64>,
    },
    /// Keep items matching every set rule field.
    Filter { rule: Rule },
}

impl Edit {
    /// Parse one edit object, rejecting unknown actions, fields, and invalid
    /// positions or pointers.
    pub fn from_json(value: Value) -> Result<Self> {
        let Value::Object(mut fields) = value else {
            bail!("an edit must be a JSON object with an `action` field");
        };
        let action = match fields.remove("action") {
            Some(Value::String(action)) => action,
            Some(_) => bail!("edit `action` must be a string"),
            None => bail!("edit is missing the `action` field"),
        };
        match action.as_str() {
            "keep" => Ok(Self::Keep {
                indices: take_indices(&mut fields, &action)?,
            }),
            "exclude" => Ok(Self::Exclude {
                indices: take_indices(&mut fields, &action)?,
            }),
            "order" => Ok(Self::Order {
                indices: take_indices(&mut fields, &action)?,
            }),
            "mask" => {
                let index = take_position(&mut fields, "index", &action)?;
                let path = take_string(&mut fields, "path", &action)?;
                pointer::validate(&path, false)?;
                reject_extra(&fields, &action)?;
                Ok(Self::Mask { index, path })
            }
            "replace" => {
                let index = take_position(&mut fields, "index", &action)?;
                let path = take_string(&mut fields, "path", &action)?;
                pointer::validate(&path, true)?;
                let value = take(&mut fields, "value", &action)?;
                reject_extra(&fields, &action)?;
                Ok(Self::Replace { index, path, value })
            }
            "insert" => {
                let at = take_position(&mut fields, "at", &action)?;
                let value = take(&mut fields, "items", &action)?;
                let items: Vec<Item> = serde_json::from_value(value)
                    .context("edit field `items` must be an array of Items")?;
                for (offset, item) in items.iter().enumerate() {
                    validate_item(item, &format!("inserted item {}", offset + 1))?;
                }
                reject_extra(&fields, &action)?;
                Ok(Self::Insert { at, items })
            }
            "trim" => {
                let from = take_optional_u64(&mut fields, "from", &action, false)?;
                let to = take_optional_u64(&mut fields, "to", &action, false)?;
                let head = take_optional_u64(&mut fields, "head", &action, true)?;
                let tail = take_optional_u64(&mut fields, "tail", &action, true)?;
                reject_extra(&fields, &action)?;
                match (from, to, head, tail) {
                    (Some(from), Some(to), None, None) => {
                        if from > to {
                            bail!("trim `from` ({from}) must not exceed `to` ({to})");
                        }
                    }
                    (None, None, Some(_), None) | (None, None, None, Some(_)) => {}
                    _ => bail!("trim needs either `from` + `to` or exactly one of `head` / `tail`"),
                }
                Ok(Self::Trim {
                    from,
                    to,
                    head,
                    tail,
                })
            }
            "filter" => {
                let value = take(&mut fields, "rule", &action)?;
                let rule: Rule = serde_json::from_value(value)
                    .context("invalid `rule` for edit action `filter`")?;
                rule.validate()?;
                reject_extra(&fields, &action)?;
                Ok(Self::Filter { rule })
            }
            other => bail!(
                "unknown edit action `{other}`; expected one of: keep, exclude, order, mask, replace, insert, trim, filter"
            ),
        }
    }
}

impl<'de> Deserialize<'de> for Edit {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Edit::from_json(value).map_err(<D::Error as serde::de::Error>::custom)
    }
}

/// Apply one edit to the current selection.
///
/// Every edit is atomic: on error `items` is untouched. Provenance fields
/// (`source`, `revision`, `index`, `kind`, `record_ref`) are never rewritten;
/// only the selected positions and derived `value` copies change.
pub fn apply(items: &mut Vec<Item>, edit: Edit) -> Result<()> {
    validate_items(items)?;
    let next = match edit {
        Edit::Keep { indices } => {
            let keep = position_mask(items.len(), &indices)?;
            let mut kept = Vec::with_capacity(items.len());
            for (item, keep) in items.iter().zip(keep) {
                if keep {
                    kept.push(item.clone());
                }
            }
            kept
        }
        Edit::Exclude { indices } => {
            let drop = position_mask(items.len(), &indices)?;
            let mut kept = Vec::with_capacity(items.len());
            for (item, drop) in items.iter().zip(drop) {
                if !drop {
                    kept.push(item.clone());
                }
            }
            kept
        }
        Edit::Order { indices } => {
            if indices.len() != items.len() {
                bail!(
                    "order must contain every current position exactly once: selection has {}, order has {}",
                    items.len(),
                    indices.len()
                );
            }
            let mut seen = vec![false; items.len()];
            let mut ordered = Vec::with_capacity(items.len());
            for index in indices {
                let position = resolve_position(index, items.len())?;
                if seen[position] {
                    bail!("order repeats position {index}; each position must appear exactly once");
                }
                seen[position] = true;
                ordered.push(items[position].clone());
            }
            ordered
        }
        Edit::Mask { index, path } => {
            let position = resolve_position(index, items.len())?;
            pointer::validate(&path, false)?;
            let provenance = format!(
                "source `{}`, revision `{}`, index {}",
                items[position].source, items[position].revision, items[position].index
            );
            let mut edited = items.clone();
            let target =
                pointer::resolve_mut(&mut edited[position].value, &path).with_context(|| {
                    format!("cannot mask `{path}` at edit position {index} ({provenance})")
                })?;
            *target = Value::String(MASK.to_string());
            edited
        }
        Edit::Replace { index, path, value } => {
            let position = resolve_position(index, items.len())?;
            let provenance = format!(
                "source `{}`, revision `{}`, index {}",
                items[position].source, items[position].revision, items[position].index
            );
            let mut edited = items.clone();
            let target =
                pointer::resolve_mut(&mut edited[position].value, &path).with_context(|| {
                    format!("cannot replace `{path}` at edit position {index} ({provenance})")
                })?;
            *target = value;
            edited
        }
        Edit::Insert {
            at,
            items: inserted,
        } => {
            let position = insertion_position(at, items.len())?;
            for (offset, item) in inserted.iter().enumerate() {
                validate_item(item, &format!("inserted item {}", offset + 1))?;
            }
            let mut next = Vec::with_capacity(items.len() + inserted.len());
            next.extend_from_slice(&items[..position]);
            next.extend(inserted);
            next.extend_from_slice(&items[position..]);
            next
        }
        Edit::Trim {
            from,
            to,
            head,
            tail,
        } => {
            let (start, end) = trim_bounds(items.len(), from, to, head, tail)?;
            items[start..end].to_vec()
        }
        Edit::Filter { rule } => {
            rule.validate()?;
            items
                .iter()
                .filter(|item| rule.matches(item))
                .cloned()
                .collect()
        }
    };
    items.clear();
    items.extend(next);
    Ok(())
}

/// Apply one edit to a caller-owned working selection.
///
/// `Mask` and `Replace` mutate the addressed value in place after validation
/// instead of cloning the whole selection. The other actions delegate to
/// [`apply`]. Callers must discard the selection if the surrounding request
/// fails; [`apply`] remains the atomic entry point for a live selection.
#[cfg(test)]
pub(crate) fn apply_in_place(items: &mut Vec<Item>, edit: Edit) -> Result<()> {
    validate_items(items)?;
    match edit {
        Edit::Mask { index, path } => {
            let position = resolve_position(index, items.len())?;
            pointer::validate(&path, false)?;
            let provenance = format!(
                "source `{}`, revision `{}`, index {}",
                items[position].source, items[position].revision, items[position].index
            );
            let target =
                pointer::resolve_mut(&mut items[position].value, &path).with_context(|| {
                    format!("cannot mask `{path}` at edit position {index} ({provenance})")
                })?;
            *target = Value::String(MASK.to_string());
            Ok(())
        }
        Edit::Replace { index, path, value } => {
            let position = resolve_position(index, items.len())?;
            let provenance = format!(
                "source `{}`, revision `{}`, index {}",
                items[position].source, items[position].revision, items[position].index
            );
            let target =
                pointer::resolve_mut(&mut items[position].value, &path).with_context(|| {
                    format!("cannot replace `{path}` at edit position {index} ({provenance})")
                })?;
            *target = value;
            Ok(())
        }
        other => apply(items, other),
    }
}

/// Apply an ordered batch of edits as one atomic unit.
///
/// Edits run in order; each edit's positions are relative to the selection
/// produced by the previous edit. The batch runs against a staged copy, so
/// the first failure leaves `items` unchanged even when earlier edits in the
/// batch succeeded. Use this for the `{op: "edit", edits: [...]}` envelope.
pub fn apply_all(items: &mut Vec<Item>, edits: impl IntoIterator<Item = Edit>) -> Result<()> {
    let mut staged = items.clone();
    for edit in edits {
        apply(&mut staged, edit)?;
    }
    items.clear();
    items.extend(staged);
    Ok(())
}

fn resolve_position(index: u64, len: usize) -> Result<usize> {
    if index == 0 {
        bail!("edit position 0 is invalid; positions are 1-based");
    }
    let position = usize::try_from(index)
        .ok()
        .and_then(|value| value.checked_sub(1))
        .filter(|position| *position < len);
    position.with_context(|| {
        format!("edit position {index} is out of range for a selection of {len} item(s)")
    })
}

fn position_mask(len: usize, indices: &[u64]) -> Result<Vec<bool>> {
    let mut mask = vec![false; len];
    for &index in indices {
        mask[resolve_position(index, len)?] = true;
    }
    Ok(mask)
}

fn insertion_position(at: u64, len: usize) -> Result<usize> {
    if at == 0 {
        bail!("insert position 0 is invalid; positions are 1-based");
    }
    let position = usize::try_from(at)
        .ok()
        .and_then(|value| value.checked_sub(1))
        .filter(|position| *position <= len);
    position.with_context(|| {
        format!(
            "insert position {at} is out of range for a selection of {len} item(s); expected 1..={}",
            len + 1
        )
    })
}

fn trim_bounds(
    len: usize,
    from: Option<u64>,
    to: Option<u64>,
    head: Option<u64>,
    tail: Option<u64>,
) -> Result<(usize, usize)> {
    match (from, to, head, tail) {
        (Some(from), Some(to), None, None) => {
            if from > to {
                bail!("trim `from` ({from}) must not exceed `to` ({to})");
            }
            let start = resolve_position(from, len)?;
            let end = resolve_position(to, len)? + 1;
            Ok((start, end))
        }
        (None, None, Some(head), None) => {
            let count = usize::try_from(head).context("trim `head` is too large")?;
            if count > len {
                bail!("trim `head` ({head}) exceeds the selection length ({len})");
            }
            Ok((0, count))
        }
        (None, None, None, Some(tail)) => {
            let count = usize::try_from(tail).context("trim `tail` is too large")?;
            if count > len {
                bail!("trim `tail` ({tail}) exceeds the selection length ({len})");
            }
            Ok((len - count, len))
        }
        _ => bail!("trim needs either `from` + `to` or exactly one of `head` / `tail`"),
    }
}

fn take(fields: &mut Map<String, Value>, key: &str, action: &str) -> Result<Value> {
    fields
        .remove(key)
        .with_context(|| format!("edit action `{action}` is missing `{key}`"))
}

fn take_string(fields: &mut Map<String, Value>, key: &str, action: &str) -> Result<String> {
    match take(fields, key, action)? {
        Value::String(value) => Ok(value),
        _ => bail!("edit field `{key}` for action `{action}` must be a string"),
    }
}

fn take_position(fields: &mut Map<String, Value>, key: &str, action: &str) -> Result<u64> {
    let value = take(fields, key, action)?;
    u64_value(value, key, action, false)
}

fn take_optional_u64(
    fields: &mut Map<String, Value>,
    key: &str,
    action: &str,
    allow_zero: bool,
) -> Result<Option<u64>> {
    match fields.remove(key) {
        Some(value) => Ok(Some(u64_value(value, key, action, allow_zero)?)),
        None => Ok(None),
    }
}

fn take_indices(fields: &mut Map<String, Value>, action: &str) -> Result<Vec<u64>> {
    let value = take(fields, "indices", action)?;
    let array = value
        .as_array()
        .with_context(|| format!("edit field `indices` for action `{action}` must be an array"))?;
    let mut indices = Vec::with_capacity(array.len());
    for entry in array {
        let index = entry.as_u64().with_context(|| {
            format!("edit field `indices` for action `{action}` must contain 1-based integers")
        })?;
        if index == 0 {
            bail!(
                "edit field `indices` for action `{action}` is 1-based; 0 is not a valid position"
            );
        }
        indices.push(index);
    }
    reject_extra(fields, action)?;
    Ok(indices)
}

fn u64_value(value: Value, key: &str, action: &str, allow_zero: bool) -> Result<u64> {
    let number = value.as_u64().with_context(|| {
        format!("edit field `{key}` for action `{action}` must be a non-negative integer")
    })?;
    if !allow_zero && number == 0 {
        bail!("edit field `{key}` for action `{action}` is 1-based; 0 is not a valid position");
    }
    Ok(number)
}

fn reject_extra(fields: &Map<String, Value>, action: &str) -> Result<()> {
    if let Some(key) = fields.keys().next() {
        bail!("unknown field `{key}` for edit action `{action}`");
    }
    Ok(())
}
