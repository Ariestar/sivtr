//! Fixed Studio snapshot shares.
//!
//! ```json
//! {"op":"share_snapshot","revision":"<sha256>"}
//! {"op":"share_snapshot","revision":"<sha256>","confirm":true,"preview":"<digest>","expires":"7d"}
//! ```
//!
//! The first form is a preview: it reads one immutable Studio revision through
//! the disclosure projection and returns the selection digest plus the record
//! and attachment summary. It never touches the share service or the share
//! registry, and it validates any requested lifetime without uploading.
//!
//! The second form performs the real hosted share, and only when `confirm` is
//! `true` *and* `preview` names the digest of the exact selection about to be
//! published. The payload is the same projection the preview described:
//! synthetic session/record identity, no source paths or session metadata, and
//! automatic credential redaction; the published bundle also records the same
//! digest in its `content_hash`. The registry record is stored as a fixed
//! snapshot (`source: None`), so live refresh never rebuilds it from the local
//! archive; `sivtr share revoke <id>` still works through the usual token.
//!
//! This module never starts the daemon and never exposes the revoke token or
//! share service key. Attachment and record bytes stay bounded by the hosted
//! share limit enforced in [`sivtr_core::studio::disclose`].

use anyhow::{bail, ensure, Context, Result};
use chrono::SecondsFormat;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use sivtr_core::cloud::selection_digest;
use sivtr_core::share;
use sivtr_core::studio::{disclose, split_request};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareSnapshotRequest {
    revision: String,
    #[serde(default)]
    confirm: bool,
    preview: Option<String>,
    expires: Option<String>,
    #[serde(default = "sivtr_core::cloud::default_include_attachments")]
    include_attachments: bool,
}

/// Preview or create one fixed snapshot share.
///
/// The request keeps the outer `{op, ...}` envelope and must use
/// `op = "share_snapshot"`. Unknown operations and fields are rejected.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let (op, fields) = split_request(request)?;
    ensure!(
        op == "share_snapshot",
        "unknown studio operation `{op}`; expected `share_snapshot`"
    );
    let request: ShareSnapshotRequest = serde_json::from_value(Value::Object(fields))
        .context("invalid `share_snapshot` request")?;

    let missing_preview = request
        .preview
        .as_deref()
        .is_none_or(|value| value.trim().is_empty());
    if request.confirm && missing_preview {
        bail!(
            "`confirm: true` requires the `preview` digest returned by a preview request; run without `confirm` first"
        );
    }

    let expires_at = request
        .expires
        .as_deref()
        .map(share::parse_share_expiry)
        .transpose()?;
    share::ensure_active_expiry(expires_at)?;
    let expires_at_text = expires_at
        .as_ref()
        .map(|value| value.to_rfc3339_opts(SecondsFormat::Millis, true));

    if !request.confirm {
        let mut preview = disclose::execute(conn, disclose_request(&request))?;
        let digest = preview
            .get("digest")
            .and_then(Value::as_str)
            .context("disclose preview is missing its digest")?
            .to_string();
        preview["op"] = json!("share_snapshot");
        preview["status"] = json!("preview");
        preview["fixed_snapshot"] = json!(true);
        preview["expires_at"] = json!(expires_at_text);
        let mut rerun = json!({
            "op": "share_snapshot",
            "revision": &request.revision,
            "include_attachments": request.include_attachments,
            "confirm": true,
            "preview": digest.clone(),
        });
        if let Some(expires) = request.expires.as_deref() {
            rerun["expires"] = json!(expires);
        }
        preview["confirmation"] = json!({
            "required": true,
            "preview": digest.clone(),
            "revision": &request.revision,
            "include_attachments": request.include_attachments,
            "expires_at": expires_at_text,
            "inspect": {
                "op": "disclose",
                "revision": &request.revision,
                "include_attachments": request.include_attachments,
                "export": true,
            },
            "rerun": rerun,
        });
        return Ok(preview);
    }

    // The revision store is content-addressed, so rebuilding the selection here
    // cannot drift from the previewed bytes. The digest gate still rejects a
    // confirmation that names a different, older projection.
    let selection = disclose::selection(conn, disclose_request(&request))?;
    let digest = selection_digest(&selection)?;
    check_confirmation(request.confirm, request.preview.as_deref(), &digest)?;

    let record_count: usize = selection
        .sessions
        .iter()
        .map(|session| session.records.len())
        .sum();
    let attachment_count: usize = selection
        .sessions
        .iter()
        .map(|session| session.attachments.len())
        .sum();
    let (created, published_digest) = share::create_hosted_snapshot(&selection, expires_at)
        .context("failed to publish the fixed snapshot share")?;
    ensure!(
        published_digest == digest,
        "published snapshot digest changed while confirming; run the preview again"
    );

    Ok(json!({
        "op": "share_snapshot",
        "status": "created",
        "id": &created.id,
        "url": &created.url,
        "bytes": created.bytes,
        "revision": &request.revision,
        "share_revision": created.revision,
        "digest": digest,
        "include_attachments": selection.include_attachments,
        "expires_at": expires_at_text,
        "record_count": record_count,
        "attachment_count": attachment_count,
        "fixed_snapshot": true,
    }))
}

fn disclose_request(request: &ShareSnapshotRequest) -> Value {
    json!({
        "op": "disclose",
        "revision": &request.revision,
        "include_attachments": request.include_attachments,
        "export": false,
    })
}

fn check_confirmation(confirm: bool, preview: Option<&str>, digest: &str) -> Result<()> {
    if !confirm {
        return Ok(());
    }
    let preview = preview
        .filter(|value| !value.trim().is_empty())
        .context("`confirm: true` requires the `preview` digest returned by a preview request")?;
    ensure!(
        preview == digest,
        "preview digest mismatch: the snapshot changed after it was reviewed; run the preview again and confirm the new digest `{digest}`"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_requires_an_explicit_matching_digest() {
        assert!(check_confirmation(false, None, "abc").is_ok());
        assert!(check_confirmation(true, None, "abc").is_err());
        assert!(check_confirmation(true, Some(""), "abc").is_err());
        assert!(check_confirmation(true, Some("def"), "abc").is_err());
        assert!(check_confirmation(true, Some("abc"), "abc").is_ok());
    }

    #[test]
    fn preview_reads_only_the_revision_store() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let error = execute(
            &conn,
            json!({"op":"share_snapshot","revision":"0".repeat(64)}),
        )
        .expect_err("unknown revision");
        assert!(format!("{error:#}").contains("unknown revision"));
    }

    #[test]
    fn confirm_without_preview_is_rejected_before_reading_the_revision() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let error = execute(
            &conn,
            json!({"op":"share_snapshot","revision":"0".repeat(64),"confirm":true}),
        )
        .expect_err("missing preview");
        assert!(error.to_string().contains("requires the `preview` digest"));
    }

    #[test]
    fn expired_lifetimes_are_rejected_before_reading_the_revision() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let error = execute(
            &conn,
            json!({"op":"share_snapshot","revision":"0".repeat(64),"expires":"2020-01-01T00:00:00Z"}),
        )
        .expect_err("past expiry");
        assert!(
            error.to_string().contains("expiry must be in the future"),
            "{error}"
        );
        let error = execute(
            &conn,
            json!({"op":"share_snapshot","revision":"0".repeat(64),"expires":"10"}),
        )
        .expect_err("invalid duration");
        assert!(
            error.to_string().contains("share expiry must be"),
            "{error}"
        );
    }

    #[test]
    fn requests_are_strict_about_operation_and_fields() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let error = execute(&conn, json!({"op":"disclose"})).expect_err("wrong operation");
        assert!(error.to_string().contains("unknown studio operation"));

        let error = execute(
            &conn,
            json!({"op":"share_snapshot","revision":"abc","extra":true}),
        )
        .expect_err("unknown field");
        assert!(format!("{error:#}").contains("unknown field"));
    }
}
