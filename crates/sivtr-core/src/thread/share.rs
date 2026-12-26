//! Version-scoped Thread snapshot shares. The disclosed projection is built
//! from the exact Version's Turns through the existing Studio disclosure
//! redaction path before any bytes leave the device.

use anyhow::{ensure, Context, Result};
use chrono::SecondsFormat;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::cloud::{self, CapabilityScope, LocalDirBackend};
use crate::record::WorkRef;
use crate::share;

use super::model::*;
use super::ops::{optional_bool, optional_str};
use super::store;
use super::sync::ThreadSyncEnv;

struct SnapshotSelection {
    selection: cloud::ShareSelection,
    digest: String,
    preview: Value,
}

fn build_snapshot_selection(
    conn: &Connection,
    thread_id: &str,
    version_id: &str,
    include_attachments: bool,
) -> Result<SnapshotSelection> {
    let version = store::read_version(conn, version_id)?;
    let mut items = Vec::new();
    for (turn_position, turn_id) in version.turns.iter().enumerate() {
        let turn = store::read_turn(conn, turn_id)?;
        let turn_items = store::read_turn_items(conn, turn_id)?;
        for (item_position, item) in turn_items.into_iter().enumerate() {
            let source = if item.reference.source.is_empty() {
                turn.provenance
                    .capture_source
                    .clone()
                    .unwrap_or_else(|| format!("thread/{thread_id}"))
            } else {
                item.reference.source
            };
            let revision = if item.reference.source_revision.is_empty() {
                version.id.clone()
            } else {
                item.reference.source_revision
            };
            items.push(crate::studio::edit::Item {
                source,
                revision,
                index: item
                    .reference
                    .index
                    .max(u64::try_from(turn_position + 1).unwrap_or(1)),
                kind: item.reference.kind,
                record_ref: item.reference.record_ref,
                value: item.value,
            });
            let _ = (turn_id, item_position);
        }
    }
    ensure!(
        !items.is_empty(),
        "version `{version_id}` has no disclosable content"
    );
    let revision = crate::studio::store::save(conn, &items)
        .context("freeze thread version projection for disclosure")?;
    let request = json!({
        "op": "disclose",
        "revision": revision,
        "include_attachments": include_attachments,
        "export": false,
    });
    let mut preview = crate::studio::disclose::execute(conn, request.clone())?;
    let mut selection = crate::studio::disclose::selection(conn, request)?;
    selection.scope = CapabilityScope::Version {
        thread: thread_id.to_string(),
        version: version_id.to_string(),
    };
    let digest = cloud::selection_digest(&selection)?;
    preview["op"] = json!("thread_share");
    preview["status"] = json!("preview");
    preview["fixed_snapshot"] = json!(true);
    preview["scope"] = json!(selection.scope.label());
    preview["digest"] = json!(digest);
    preview["thread"] = json!(thread_id);
    preview["version"] = json!(version_id);
    preview["version_ref"] = json!(WorkRef::thread_version(thread_id, version_id).to_string());
    preview["include_attachments"] = json!(include_attachments);
    preview["confirmation"] = json!({
        "required": true,
        "preview": digest,
        "thread": thread_id,
        "version": version_id,
        "include_attachments": include_attachments,
        "rerun": {
            "op": "thread_share",
            "thread": thread_id,
            "version": version_id,
            "include_attachments": include_attachments,
            "confirm": true,
            "preview": digest,
        },
    });
    Ok(SnapshotSelection {
        selection,
        digest,
        preview,
    })
}

fn parse_expiry(
    fields: &serde_json::Map<String, Value>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>> {
    let expires_at = optional_str(fields, "expires")?
        .map(|value| share::parse_share_expiry(&value))
        .transpose()?;
    share::ensure_active_expiry(expires_at)?;
    Ok(expires_at)
}

/// Preview or publish a Version-scoped snapshot share.
pub fn execute(conn: &Connection, fields: &serde_json::Map<String, Value>) -> Result<Value> {
    let (thread_id, selector_version, _) = super::ops::resolve_thread_selector_public(fields)?;
    let thread = store::get_thread(conn, &thread_id)?;
    let version_id = selector_version.unwrap_or_else(|| thread.head_version.clone());
    store::read_version(conn, &version_id)?;
    let include_attachments = optional_bool(fields, "include_attachments", true)?;
    let expires_at = parse_expiry(fields)?;
    let expires_text = expires_at
        .as_ref()
        .map(|expires| expires.to_rfc3339_opts(SecondsFormat::Millis, true));
    let confirm = optional_bool(fields, "confirm", false)?;
    let preview_digest = optional_str(fields, "preview")?;
    if confirm
        && preview_digest
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        anyhow::bail!(
            "`confirm: true` requires the `preview` digest returned by a preview request; run without `confirm` first"
        );
    }
    let snapshot = build_snapshot_selection(conn, &thread_id, &version_id, include_attachments)?;
    let mut preview = snapshot.preview;
    preview["expires_at"] = json!(expires_text);
    if !confirm {
        return Ok(preview);
    }
    let expected_preview = preview_digest.unwrap_or_default();
    ensure!(
        expected_preview == snapshot.digest,
        "preview digest mismatch: the version snapshot changed after it was reviewed; run the preview again and confirm `{}`",
        snapshot.digest
    );
    let mode = optional_str(fields, "mode")?.unwrap_or_else(|| {
        if optional_str(fields, "recipient").ok().flatten().is_some() {
            "device".to_string()
        } else {
            "hosted".to_string()
        }
    });
    if mode == "device" {
        optional_str(fields, "recipient")?.ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "device snapshot share requires `recipient`",
            )
        })?;
        let settings = cloud::load_settings()?
            .context("cloud sync is not initialized; configure a remote before device sharing")?;
        let path = settings.remote.strip_prefix("file://").context(
            "thread share core execute only builds a file:// backend; use the cloud adapter for other remotes",
        )?;
        ensure!(!path.is_empty(), "cloud remote `file://` has no path");
        let backend = LocalDirBackend::new(std::path::PathBuf::from(path));
        let env = ThreadSyncEnv {
            backend: &backend,
            key: cloud::load_library_key(&settings.key_file)?,
            device_id: cloud::device_id()?,
            remote: settings.remote.clone(),
        };
        return execute_with_env(conn, fields, &env, &snapshot.selection, &snapshot.digest);
    }
    ensure!(
        mode == "hosted",
        "unknown share mode `{mode}`; expected hosted or device"
    );
    let (created, published_digest) =
        share::create_hosted_snapshot(&snapshot.selection, expires_at)
            .context("failed to publish the fixed version snapshot share")?;
    ensure!(
        published_digest == snapshot.digest,
        "published snapshot digest changed while confirming; run the preview again"
    );
    Ok(json!({
        "op": "thread_share",
        "status": "created",
        "mode": "hosted",
        "id": created.id,
        "url": created.url,
        "bytes": created.bytes,
        "thread": thread_id,
        "version": version_id,
        "version_ref": WorkRef::thread_version(&thread_id, &version_id).to_string(),
        "scope": snapshot.selection.scope.label(),
        "digest": snapshot.digest,
        "include_attachments": snapshot.selection.include_attachments,
        "expires_at": expires_text,
        "fixed_snapshot": true,
    }))
}

/// Publish a confirmed Version snapshot as a device capability against an
/// explicit cloud backend (used by the daemon/CLI adapters and tests).
pub fn execute_with_env(
    _conn: &Connection,
    fields: &serde_json::Map<String, Value>,
    env: &ThreadSyncEnv<'_>,
    selection: &cloud::ShareSelection,
    digest: &str,
) -> Result<Value> {
    let recipient = optional_str(fields, "recipient")?.ok_or_else(|| {
        error(
            ThreadErrorCode::InvalidRequest,
            "device snapshot share requires `recipient`",
        )
    })?;
    let expires_at = parse_expiry(fields)?;
    let expires_text = expires_at
        .as_ref()
        .map(|expires| expires.to_rfc3339_opts(SecondsFormat::Millis, true));
    let id = share::create_device_snapshot_share(
        env.backend,
        &env.key,
        &recipient,
        selection,
        optional_str(fields, "id")?.as_deref(),
        expires_at,
    )?;
    let thread_id = match &selection.scope {
        CapabilityScope::Version { thread, .. } => thread.clone(),
        _ => optional_str(fields, "thread")?.unwrap_or_default(),
    };
    let version_id = match &selection.scope {
        CapabilityScope::Version { version, .. } => version.clone(),
        _ => optional_str(fields, "version")?.unwrap_or_default(),
    };
    Ok(json!({
        "op": "thread_share",
        "status": "created",
        "mode": "device",
        "id": id,
        "recipient": recipient,
        "thread": thread_id,
        "version": version_id,
        "version_ref": WorkRef::thread_version(&thread_id, &version_id).to_string(),
        "scope": selection.scope.label(),
        "digest": digest,
        "include_attachments": selection.include_attachments,
        "expires_at": expires_text,
        "fixed_snapshot": true,
    }))
}

/// Expose the selection/digest for adapters that own a non-file cloud backend.
pub fn snapshot_selection(
    conn: &Connection,
    fields: &serde_json::Map<String, Value>,
) -> Result<(cloud::ShareSelection, String, Value)> {
    let (thread_id, selector_version, _) = super::ops::resolve_thread_selector_public(fields)?;
    let thread = store::get_thread(conn, &thread_id)?;
    let version_id = selector_version.unwrap_or_else(|| thread.head_version.clone());
    store::read_version(conn, &version_id)?;
    let include_attachments = optional_bool(fields, "include_attachments", true)?;
    let snapshot = build_snapshot_selection(conn, &thread_id, &version_id, include_attachments)?;
    Ok((snapshot.selection, snapshot.digest, snapshot.preview))
}

/// Confirm and publish a Version snapshot against an explicit cloud backend,
/// running the same preview-digest gate as hosted shares.
pub fn publish_with_env(
    conn: &Connection,
    fields: &serde_json::Map<String, Value>,
    env: &ThreadSyncEnv<'_>,
) -> Result<Value> {
    let confirm = optional_bool(fields, "confirm", false)?;
    let preview_digest = optional_str(fields, "preview")?;
    if !confirm {
        return execute(conn, fields);
    }
    if preview_digest
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        anyhow::bail!(
            "`confirm: true` requires the `preview` digest returned by a preview request; run without `confirm` first"
        );
    }
    let (selection, digest, _) = snapshot_selection(conn, fields)?;
    ensure!(
        preview_digest.as_deref() == Some(digest.as_str()),
        "preview digest mismatch: the version snapshot changed after it was reviewed; run the preview again and confirm `{digest}`"
    );
    execute_with_env(conn, fields, env, &selection, &digest)
}
