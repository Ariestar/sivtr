//! Session Studio bridge for the workspace picker.
//!
//! The picker hands over a frozen WorkSet selection or the focused session;
//! this module builds the `studio` JSON envelope, runs it against the local
//! archive, and validates the response shape. Remote mounts never reach here:
//! the picker rejects them before dispatch (studio edits local history only).

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use sivtr_core::record::WorkRef;
use sivtr_core::studio;

/// What a save freezes: marked WorkSet anchors, or one whole session.
pub(crate) enum StudioTarget {
    /// WorkRef anchors from the picker's WorkSet selection.
    Selection(Vec<WorkRef>),
    /// The focused session's canonical id, captured whole.
    Session(String),
}

/// A saved revision and how many items it froze.
pub(crate) struct SavedRevision {
    pub(crate) revision: String,
    pub(crate) item_count: usize,
}

#[derive(Deserialize)]
struct RevisionResponse {
    revision: String,
    items: Vec<Value>,
}

#[derive(Deserialize)]
struct ForkResponse {
    session_id: String,
}

/// Save the target as one named, frozen revision.
pub(crate) fn save(
    conn: &rusqlite::Connection,
    target: &StudioTarget,
    name: &str,
) -> Result<SavedRevision> {
    let request = match target {
        StudioTarget::Selection(refs) => selection_request(refs, name)?,
        StudioTarget::Session(source) => capture_request(source, name)?,
    };
    let response = studio::execute(conn, request).context("Failed to save the work version")?;
    let response: RevisionResponse =
        serde_json::from_value(response).context("studio returned an invalid revision payload")?;
    anyhow::ensure!(
        !response.revision.trim().is_empty(),
        "studio returned an empty revision"
    );
    Ok(SavedRevision {
        revision: response.revision,
        item_count: response.items.len(),
    })
}

/// Fork a saved revision into a new session.
pub(crate) fn fork(conn: &rusqlite::Connection, revision: &str) -> Result<String> {
    let response = studio::execute(conn, fork_request(revision)?)
        .context("Failed to fork the work version")?;
    let response: ForkResponse =
        serde_json::from_value(response).context("studio returned an invalid fork payload")?;
    anyhow::ensure!(
        !response.session_id.trim().is_empty(),
        "studio returned an empty session id"
    );
    Ok(response.session_id)
}

fn selection_request(refs: &[WorkRef], name: &str) -> Result<Value> {
    anyhow::ensure!(
        !refs.is_empty(),
        "the selection is empty; mark dialogues or blocks first"
    );
    anyhow::ensure!(
        refs.iter().all(|reference| reference.is_local()),
        "mounted remote selections cannot be saved; run it on the owning device"
    );
    let name = validate_name(name)?;
    let refs: Vec<String> = refs.iter().map(ToString::to_string).collect();
    Ok(json!({
        "op": "selection",
        "refs": refs,
        "name": name,
    }))
}

fn capture_request(source: &str, name: &str) -> Result<Value> {
    let source = source.trim();
    anyhow::ensure!(!source.is_empty(), "no session selected");
    let name = validate_name(name)?;
    Ok(json!({
        "op": "capture",
        "source": source,
        "name": name,
    }))
}

fn fork_request(revision: &str) -> Result<Value> {
    let revision = revision.trim();
    anyhow::ensure!(!revision.is_empty(), "no revision selected");
    Ok(json!({
        "op": "fork",
        "revision": revision,
    }))
}

fn validate_name(name: &str) -> Result<&str> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "work version name is empty");
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_request_uses_display_refs() {
        let refs = vec![
            WorkRef::terminal("alpha", 2),
            WorkRef::terminal("alpha", 2).with_part(1),
        ];
        let request = selection_request(&refs, "  pinned  ").expect("selection request");
        assert_eq!(request["op"], "selection");
        assert_eq!(request["name"], "pinned");
        assert_eq!(request["refs"][0], refs[0].to_string());
        assert_eq!(request["refs"][1], refs[1].to_string());
    }

    #[test]
    fn capture_request_names_the_canonical_source() {
        let request = capture_request("  canonical-id  ", "v1").expect("capture request");
        assert_eq!(request["op"], "capture");
        assert_eq!(request["source"], "canonical-id");
        assert_eq!(request["name"], "v1");
    }

    #[test]
    fn studio_requests_reject_empty_input() {
        assert!(selection_request(&[], "name").is_err());
        assert!(selection_request(&[WorkRef::terminal("alpha", 1)], "  ").is_err());
        assert!(capture_request("  ", "name").is_err());
        assert!(fork_request("  ").is_err());
    }
}
