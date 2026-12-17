//! Ordered selections and set operations over [`Item`]s.
//!
//! Selection helpers follow the same 1-based, current-selection convention as
//! [`Edit`](super::Edit): positions address the current order, and the
//! returned items keep their original provenance.
//!
//! Set operations deduplicate by [`Item::position`] (source, revision,
//! original index, kind). [`concat`] is the ordered exception: it keeps the
//! order and every repeated entry so a merged transcript can intentionally
//! contain the same body twice.

use std::collections::HashSet;

use anyhow::{bail, Context, Result};

use super::{resolve_position, Item};

/// Stable identity of one body entry across selections and revisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position<'a> {
    pub source: &'a str,
    pub revision: &'a str,
    pub index: u64,
    pub kind: &'a str,
    pub record_ref: Option<&'a str>,
}

/// Every position of the selection, in order.
pub fn select_all(items: &[Item]) -> Vec<Item> {
    items.to_vec()
}

/// Positions `start..=end`, both 1-based and inclusive.
pub fn select_range(items: &[Item], start: u64, end: u64) -> Result<Vec<Item>> {
    let first = resolve_position(start, items.len())?;
    let last = resolve_position(end, items.len())?;
    if first > last {
        bail!("selection range {start}..={end} is reversed");
    }
    Ok(items[first..=last].to_vec())
}

/// Discontinuous selection. The requested order is preserved; repeated
/// positions are returned once.
pub fn select_indices(items: &[Item], indices: &[u64]) -> Result<Vec<Item>> {
    let mut seen = HashSet::new();
    let mut selected = Vec::with_capacity(indices.len());
    for &index in indices {
        let position = resolve_position(index, items.len())?;
        if seen.insert(position) {
            selected.push(items[position].clone());
        }
    }
    Ok(selected)
}

/// The complement of `indices`, in the selection's existing order.
pub fn select_invert(items: &[Item], indices: &[u64]) -> Result<Vec<Item>> {
    let mut drop = vec![false; items.len()];
    for &index in indices {
        drop[resolve_position(index, items.len())?] = true;
    }
    let mut selected = Vec::with_capacity(items.len());
    for (item, drop) in items.iter().zip(drop) {
        if !drop {
            selected.push(item.clone());
        }
    }
    Ok(selected)
}

/// Cut the selection before the 1-based position `at`.
///
/// `at` may be `items.len() + 1` so the right half can be empty; `at = 1`
/// makes the left half empty.
pub fn split(items: &[Item], at: u64) -> Result<(Vec<Item>, Vec<Item>)> {
    let boundary = split_boundary(items.len(), at)?;
    Ok((items[..boundary].to_vec(), items[boundary..].to_vec()))
}

fn split_boundary(len: usize, at: u64) -> Result<usize> {
    if at == 0 {
        bail!("split position 0 is invalid; positions are 1-based");
    }
    let boundary = usize::try_from(at - 1)
        .ok()
        .filter(|boundary| *boundary <= len);
    boundary.with_context(|| {
        format!(
            "split position {at} is out of range for a selection of {len} item(s); expected 1..={}",
            len + 1
        )
    })
}

/// Ordered concatenation: source order is kept and repeated entries survive.
pub fn concat(groups: &[Vec<Item>]) -> Vec<Item> {
    groups.iter().flatten().cloned().collect()
}

/// Stable-position union. The left side wins order and duplicate collisions.
pub fn union(left: &[Item], right: &[Item]) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut merged = Vec::with_capacity(left.len() + right.len());
    for item in left.iter().chain(right) {
        if seen.insert(item.position()) {
            merged.push(item.clone());
        }
    }
    merged
}

/// Stable-position intersection in left-side order, deduplicated.
pub fn intersect(left: &[Item], right: &[Item]) -> Vec<Item> {
    let right_positions: HashSet<Position<'_>> = right.iter().map(|item| item.position()).collect();
    let mut seen = HashSet::new();
    left.iter()
        .filter(|item| {
            let position = item.position();
            right_positions.contains(&position) && seen.insert(position)
        })
        .cloned()
        .collect()
}

/// Left-side entries whose stable position is absent from the right side,
/// in left-side order and deduplicated.
pub fn difference(left: &[Item], right: &[Item]) -> Vec<Item> {
    let right_positions: HashSet<Position<'_>> = right.iter().map(|item| item.position()).collect();
    let mut seen = HashSet::new();
    left.iter()
        .filter(|item| {
            let position = item.position();
            !right_positions.contains(&position) && seen.insert(position)
        })
        .cloned()
        .collect()
}
