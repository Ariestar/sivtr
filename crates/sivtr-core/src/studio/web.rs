//! Trusted local Web-protocol adapter for Session Studio.
//!
//! The NSH desktop console reaches the daemon over the same-user local control
//! channel (`LocalRequest::Studio`). This is the single local dispatcher: it
//! owns one fixed operation allowlist and per-operation field allowlist that
//! cover interactive Studio operations, reversible `library_restore`, field
//! protection, attachment management, and branch operations (workspace
//! restore stays unavailable here). MCP keeps calling [`super::interactive`]
//! directly and cannot reach library writes, field protection,
//! attachments, workspace restore, network, launch, or publishing operations.
//! Remote transports have no Studio request variant. The field key is
//! forwarded only to the existing `field_encrypt`/`field_decrypt`
//! implementation and is never stored, logged, or echoed here.
//!
//! `branch_merge` on the local surface is preview-first: a preview request is
//! side-effect free, and an apply must carry the matching `preview_revision`
//! from that preview. The dispatcher re-runs the preview and returns a
//! conflict when it no longer matches, then executes the apply with its named
//! head CAS intact.

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use serde_json::{Map, Value};

use super::execute as execute_core;

/// Operations the local Web workbench may reach. This is an explicit
/// allowlist: `selection`, `set`, `insert`, `split`, `attachment_gc`,
/// `library_archive`/`trash`/`undo`/`history`, `workspace_*`, `drive_*`,
/// `replica_*`, `portable_*`, `share_*`, launch/continue, and network
/// operations are never reachable from the browser.
const WEB_OPS: &[&str] = &[
    "capture",
    "show",
    "edit",
    "views",
    "history",
    "undo",
    "redo",
    "compose",
    "fork",
    "disclose",
    "context",
    "inspect",
    "diff",
    "marks",
    "mark",
    "checkpoint",
    "checkpoints",
    "restore",
    "pinned",
    "library_list",
    "library_restore",
    "collection_list",
    "branch_graph",
    "branch_compare",
    "branch_merge",
    "branch_workspace",
    "field_hide",
    "field_encrypt",
    "field_decrypt",
    "attachment_list",
    "attachment_read",
    "attachment_verify",
    "attachment_refs",
    "attachment_attach",
    "attachment_detach",
];

fn web_fields(op: &str) -> Option<&'static [&'static str]> {
    Some(match op {
        "capture" => &["op", "source", "name", "expected"],
        "show" => &["op", "revision", "name", "expected"],
        "edit" => &["op", "revision", "edits", "name", "expected"],
        "views" => &["op"],
        "history" => &["op", "name"],
        "undo" | "redo" => &["op", "name", "expected"],
        "compose" => &["op", "revisions", "name", "expected"],
        "fork" => &["op", "revision"],
        "disclose" => &["op", "revision", "include_attachments", "export"],
        "context" => &["op", "revision", "runtime", "budget_tokens"],
        "inspect" => &["op", "revision"],
        "diff" => &["op", "left", "right"],
        "marks" => &["op", "revision"],
        "mark" => &["op", "revision", "index", "kind", "label"],
        "checkpoint" => &["op", "name", "revision"],
        "checkpoints" => &["op"],
        "restore" => &["op", "checkpoint", "name"],
        "pinned" => &["op", "revision"],
        "library_list" => &["op", "state", "query", "limit", "offset"],
        "library_restore" => &["op", "sessions"],
        "collection_list" => &["op"],
        "branch_graph" => &["op", "branch", "revision"],
        "branch_compare" => &["op", "left", "right"],
        "branch_merge" => &["op", "base", "sources", "preview", "preview_revision"],
        "branch_workspace" => &["op", "action", "checkpoint", "target"],
        "field_hide" => &["op", "revision", "fields"],
        "field_encrypt" | "field_decrypt" => &["op", "revision", "fields", "key"],
        "attachment_list" => &["op", "revision"],
        "attachment_read" | "attachment_verify" => &["op", "hashes"],
        "attachment_refs" => &["op", "hash"],
        "attachment_attach" => &[
            "op",
            "revision",
            "media_type",
            "data",
            "name",
            "expected_hash",
            "source",
        ],
        "attachment_detach" => &["op", "revision", "index", "source"],
        _ => return None,
    })
}

fn execute_branch_merge(conn: &Connection, mut fields: Map<String, Value>) -> Result<Value> {
    let preview = fields
        .get("preview")
        .and_then(Value::as_bool)
        .context("branch_merge requires an explicit boolean `preview` field")?;
    if preview {
        anyhow::ensure!(
            !fields.contains_key("preview_revision"),
            "preview_revision is only accepted when applying a verified preview"
        );
        return execute_core(conn, Value::Object(fields));
    }
    let expected = fields
        .remove("preview_revision")
        .context("branch_merge apply requires preview_revision from a prior preview")?;
    let raw = expected
        .as_str()
        .context("preview_revision must be a 64-character lowercase hex revision")?;
    let expected_revision = raw.strip_prefix("revision:").unwrap_or(raw);
    anyhow::ensure!(
        super::is_sha256_hex(expected_revision),
        "preview_revision must be a 64-character lowercase hex revision"
    );
    let mut preview_fields = fields.clone();
    preview_fields.insert("preview".into(), Value::Bool(true));
    let preview_result = execute_core(conn, Value::Object(preview_fields))?;
    let actual = preview_result["revision"]
        .as_str()
        .context("branch_merge preview did not return a revision")?;
    anyhow::ensure!(
        actual == expected_revision,
        "branch_merge preview conflict: previewed revision {expected_revision} no longer matches the current preview revision {actual}; run preview again"
    );
    execute_core(conn, Value::Object(fields))
}

/// Execute one local Web Studio request.
///
/// # Errors
/// Rejects operations or fields outside the Web allowlists, stale branch
/// merge previews, and validation, conflict, storage, or operation errors.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let Value::Object(mut fields) = request else {
        bail!("studio request must be a JSON object with an `op` field");
    };
    let op = fields
        .get("op")
        .and_then(Value::as_str)
        .context("missing studio operation")?
        .to_owned();
    anyhow::ensure!(
        WEB_OPS.contains(&op.as_str()),
        "operation not available on this interface"
    );
    let allowed = web_fields(&op).context("operation not available on this interface")?;
    for key in fields.keys() {
        anyhow::ensure!(
            allowed.contains(&key.as_str()),
            "unsupported field `{key}` for Web studio operation `{op}`"
        );
    }
    match op.as_str() {
        "branch_merge" => execute_branch_merge(conn, fields),
        "branch_workspace" => {
            let action = fields
                .get("action")
                .and_then(Value::as_str)
                .context("branch_workspace requires an action")?;
            anyhow::ensure!(
                matches!(action, "link" | "unlink" | "list"),
                "branch_workspace action `{action}` is not available on this interface"
            );
            let mut result = execute_core(conn, Value::Object(fields))?;
            super::branch::project_interactive("branch_workspace", &mut result);
            Ok(result)
        }
        "branch_graph" => {
            fields.remove("preview_revision");
            let mut result = execute_core(conn, Value::Object(fields))?;
            super::branch::project_interactive("branch_graph", &mut result);
            Ok(result)
        }
        "context" => {
            anyhow::ensure!(
                fields.get("runtime").and_then(Value::as_str) == Some("rebuild"),
                "Web context previews require runtime `rebuild`"
            );
            execute_core(conn, Value::Object(fields))
        }
        "field_encrypt" | "field_decrypt" => {
            anyhow::ensure!(
                fields.get("key").is_some_and(Value::is_string),
                "field key must be a 64-character hexadecimal string"
            );
            execute_core(conn, Value::Object(fields))
        }
        _ => {
            fields.remove("preview_revision");
            execute_core(conn, Value::Object(fields))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::execute;
    use crate::session::attachment_hash;
    use crate::studio::{edit::Item, interactive, store};
    use rusqlite::Connection;
    use serde_json::{json, Value};

    const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    fn fixture() -> (Connection, String) {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        store::init(&conn).expect("studio tables");
        let items = vec![
            Item {
                source: "demo".into(),
                revision: "origin-demo".into(),
                index: 1,
                kind: "event".into(),
                record_ref: None,
                value: json!({"kind": "message", "role": "user", "text": "question", "at": null}),
            },
            Item {
                source: "demo".into(),
                revision: "origin-demo".into(),
                index: 2,
                kind: "event".into(),
                record_ref: None,
                value: json!({"kind": "message", "role": "assistant", "text": "answer", "at": null}),
            },
        ];
        let revision = store::save(&conn, &items).expect("seed revision");
        (conn, revision)
    }

    fn call(conn: &Connection, request: Value) -> Value {
        execute(conn, request).expect("valid web studio request")
    }

    #[test]
    fn interactive_clients_cannot_reach_field_or_attachment_management() {
        let (conn, _) = fixture();
        for op in [
            "field_hide",
            "field_encrypt",
            "field_decrypt",
            "attachment_list",
            "attachment_read",
            "attachment_verify",
            "attachment_refs",
            "attachment_attach",
            "attachment_detach",
        ] {
            let error = interactive(&conn, json!({"op": op})).expect_err("restricted operation");
            assert!(error.to_string().contains("not available"), "{op}: {error}");
        }
    }

    #[test]
    fn web_adapter_rejects_privileged_or_unknown_operations() {
        let (conn, _) = fixture();
        for op in [
            "continue",
            "retry",
            "replica_push",
            "replica_pull",
            "share_snapshot",
            "workspace_restore",
            "drive_status",
            "portable_export",
            "portable_import",
            "attachment_gc",
            "library_archive",
            "library_trash",
            "library_undo",
            "library_history",
            "selection",
            "set",
            "insert",
            "split",
        ] {
            let error = execute(&conn, json!({"op": op})).expect_err("restricted operation");
            assert!(error.to_string().contains("not available"), "{op}: {error}");
        }
        let error = execute(
            &conn,
            json!({"op": "branch_workspace", "action": "restore", "checkpoint": "ws", "target": "/tmp/x"}),
        )
        .expect_err("workspace restore via branch_workspace");
        assert!(error.to_string().contains("not available"), "{error}");
    }

    #[test]
    fn web_field_actions_derive_revisions_without_touching_or_echoing() {
        let (conn, base) = fixture();
        let hidden = call(
            &conn,
            json!({
                "op": "field_hide",
                "revision": base,
                "fields": [{"index": 1, "path": "/text"}]
            }),
        );
        assert_eq!(hidden["items"][0]["value"]["text"], "[hidden]");
        assert_ne!(hidden["revision"].as_str(), Some(base.as_str()));
        let original = call(&conn, json!({"op": "show", "revision": base}));
        assert_eq!(original["items"][0]["value"]["text"], "question");

        let encrypted = call(
            &conn,
            json!({
                "op": "field_encrypt",
                "revision": base,
                "fields": [{"index": 2, "path": "/text"}],
                "key": KEY
            }),
        );
        let envelope = encrypted["items"][1]["value"]["text"]
            .as_str()
            .expect("envelope");
        assert!(envelope.starts_with("sivtr-field-v1:"));
        assert!(!encrypted.to_string().contains(KEY));
        let encrypted_revision = encrypted["revision"].as_str().expect("revision");

        let decrypted = call(
            &conn,
            json!({
                "op": "field_decrypt",
                "revision": encrypted_revision,
                "fields": [{"index": 2, "path": "/text"}],
                "key": KEY
            }),
        );
        assert_eq!(decrypted["items"][1]["value"]["text"], "answer");
        assert_eq!(decrypted["revision"].as_str(), Some(base.as_str()));

        let bad_key = format!("secret-{}", "zz".repeat(31));
        let error = execute(
            &conn,
            json!({
                "op": "field_decrypt",
                "revision": encrypted_revision,
                "fields": [{"index": 2, "path": "/text"}],
                "key": bad_key
            }),
        )
        .expect_err("malformed key");
        assert!(!error.to_string().contains(&bad_key));

        let wrong = "ff".repeat(32);
        let error = execute(
            &conn,
            json!({
                "op": "field_decrypt",
                "revision": encrypted_revision,
                "fields": [{"index": 2, "path": "/text"}],
                "key": wrong
            }),
        )
        .expect_err("wrong key");
        assert!(!error.to_string().contains(&wrong));
        assert!(!error.to_string().contains(KEY));
    }

    #[test]
    fn web_attachment_management_lists_verifies_reads_refs_attaches_and_detaches() {
        let (conn, base) = fixture();
        let attached = call(
            &conn,
            json!({
                "op": "attachment_attach",
                "revision": base,
                "media_type": "image/png",
                "name": "shot.png",
                "data": "YWJj",
                "expected_hash": attachment_hash(b"abc")
            }),
        );
        let hash = attachment_hash(b"abc");
        let attached_revision = attached["revision"].as_str().expect("revision");
        assert_ne!(attached_revision, base);
        assert_eq!(attached["attachment"]["hash"], hash);
        assert_eq!(attached["attachment"]["bytes"], 3);

        let listed = call(
            &conn,
            json!({"op": "attachment_list", "revision": attached_revision}),
        );
        assert_eq!(listed["attachments"].as_array().expect("list").len(), 1);
        assert_eq!(listed["attachments"][0]["hash"], hash);
        assert_eq!(listed["total_bytes"], 3);

        let verified = call(&conn, json!({"op": "attachment_verify", "hashes": [hash]}));
        assert_eq!(verified["attachments"][0]["verified"].as_bool(), Some(true));
        assert_eq!(verified["total_bytes"], 3);

        let read = call(&conn, json!({"op": "attachment_read", "hashes": [hash]}));
        assert_eq!(read["attachments"][0]["data"], "YWJj");

        let refs = call(&conn, json!({"op": "attachment_refs", "hash": hash}));
        assert_eq!(refs["count"], 1);
        assert_eq!(refs["refs"][0]["revision"], attached_revision);

        let detach_index = attached["attachment"]["index"].as_u64().expect("index");
        let detached = call(
            &conn,
            json!({
                "op": "attachment_detach",
                "revision": attached_revision,
                "index": detach_index,
                "source": "demo"
            }),
        );
        assert_ne!(detached["revision"].as_str(), Some(attached_revision));
        assert_eq!(detached["remaining_refs"], 0);
        assert_eq!(detached["items"].as_array().expect("items").len(), 2);
        let after = call(
            &conn,
            json!({"op": "attachment_list", "revision": detached["revision"]}),
        );
        assert!(after["attachments"].as_array().expect("list").is_empty());
        // The source revision still holds its attachment.
        let before = call(
            &conn,
            json!({"op": "attachment_list", "revision": attached_revision}),
        );
        assert_eq!(before["attachments"].as_array().expect("list").len(), 1);

        for request in [
            json!({
                "op": "attachment_attach",
                "revision": base,
                "media_type": "image/png",
                "data": "YWJj",
                "path": "C:/secret.txt"
            }),
            json!({
                "op": "attachment_detach",
                "revision": attached_revision,
                "index": 3,
                "path": "/tmp/out"
            }),
        ] {
            assert!(execute(&conn, request).is_err());
        }
    }

    #[test]
    fn web_branch_merge_requires_preview_and_matching_preview_revision() {
        let (conn, base) = fixture();
        let donor = store::save(
            &conn,
            &[Item {
                source: "demo".into(),
                revision: "origin-donor".into(),
                index: 1,
                kind: "event".into(),
                record_ref: None,
                value: json!({"kind": "message", "role": "user", "text": "donor", "at": null}),
            }],
        )
        .expect("donor revision");
        let preview_request = json!({
            "op": "branch_merge",
            "base": format!("revision:{base}"),
            "sources": [{"revision": format!("revision:{donor}"), "indices": [1], "at": 2}],
            "preview": true
        });
        let preview = call(&conn, preview_request);
        assert_eq!(preview["preview"], true);
        assert_eq!(preview["applied"], false);
        let merged = preview["revision"]
            .as_str()
            .expect("preview revision")
            .to_owned();

        let no_preview_revision = execute(
            &conn,
            json!({
                "op": "branch_merge",
                "base": format!("revision:{base}"),
                "sources": [{"revision": format!("revision:{donor}"), "indices": [1], "at": 2}],
                "preview": false
            }),
        )
        .expect_err("apply without preview_revision");
        assert!(
            no_preview_revision.to_string().contains("preview_revision"),
            "{no_preview_revision}"
        );

        let mismatch = execute(
            &conn,
            json!({
                "op": "branch_merge",
                "base": format!("revision:{base}"),
                "sources": [{"revision": format!("revision:{donor}"), "indices": [1], "at": 2}],
                "preview": false,
                "preview_revision": "0".repeat(64)
            }),
        )
        .expect_err("stale preview");
        assert!(mismatch.to_string().contains("conflict"), "{mismatch}");

        let applied = call(
            &conn,
            json!({
                "op": "branch_merge",
                "base": format!("revision:{base}"),
                "sources": [{"revision": format!("revision:{donor}"), "indices": [1], "at": 2}],
                "preview": false,
                "preview_revision": merged
            }),
        );
        assert_eq!(applied["applied"], true);
        assert_eq!(applied["revision"], merged);
    }

    #[test]
    fn web_branch_merge_forbids_named_head_cas_fields() {
        let (conn, base) = fixture();
        let donor = store::save(
            &conn,
            &[Item {
                source: "demo".into(),
                revision: "origin-donor".into(),
                index: 1,
                kind: "event".into(),
                record_ref: None,
                value: json!({"kind": "message", "role": "user", "text": "donor", "at": null}),
            }],
        )
        .expect("donor revision");
        let preview_request = json!({
            "op": "branch_merge",
            "base": format!("revision:{base}"),
            "sources": [{"revision": format!("revision:{donor}"), "indices": [1], "at": 2}],
            "name": "work",
            "preview": true
        });
        let error = execute(&conn, preview_request).expect_err("Web branch_merge must forbid name");
        assert!(
            error.to_string().contains("unsupported field `name`"),
            "{error}"
        );
        let apply_request = json!({
            "op": "branch_merge",
            "base": format!("revision:{base}"),
            "sources": [{"revision": format!("revision:{donor}"), "indices": [1], "at": 2}],
            "name": "work",
            "preview": false,
            "preview_revision": "0".repeat(64)
        });
        let error = execute(&conn, apply_request).expect_err("Web branch_merge must forbid name");
        assert!(
            error.to_string().contains("unsupported field `name`"),
            "{error}"
        );
        let expected_only = json!({
            "op": "branch_merge",
            "base": format!("revision:{base}"),
            "sources": [{"revision": format!("revision:{donor}"), "indices": [1], "at": 2}],
            "expected": base,
            "preview": true
        });
        let error =
            execute(&conn, expected_only).expect_err("Web branch_merge must forbid expected");
        assert!(
            error.to_string().contains("unsupported field `expected`"),
            "{error}"
        );
    }
}
