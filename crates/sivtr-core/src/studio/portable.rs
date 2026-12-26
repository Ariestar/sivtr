//! Per-reference attachments and portable session packages.
//!
//! # Attachments (A01)
//!
//! An attachment is a normal `event` item whose value is a
//! [`SessionEvent::Attachment`]; the payload lives in the store blob table by
//! SHA-256 hash. Each operation addresses one reference inside one revision:
//!
//! ```json
//! {"op":"attachment_attach","revision":"<sha256>","media_type":"image/png",
//!  "name":"shot.png","data":"<base64>","expected_hash":"<sha256>"}
//! {"op":"attachment_list","revision":"<sha256>"}
//! {"op":"attachment_detach","revision":"<sha256>","index":4}
//! {"op":"attachment_read","hashes":["<sha256>","<sha256>"]}
//! {"op":"attachment_verify","hash":"<sha256>"}
//! {"op":"attachment_refs","hash":"<sha256>"}
//! ```
//!
//! `attach` and `detach` write a new immutable revision; the source revision is
//! untouched. Identical payloads share one blob, so detaching one reference
//! never drops bytes another reference still uses. `read`/`verify` recompute
//! SHA-256 and reject a stored payload that does not match its address.
//!
//! Attachment references are indexed atomically with every saved revision.
//!
//! # Portable packages (A02)
//!
//! ```json
//! {"op":"portable_export","revision":"<sha256>","history":["<sha256>"],
//!  "key":"<64 hex>"}
//! {"op":"portable_verify","package":"<base64>","key":"<64 hex>"}
//! {"op":"portable_import","package":"<base64>","key":"<64 hex>"}
//! ```
//!
//! The exported file is canonical JSON, base64-encoded by the transport:
//!
//! ```json
//! {"format":"sivtr.portable.session","version":1,"encrypted":false,
//!  "checksum":"<sha256>","body":{...}}
//! ```
//!
//! `body` carries `created_at`, the selected `revision`, sorted `sources`, the
//! selected `items`, optional `history` sections, and attachment payloads
//! (`hash`, `media_type`, `bytes`, base64 `data`). Every attachment is bound to
//! an item by its hash, size, and media type; payloads that no item references
//! are rejected. When a key is supplied, `body` is the AES-256-GCM envelope of
//! same JSON (AAD `sivtr-portable-session-v1`) and `checksum` covers the
//! ciphertext. `verify` is offline: it never imports, executes, or touches the
//! network. The plain checksum detects corruption, not deliberate tampering;
//! use a key when the package leaves a trusted path.
//!
//! Untrusted package fields are data, never local identity. Import only saves a
//! new studio revision: it does not create an archive session, native link,
//! workspace, path, or account identity. Provenance (`source`, item `revision`)
//! is validated and kept as labels; it is not resolved against local state.
//!
//! # Failure semantics
//!
//! Rejected input never changes the source revision. `attach`/`detach` save a
//! new immutable revision only after their validation passes; if the advisory
//! reference index then fails, the error says the revision was already saved.
//! `import` completes every package and attachment check before writing; blob
//! writes precede the revision save, so a save failure can leave unreferenced
//! blobs for the caller's GC. `verify` writes nothing. Ordered duplicate items
//! (a composed transcript) stay meaningful positions; duplicate payloads,
//! sources, and history revisions are rejected.
//!
//! Limits: 16 MiB per attachment, 48 MiB of attachment payload per export or
//! read, 256 payloads, 100k items per section, 50 history sections, 96 MiB per
//! package. Attachment names must be a single safe path component. History is
//! verified and reported but not materialized as local views; the parent view
//! service owns that. Revision hashes are 64 lowercase hex characters.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, ensure, Context, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::edit::{validate_items, Item};
use super::store;
use super::{
    parse_fields, parse_hex_key, require_sha256, split_request, validate_attachment_name,
    validate_text,
};
use crate::session::{attachment_hash, SessionEvent};

const FORMAT: &str = "sivtr.portable.session";
const FORMAT_VERSION: u32 = 1;
const PACKAGE_AAD: &str = "sivtr-portable-session-v1";

const MAX_ATTACHMENT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ATTACHMENT_TOTAL_BYTES: u64 = 48 * 1024 * 1024;
const MAX_PACKAGE_ATTACHMENTS: usize = 256;
const MAX_READ_ATTACHMENTS: usize = 256;
const MAX_ITEMS_PER_SECTION: usize = 100_000;
const MAX_SECTION_VALUE_BYTES: usize = 64 * 1024 * 1024;
const MAX_HISTORY_SECTIONS: usize = 50;
const MAX_SOURCES: usize = 1_000;
const MAX_PACKAGE_BYTES: u64 = 96 * 1024 * 1024;
const MAX_REF_RESULTS: usize = 10_000;
const MAX_SOURCE_CHARS: usize = 512;
const MAX_MEDIA_TYPE_CHARS: usize = 128;
const MAX_TIMESTAMP_CHARS: usize = 128;
const MAX_CREATED_AT_CHARS: usize = 64;

/// Dispatch one attachment or portability request.
///
/// The request keeps the outer `{op, ...}` envelope. Unknown operations,
/// unknown fields, missing fields, and out-of-range values are rejected; the
/// caller keeps their working revision unchanged on error.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let (op, fields) = split_request(request)?;
    match op.as_str() {
        "attachment_attach" => attachment_attach(conn, parse_fields(fields, &op)?),
        "attachment_detach" => attachment_detach(conn, parse_fields(fields, &op)?),
        "attachment_list" => attachment_list(conn, parse_fields(fields, &op)?),
        "attachment_read" => attachment_read(conn, parse_fields(fields, &op)?),
        "attachment_verify" => attachment_verify(conn, parse_fields(fields, &op)?),
        "attachment_refs" => attachment_refs(conn, parse_fields(fields, &op)?),
        "portable_export" => portable_export(conn, parse_fields(fields, &op)?),
        "portable_verify" => portable_verify(parse_fields(fields, &op)?),
        "portable_import" => portable_import(conn, parse_fields(fields, &op)?),
        other => bail!(
            "unknown portable operation `{other}`; expected one of: attachment_attach, attachment_detach, attachment_list, attachment_read, attachment_verify, attachment_refs, portable_export, portable_verify, portable_import"
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachRequest {
    revision: String,
    media_type: String,
    data: String,
    name: Option<String>,
    at: Option<String>,
    source: Option<String>,
    expected_hash: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DetachRequest {
    revision: String,
    index: u64,
    source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRequest {
    revision: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadRequest {
    hash: Option<String>,
    hashes: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RefsRequest {
    hash: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    revision: String,
    #[serde(default)]
    history: Vec<String>,
    key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRequest {
    package: String,
    key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableBody {
    created_at: String,
    revision: String,
    sources: Vec<String>,
    items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    history: Vec<PortableSection>,
    attachments: Vec<PortableAttachment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableSection {
    revision: String,
    items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableAttachment {
    hash: String,
    media_type: String,
    bytes: u64,
    data: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableEnvelope {
    format: String,
    version: u32,
    encrypted: bool,
    checksum: String,
    body: Value,
}

struct OpenedPackage {
    encrypted: bool,
    checksum: String,
    package_bytes: u64,
    body: Value,
}

struct PortablePayload {
    media_type: String,
    bytes: u64,
    data: Vec<u8>,
}

struct ValidatedPackage {
    body: PortableBody,
    payloads: BTreeMap<String, PortablePayload>,
    attachment_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AttachmentRef {
    index: u64,
    source: String,
    origin_revision: String,
    hash: String,
    media_type: String,
    name: Option<String>,
    at: Option<String>,
    bytes: u64,
}

struct CollectedAttachments {
    entries: Vec<PortableAttachment>,
    total_bytes: u64,
}

fn attachment_attach(conn: &Connection, request: AttachRequest) -> Result<Value> {
    require_sha256(&request.revision, "`revision`")?;
    validate_media_type(&request.media_type, "attachment")?;
    if let Some(name) = request.name.as_deref() {
        validate_attachment_name(name, "attachment")?;
    }
    if let Some(at) = request.at.as_deref() {
        validate_text(at, "`at`", MAX_TIMESTAMP_CHARS, "attachment")?;
    }
    let data = decode_base64(&request.data, MAX_ATTACHMENT_BYTES, "attachment `data`")?;
    let hash = attachment_hash(&data);
    if let Some(expected) = request.expected_hash.as_deref() {
        require_sha256(expected, "`expected_hash`")?;
        ensure!(
            expected == hash,
            "attachment hash mismatch: expected `{expected}`, computed `{hash}`"
        );
    }

    let mut items = store::items(conn, &request.revision)
        .with_context(|| format!("failed to load revision `{}`", request.revision))?;
    validate_items(&items)?;
    let source = attach_source(&items, request.source.as_deref())?;
    let index = next_item_index(&items, &source)?;
    let event = SessionEvent::Attachment {
        media_type: request.media_type.clone(),
        name: request.name.clone(),
        at: request.at.clone(),
        hash: hash.clone(),
        bytes: data.len() as u64,
    };
    let value = serde_json::to_value(&event).context("failed to encode the attachment event")?;
    let item = Item {
        source,
        revision: request.revision.clone(),
        index,
        kind: "event".to_string(),
        record_ref: None,
        value,
    };

    let stored = store::put_blob(conn, &data).context("failed to store the attachment payload")?;
    ensure!(
        stored == hash,
        "blob store returned hash `{stored}` for payload `{hash}`"
    );
    items.push(item);
    let revision = store::save(conn, &items).context("failed to save the attached revision")?;

    Ok(json!({
        "revision": revision,
        "items": items,
        "attachment": {
            "index": index,
            "hash": hash,
            "media_type": request.media_type,
            "name": request.name,
            "at": request.at,
            "bytes": data.len(),
        },
    }))
}

fn attachment_detach(conn: &Connection, request: DetachRequest) -> Result<Value> {
    require_sha256(&request.revision, "`revision`")?;
    ensure!(
        request.index > 0,
        "`index` is 1-based and must be greater than 0"
    );
    if let Some(source) = request.source.as_deref() {
        validate_source(source)?;
    }

    let mut items = store::items(conn, &request.revision)
        .with_context(|| format!("failed to load revision `{}`", request.revision))?;
    validate_items(&items)?;

    let mut index_matches = 0usize;
    let mut attachment_matches = Vec::new();
    for (position, item) in items.iter().enumerate() {
        if item.index != request.index {
            continue;
        }
        if request
            .source
            .as_deref()
            .is_some_and(|source| item.source != source)
        {
            continue;
        }
        index_matches += 1;
        let context = format!(
            "revision `{}` item at index {}",
            request.revision, item.index
        );
        if let Some(reference) = attachment_ref(item, &context)? {
            attachment_matches.push((position, reference));
        }
    }
    ensure!(
        index_matches > 0,
        "revision `{}` has no item at index {}",
        request.revision,
        request.index
    );
    ensure!(
        !attachment_matches.is_empty(),
        "item at index {} is not an attachment reference",
        request.index
    );
    ensure!(
        attachment_matches.len() == 1,
        "item index {} matches {} attachment references; pass `source` to choose one",
        request.index,
        attachment_matches.len()
    );

    let (position, removed) = attachment_matches
        .into_iter()
        .next()
        .context("attachment match disappeared")?;
    items.remove(position);
    let revision = store::save(conn, &items).context("failed to save the detached revision")?;

    let remaining_refs = items
        .iter()
        .filter_map(|item| attachment_ref(item, "detached revision").ok().flatten())
        .filter(|reference| reference.hash == removed.hash)
        .count();

    Ok(json!({
        "revision": revision,
        "items": items,
        "removed": {
            "index": removed.index,
            "hash": removed.hash,
            "media_type": removed.media_type,
            "name": removed.name,
            "at": removed.at,
            "bytes": removed.bytes,
        },
        "remaining_refs": remaining_refs,
    }))
}

fn attachment_list(conn: &Connection, request: ListRequest) -> Result<Value> {
    require_sha256(&request.revision, "`revision`")?;
    let items = store::items(conn, &request.revision)
        .with_context(|| format!("failed to load revision `{}`", request.revision))?;
    validate_items(&items)?;
    let refs = collect_refs(&items, &format!("revision `{}`", request.revision))?;
    let total_bytes = sum_attachment_bytes(refs.iter().map(|reference| reference.bytes))?;
    let attachments = refs
        .into_iter()
        .map(|reference| {
            json!({
                "index": reference.index,
                "source": reference.source,
                "origin_revision": reference.origin_revision,
                "hash": reference.hash,
                "media_type": reference.media_type,
                "name": reference.name,
                "at": reference.at,
                "bytes": reference.bytes,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "revision": request.revision,
        "attachments": attachments,
        "total_bytes": total_bytes,
    }))
}

fn attachment_read(conn: &Connection, request: ReadRequest) -> Result<Value> {
    let hashes = requested_hashes(request)?;
    let payloads = load_verified_attachments(conn, &hashes)?;
    let total_bytes = sum_attachment_bytes(payloads.iter().map(|(_, data)| data.len() as u64))?;
    let attachments = payloads
        .into_iter()
        .map(|(hash, data)| {
            json!({
                "hash": hash,
                "bytes": data.len(),
                "data": STANDARD.encode(data),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "attachments": attachments,
        "total_bytes": total_bytes,
    }))
}

fn attachment_verify(conn: &Connection, request: ReadRequest) -> Result<Value> {
    let hashes = requested_hashes(request)?;
    let payloads = load_verified_attachments(conn, &hashes)?;
    let total_bytes = sum_attachment_bytes(payloads.iter().map(|(_, data)| data.len() as u64))?;
    let attachments = payloads
        .into_iter()
        .map(|(hash, data)| {
            json!({
                "hash": hash,
                "bytes": data.len(),
                "verified": true,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "attachments": attachments,
        "total_bytes": total_bytes,
    }))
}

fn attachment_refs(conn: &Connection, request: RefsRequest) -> Result<Value> {
    require_sha256(&request.hash, "`hash`")?;
    let limit = i64::try_from(MAX_REF_RESULTS + 1).context("reference limit is too large")?;
    let mut statement = conn
        .prepare(
            "SELECT revision, source, origin_revision, item_index, media_type, name, \"at\", bytes
             FROM studio.attachment_refs
             WHERE hash = ?1
             ORDER BY revision ASC, source ASC, origin_revision ASC, item_index ASC
             LIMIT ?2",
        )
        .context("failed to prepare the attachment reference lookup")?;
    let rows = statement
        .query_map(params![request.hash, limit], |row| {
            Ok(RefRow {
                revision: row.get(0)?,
                source: row.get(1)?,
                origin_revision: row.get(2)?,
                index: row.get(3)?,
                media_type: row.get(4)?,
                name: row.get(5)?,
                at: row.get(6)?,
                bytes: row.get(7)?,
            })
        })
        .context("failed to read the attachment references")?;
    let mut refs = Vec::new();
    for row in rows {
        refs.push(row.context("failed to read an attachment reference")?);
    }
    let truncated = refs.len() > MAX_REF_RESULTS;
    refs.truncate(MAX_REF_RESULTS);
    let refs = refs
        .into_iter()
        .map(|row| {
            let index = u64::try_from(row.index)
                .context("stored attachment index is negative or too large")?;
            let bytes = u64::try_from(row.bytes)
                .context("stored attachment size is negative or too large")?;
            Ok(json!({
                "revision": row.revision,
                "source": row.source,
                "origin_revision": row.origin_revision,
                "index": index,
                "media_type": row.media_type,
                "name": row.name,
                "at": row.at,
                "bytes": bytes,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let count = refs.len();
    Ok(json!({
        "hash": request.hash,
        "refs": refs,
        "count": count,
        "truncated": truncated,
    }))
}

struct RefRow {
    revision: String,
    source: String,
    origin_revision: String,
    index: i64,
    media_type: String,
    name: Option<String>,
    at: Option<String>,
    bytes: i64,
}

fn portable_export(conn: &Connection, request: ExportRequest) -> Result<Value> {
    require_sha256(&request.revision, "`revision`")?;
    ensure!(
        request.history.len() <= MAX_HISTORY_SECTIONS,
        "`history` has {} revisions, over the {MAX_HISTORY_SECTIONS} section limit",
        request.history.len()
    );
    let mut seen = BTreeSet::new();
    seen.insert(request.revision.clone());
    for revision in &request.history {
        require_sha256(revision, "`history` revision")?;
        ensure!(
            seen.insert(revision.clone()),
            "`history` repeats revision `{revision}`"
        );
    }
    let encrypted = request.key.is_some();
    let key = request
        .key
        .as_deref()
        .map(|key| parse_hex_key(key, "`key`"))
        .transpose()?;

    let selected_items = store::items(conn, &request.revision)
        .with_context(|| format!("failed to load revision `{}`", request.revision))?;
    validate_portable_section(&selected_items, "selected revision")?;
    let mut history = Vec::with_capacity(request.history.len());
    for revision in &request.history {
        let items = store::items(conn, revision)
            .with_context(|| format!("failed to load revision `{revision}`"))?;
        validate_portable_section(&items, &format!("history revision `{revision}`"))?;
        history.push(PortableSection {
            revision: revision.clone(),
            items,
        });
    }

    let mut sources = BTreeSet::new();
    for item in selected_items
        .iter()
        .chain(history.iter().flat_map(|section| section.items.iter()))
    {
        sources.insert(item.source.clone());
    }
    ensure!(
        sources.len() <= MAX_SOURCES,
        "portable export covers {} sources, over the {MAX_SOURCES} source limit",
        sources.len()
    );
    let attachments = collect_portable_attachments(
        conn,
        selected_items
            .iter()
            .chain(history.iter().flat_map(|section| section.items.iter())),
        "portable export",
    )?;
    let body = PortableBody {
        created_at: chrono::Utc::now().to_rfc3339(),
        revision: request.revision.clone(),
        sources: sources.into_iter().collect(),
        items: selected_items,
        history,
        attachments: attachments.entries,
    };
    let item_count = body.items.len();
    let history_count = body.history.len();
    let history_revisions: Vec<String> = body
        .history
        .iter()
        .map(|section| section.revision.clone())
        .collect();
    let attachment_count = body.attachments.len();

    let body_value = serde_json::to_value(&body).context("failed to encode the portable body")?;
    let body_bytes =
        serde_json::to_vec(&body_value).context("failed to canonicalize the portable body")?;
    let envelope = encode_envelope(body_value, &body_bytes, key)?;
    let package_bytes =
        serde_json::to_vec(&envelope).context("failed to encode the portable package")?;
    ensure!(
        package_bytes.len() as u64 <= MAX_PACKAGE_BYTES,
        "portable package is {} bytes, over the {MAX_PACKAGE_BYTES} byte limit; exclude items or attachments",
        package_bytes.len()
    );

    Ok(json!({
        "revision": request.revision,
        "items": body.items,
        "package": STANDARD.encode(&package_bytes),
        "checksum": envelope.checksum,
        "encrypted": encrypted,
        "format": FORMAT,
        "version": FORMAT_VERSION,
        "bytes": package_bytes.len(),
        "item_count": item_count,
        "history_count": history_count,
        "history": history_revisions,
        "sources": body.sources,
        "attachment_count": attachment_count,
        "attachment_bytes": attachments.total_bytes,
    }))
}

/// Verify one raw portable package (JSON envelope bytes) without touching
/// local state. Returns the validated revision hash.
pub(crate) fn verify_package_bytes(bytes: &[u8]) -> Result<String> {
    let package = STANDARD.encode(bytes);
    let opened = open_package(&package, None)?;
    let validated = validate_portable_body(opened.body)?;
    Ok(validated.body.revision)
}

fn portable_verify(request: OpenRequest) -> Result<Value> {
    let opened = open_package(&request.package, request.key.as_deref())?;
    let validated = validate_portable_body(opened.body)?;
    let item_count = validated.body.items.len();
    let history_count = validated.body.history.len();
    let history: Vec<String> = validated
        .body
        .history
        .iter()
        .map(|section| section.revision.clone())
        .collect();
    let attachment_count = validated.payloads.len();
    Ok(json!({
        "valid": true,
        "format": FORMAT,
        "version": FORMAT_VERSION,
        "encrypted": opened.encrypted,
        "checksum": opened.checksum,
        "package_bytes": opened.package_bytes,
        "revision": validated.body.revision,
        "sources": validated.body.sources,
        "item_count": item_count,
        "history_count": history_count,
        "history": history,
        "attachment_count": attachment_count,
        "attachment_bytes": validated.attachment_bytes,
    }))
}

fn portable_import(conn: &Connection, request: OpenRequest) -> Result<Value> {
    let opened = open_package(&request.package, request.key.as_deref())?;
    let validated = validate_portable_body(opened.body)?;

    let mut stored_bytes = 0u64;
    for (hash, payload) in &validated.payloads {
        let stored = store::put_blob(conn, &payload.data)
            .with_context(|| format!("failed to store imported attachment `{hash}`"))?;
        ensure!(
            stored == *hash,
            "blob store returned hash `{stored}` for imported payload `{hash}`"
        );
        stored_bytes = stored_bytes
            .checked_add(payload.bytes)
            .context("imported attachment size overflow")?;
    }

    let revision =
        store::save(conn, &validated.body.items).context("failed to save the imported revision")?;

    let item_count = validated.body.items.len();
    let history_count = validated.body.history.len();
    let history: Vec<String> = validated
        .body
        .history
        .iter()
        .map(|section| store::save(conn, &section.items))
        .collect::<Result<_>>()?;
    let attachment_count = validated.payloads.len();
    let stored_attachment_count = validated.payloads.len();
    Ok(json!({
        "revision": revision,
        "items": validated.body.items,
        "declared_revision": validated.body.revision,
        "sources": validated.body.sources,
        "checksum": opened.checksum,
        "encrypted": opened.encrypted,
        "item_count": item_count,
        "history_count": history_count,
        "history": history,
        "attachment_count": attachment_count,
        "stored_attachment_count": stored_attachment_count,
        "attachment_bytes": validated.attachment_bytes,
        "stored_attachment_bytes": stored_bytes,
    }))
}

fn encode_envelope(
    body_value: Value,
    body_bytes: &[u8],
    key: Option<[u8; 32]>,
) -> Result<PortableEnvelope> {
    let (encrypted, checksum, body) = match key {
        None => (false, attachment_hash(body_bytes), body_value),
        Some(key) => {
            let ciphertext = crate::cloud::encrypt(body_bytes, &key, PACKAGE_AAD)
                .context("failed to encrypt the portable package")?;
            (
                true,
                attachment_hash(&ciphertext),
                Value::String(STANDARD.encode(ciphertext)),
            )
        }
    };
    Ok(PortableEnvelope {
        format: FORMAT.to_string(),
        version: FORMAT_VERSION,
        encrypted,
        checksum,
        body,
    })
}

fn open_package(package: &str, key: Option<&str>) -> Result<OpenedPackage> {
    let bytes = decode_base64(package, MAX_PACKAGE_BYTES, "portable package")?;
    let envelope: PortableEnvelope = serde_json::from_slice(&bytes)
        .context("portable package is not a valid package envelope")?;
    let PortableEnvelope {
        format,
        version,
        encrypted,
        checksum,
        body,
    } = envelope;
    ensure!(
        format == FORMAT,
        "unsupported portable format `{format}`; expected `{FORMAT}`"
    );
    ensure!(
        version == FORMAT_VERSION,
        "unsupported portable format version {version}; expected {FORMAT_VERSION}"
    );
    require_sha256(&checksum, "package `checksum`")?;

    let body = if encrypted {
        let key = key
            .context("portable package is encrypted; pass `key` (64 hex characters) to open it")?;
        let key = parse_hex_key(key, "`key`")?;
        let Value::String(encoded) = body else {
            bail!("encrypted portable package has a non-string body");
        };
        let ciphertext = decode_base64(&encoded, MAX_PACKAGE_BYTES, "portable ciphertext")?;
        let actual = attachment_hash(&ciphertext);
        ensure!(
            actual == checksum,
            "portable package checksum mismatch: expected `{checksum}`, computed `{actual}`"
        );
        let plaintext = crate::cloud::decrypt(&ciphertext, &key, PACKAGE_AAD)
            .context("failed to decrypt the portable package; check the key")?;
        ensure!(
            plaintext.len() as u64 <= MAX_PACKAGE_BYTES,
            "portable package body is {} bytes, over the {MAX_PACKAGE_BYTES} byte limit",
            plaintext.len()
        );
        serde_json::from_slice(&plaintext).context("portable package body is not valid JSON")?
    } else {
        ensure!(
            key.is_none(),
            "portable package is not encrypted; omit `key`"
        );
        ensure!(
            body.is_object(),
            "portable package body must be a JSON object"
        );
        let canonical = serde_json::to_vec(&body)
            .context("failed to canonicalize the portable package body")?;
        let actual = attachment_hash(&canonical);
        ensure!(
            actual == checksum,
            "portable package checksum mismatch: expected `{checksum}`, computed `{actual}`"
        );
        body
    };

    Ok(OpenedPackage {
        encrypted,
        checksum,
        package_bytes: bytes.len() as u64,
        body,
    })
}

fn validate_portable_body(body_value: Value) -> Result<ValidatedPackage> {
    reject_unknown_item_fields(&body_value)?;
    let body: PortableBody =
        serde_json::from_value(body_value).context("portable package body is invalid")?;
    validate_text(
        &body.created_at,
        "`created_at`",
        MAX_CREATED_AT_CHARS,
        "portable body",
    )?;
    require_sha256(&body.revision, "portable body `revision`")?;
    validate_portable_section(&body.items, "selected revision")?;

    ensure!(
        body.history.len() <= MAX_HISTORY_SECTIONS,
        "portable history has {} sections, over the {MAX_HISTORY_SECTIONS} section limit",
        body.history.len()
    );
    let mut revisions = BTreeSet::new();
    revisions.insert(body.revision.as_str());
    for section in &body.history {
        require_sha256(&section.revision, "history section revision")?;
        ensure!(
            revisions.insert(section.revision.as_str()),
            "portable history repeats revision `{}`",
            section.revision
        );
        validate_portable_section(
            &section.items,
            &format!("history revision `{}`", section.revision),
        )?;
    }

    ensure!(
        body.sources.len() <= MAX_SOURCES,
        "portable package declares {} sources, over the {MAX_SOURCES} source limit",
        body.sources.len()
    );
    ensure!(
        body.sources.windows(2).all(|pair| pair[0] < pair[1]),
        "portable package `sources` must be sorted and unique"
    );
    for source in &body.sources {
        validate_source(source)?;
    }
    let mut derived_sources = BTreeSet::new();
    for item in body
        .items
        .iter()
        .chain(body.history.iter().flat_map(|section| section.items.iter()))
    {
        derived_sources.insert(item.source.clone());
    }
    let derived_sources: Vec<String> = derived_sources.into_iter().collect();
    ensure!(
        body.sources == derived_sources,
        "portable package `sources` do not match item provenance"
    );

    ensure!(
        body.attachments.len() <= MAX_PACKAGE_ATTACHMENTS,
        "portable package has {} attachments, over the {MAX_PACKAGE_ATTACHMENTS} attachment limit",
        body.attachments.len()
    );
    let mut payloads = BTreeMap::new();
    let mut attachment_bytes = 0u64;
    let mut previous: Option<&str> = None;
    for attachment in &body.attachments {
        require_sha256(&attachment.hash, "package attachment `hash`")?;
        if let Some(previous) = previous {
            ensure!(
                previous < attachment.hash.as_str(),
                "package attachments must be sorted by hash and must not repeat"
            );
        }
        previous = Some(&attachment.hash);
        validate_media_type(&attachment.media_type, "package attachment")?;
        let data = decode_base64(
            &attachment.data,
            MAX_ATTACHMENT_BYTES,
            &format!("attachment `{}` data", attachment.hash),
        )?;
        ensure!(
            data.len() as u64 == attachment.bytes,
            "attachment `{}` declares {} bytes but decodes to {}",
            attachment.hash,
            attachment.bytes,
            data.len()
        );
        let actual = attachment_hash(&data);
        ensure!(
            actual == attachment.hash,
            "attachment `{}` is corrupted: bytes hash to `{actual}`",
            attachment.hash
        );
        attachment_bytes = attachment_bytes
            .checked_add(attachment.bytes)
            .context("portable attachment size overflow")?;
        ensure!(
            attachment_bytes <= MAX_ATTACHMENT_TOTAL_BYTES,
            "portable attachments total {attachment_bytes} bytes, over the {MAX_ATTACHMENT_TOTAL_BYTES} byte limit"
        );
        payloads.insert(
            attachment.hash.clone(),
            PortablePayload {
                media_type: attachment.media_type.clone(),
                bytes: attachment.bytes,
                data,
            },
        );
    }

    let mut referenced = BTreeSet::new();
    let selected = body.items.iter();
    let historical = body.history.iter().flat_map(|section| section.items.iter());
    for item in selected.chain(historical) {
        let context = format!(
            "attachment reference source `{}`, item index {}",
            item.source, item.index
        );
        let Some(reference) = attachment_ref(item, &context)? else {
            continue;
        };
        let payload = payloads.get(&reference.hash).with_context(|| {
            format!(
                "{context} references attachment `{}` that is not in the package",
                reference.hash
            )
        })?;
        ensure!(
            payload.bytes == reference.bytes,
            "{context} declares {} bytes for attachment `{}` but the payload has {}",
            reference.bytes,
            reference.hash,
            payload.bytes
        );
        ensure!(
            payload.media_type == reference.media_type,
            "{context} declares media type `{}` for attachment `{}` but the package says `{}`",
            reference.media_type,
            reference.hash,
            payload.media_type
        );
        referenced.insert(reference.hash);
    }
    for hash in payloads.keys() {
        ensure!(
            referenced.contains(hash),
            "portable package attachment `{hash}` is not referenced by any item"
        );
    }
    Ok(ValidatedPackage {
        body,
        payloads,
        attachment_bytes,
    })
}

fn validate_portable_section(items: &[Item], context: &str) -> Result<()> {
    ensure!(!items.is_empty(), "{context} has no items");
    ensure!(
        items.len() <= MAX_ITEMS_PER_SECTION,
        "{context} has {} items, over the {MAX_ITEMS_PER_SECTION} item limit",
        items.len()
    );
    validate_items(items).with_context(|| format!("{context} contains an invalid item"))?;
    let mut value_bytes = 0usize;
    for (position, item) in items.iter().enumerate() {
        let item_context = format!("{context} item {}", position + 1);
        validate_source(&item.source)
            .with_context(|| format!("{item_context} has an invalid source"))?;
        require_sha256(
            &item.revision,
            &format!("{item_context} provenance revision"),
        )?;
        ensure!(
            item.value.is_object(),
            "{item_context} value must be a JSON object"
        );
        let encoded = serde_json::to_vec(&item.value)
            .with_context(|| format!("{item_context} value cannot be encoded"))?;
        value_bytes = value_bytes
            .checked_add(encoded.len())
            .context("section value size overflow")?;
        ensure!(
            value_bytes <= MAX_SECTION_VALUE_BYTES,
            "{context} values total {value_bytes} bytes, over the {MAX_SECTION_VALUE_BYTES} byte limit"
        );
    }
    Ok(())
}

fn reject_unknown_item_fields(body: &Value) -> Result<()> {
    let object = body
        .as_object()
        .context("portable package body must be a JSON object")?;
    let items = object
        .get("items")
        .and_then(Value::as_array)
        .context("portable package body is missing an `items` array")?;
    reject_unknown_item_keys(items, "portable body items")?;
    if let Some(history) = object.get("history") {
        let history = history
            .as_array()
            .context("portable history must be an array")?;
        for (position, section) in history.iter().enumerate() {
            let section = section.as_object().with_context(|| {
                format!("history section {} must be a JSON object", position + 1)
            })?;
            for key in section.keys() {
                ensure!(
                    key == "revision" || key == "items",
                    "history section {} has unknown field `{key}`",
                    position + 1
                );
            }
            let items = section
                .get("items")
                .and_then(Value::as_array)
                .with_context(|| {
                    format!(
                        "history section {} is missing an `items` array",
                        position + 1
                    )
                })?;
            reject_unknown_item_keys(items, &format!("history section {}", position + 1))?;
        }
    }
    Ok(())
}

fn reject_unknown_item_keys(items: &[Value], context: &str) -> Result<()> {
    const ALLOWED: [&str; 5] = ["source", "revision", "index", "kind", "value"];
    for (position, item) in items.iter().enumerate() {
        let object = item
            .as_object()
            .with_context(|| format!("{context} item {} must be a JSON object", position + 1))?;
        for key in object.keys() {
            ensure!(
                ALLOWED.contains(&key.as_str()),
                "{context} item {} has unknown field `{key}`",
                position + 1
            );
        }
    }
    Ok(())
}

fn collect_portable_attachments<'a>(
    conn: &Connection,
    items: impl Iterator<Item = &'a Item>,
    context: &str,
) -> Result<CollectedAttachments> {
    let mut manifest: BTreeMap<String, (String, u64)> = BTreeMap::new();
    for (position, item) in items.enumerate() {
        let item_context = format!("{context} item {} (index {})", position + 1, item.index);
        let Some(reference) = attachment_ref(item, &item_context)? else {
            continue;
        };
        match manifest.entry(reference.hash.clone()) {
            Entry::Occupied(entry) => {
                let (media_type, bytes) = entry.get();
                ensure!(
                    *media_type == reference.media_type,
                    "{item_context} references attachment `{}` with conflicting media types",
                    entry.key()
                );
                ensure!(
                    *bytes == reference.bytes,
                    "{item_context} references attachment `{}` with conflicting sizes",
                    entry.key()
                );
            }
            Entry::Vacant(entry) => {
                entry.insert((reference.media_type, reference.bytes));
            }
        }
    }

    let mut entries = Vec::with_capacity(manifest.len());
    let mut total_bytes = 0u64;
    for (hash, (media_type, bytes)) in manifest {
        let data = store::blob(conn, &hash)
            .with_context(|| format!("attachment `{hash}` is not stored"))?;
        ensure!(
            data.len() as u64 <= MAX_ATTACHMENT_BYTES,
            "attachment `{hash}` is {} bytes, over the {MAX_ATTACHMENT_BYTES} byte limit",
            data.len()
        );
        ensure!(
            data.len() as u64 == bytes,
            "attachment `{hash}` declares {bytes} bytes but stores {}",
            data.len()
        );
        let actual = attachment_hash(&data);
        ensure!(
            actual == hash,
            "stored attachment `{hash}` is corrupted: bytes hash to `{actual}`"
        );
        total_bytes = total_bytes
            .checked_add(bytes)
            .context("portable attachment size overflow")?;
        ensure!(
            total_bytes <= MAX_ATTACHMENT_TOTAL_BYTES,
            "portable attachments total {total_bytes} bytes, over the {MAX_ATTACHMENT_TOTAL_BYTES} byte limit"
        );
        entries.push(PortableAttachment {
            hash,
            media_type,
            bytes,
            data: STANDARD.encode(data),
        });
    }
    ensure!(
        entries.len() <= MAX_PACKAGE_ATTACHMENTS,
        "portable export has {} attachments, over the {MAX_PACKAGE_ATTACHMENTS} attachment limit",
        entries.len()
    );
    Ok(CollectedAttachments {
        entries,
        total_bytes,
    })
}

fn attachment_ref(item: &Item, context: &str) -> Result<Option<AttachmentRef>> {
    let Some(object) = item.value.as_object() else {
        bail!("{context} value must be a JSON object");
    };
    if object.get("kind").and_then(Value::as_str) != Some("attachment") {
        return Ok(None);
    }
    const ALLOWED: [&str; 6] = ["kind", "media_type", "name", "at", "hash", "bytes"];
    for key in object.keys() {
        ensure!(
            ALLOWED.contains(&key.as_str()),
            "{context} attachment event has unknown field `{key}`"
        );
    }
    let media_type = object
        .get("media_type")
        .and_then(Value::as_str)
        .with_context(|| format!("{context} attachment event is missing a string `media_type`"))?;
    validate_media_type(media_type, context)?;
    let hash = object
        .get("hash")
        .and_then(Value::as_str)
        .with_context(|| format!("{context} attachment event is missing a string `hash`"))?;
    require_sha256(hash, &format!("{context} attachment `hash`"))?;
    let bytes = object
        .get("bytes")
        .and_then(Value::as_u64)
        .with_context(|| format!("{context} attachment event is missing a non-negative `bytes`"))?;
    ensure!(
        bytes <= MAX_ATTACHMENT_BYTES,
        "{context} attachment declares {bytes} bytes, over the {MAX_ATTACHMENT_BYTES} byte limit"
    );
    let name = optional_string(object, "name", context)?;
    if let Some(name) = name.as_deref() {
        validate_attachment_name(name, context)?;
    }
    let at = optional_string(object, "at", context)?;
    if let Some(at) = at.as_deref() {
        validate_text(at, "`at`", MAX_TIMESTAMP_CHARS, context)?;
    }
    Ok(Some(AttachmentRef {
        index: item.index,
        source: item.source.clone(),
        origin_revision: item.revision.clone(),
        hash: hash.to_string(),
        media_type: media_type.to_string(),
        name,
        at,
        bytes,
    }))
}

fn collect_refs(items: &[Item], context: &str) -> Result<Vec<AttachmentRef>> {
    let mut refs = Vec::new();
    for (position, item) in items.iter().enumerate() {
        let item_context = format!("{context} item {}", position + 1);
        if let Some(reference) = attachment_ref(item, &item_context)? {
            refs.push(reference);
        }
    }
    Ok(refs)
}

fn optional_string(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<String>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => bail!("{context} field `{key}` must be a string"),
    }
}

fn attach_source(items: &[Item], requested: Option<&str>) -> Result<String> {
    if let Some(source) = requested {
        validate_source(source)?;
    }
    let sources: BTreeSet<&str> = items.iter().map(|item| item.source.as_str()).collect();
    match requested {
        Some(source) => {
            if !items.is_empty() {
                ensure!(
                    sources.contains(source),
                    "source `{source}` is not part of the revision"
                );
            }
            Ok(source.to_string())
        }
        None => match sources.len() {
            1 => Ok(sources
                .into_iter()
                .next()
                .context("source set disappeared")?
                .to_string()),
            0 => bail!("attachment_attach needs an explicit `source` because the revision is empty"),
            _ => bail!(
                "attachment_attach needs an explicit `source` because the revision mixes {} sources",
                sources.len()
            ),
        },
    }
}

fn next_item_index(items: &[Item], source: &str) -> Result<u64> {
    let highest = items
        .iter()
        .filter(|item| item.source == source)
        .map(|item| item.index)
        .max()
        .unwrap_or(0);
    highest
        .checked_add(1)
        .context("attachment position overflow")
}

fn requested_hashes(request: ReadRequest) -> Result<Vec<String>> {
    let hashes = match (request.hash, request.hashes) {
        (Some(hash), None) => vec![hash],
        (None, Some(hashes)) => hashes,
        (None, None) => bail!("provide either `hash` or `hashes`"),
        (Some(_), Some(_)) => bail!("provide either `hash` or `hashes`, not both"),
    };
    ensure!(!hashes.is_empty(), "`hashes` must not be empty");
    ensure!(
        hashes.len() <= MAX_READ_ATTACHMENTS,
        "`hashes` has {} entries, over the {MAX_READ_ATTACHMENTS} attachment limit",
        hashes.len()
    );
    let mut seen = BTreeSet::new();
    for hash in &hashes {
        require_sha256(hash, "attachment `hash`")?;
        ensure!(
            seen.insert(hash.clone()),
            "attachment `hash` `{hash}` is repeated"
        );
    }
    Ok(hashes)
}

fn load_verified_attachments(
    conn: &Connection,
    hashes: &[String],
) -> Result<Vec<(String, Vec<u8>)>> {
    let mut payloads = Vec::with_capacity(hashes.len());
    let mut total_bytes = 0u64;
    for hash in hashes {
        let data = store::blob(conn, hash)
            .with_context(|| format!("attachment `{hash}` is not stored"))?;
        let actual = attachment_hash(&data);
        ensure!(
            actual == *hash,
            "stored attachment `{hash}` is corrupted: bytes hash to `{actual}`"
        );
        total_bytes = total_bytes
            .checked_add(data.len() as u64)
            .context("attachment batch size overflow")?;
        ensure!(
            total_bytes <= MAX_ATTACHMENT_TOTAL_BYTES,
            "attachment batch totals {total_bytes} bytes, over the {MAX_ATTACHMENT_TOTAL_BYTES} byte limit"
        );
        payloads.push((hash.clone(), data));
    }
    Ok(payloads)
}

fn sum_attachment_bytes(bytes: impl Iterator<Item = u64>) -> Result<u64> {
    let mut total = 0u64;
    for bytes in bytes {
        total = total
            .checked_add(bytes)
            .context("attachment byte count overflow")?;
    }
    Ok(total)
}

fn decode_base64(text: &str, limit_bytes: u64, what: &str) -> Result<Vec<u8>> {
    let max_chars = limit_bytes.div_ceil(3) * 4;
    ensure!(
        text.len() as u64 <= max_chars,
        "{what} is too large ({} base64 characters, over the {max_chars} character limit)",
        text.len()
    );
    let bytes = STANDARD
        .decode(text)
        .with_context(|| format!("{what} is not valid base64"))?;
    ensure!(
        bytes.len() as u64 <= limit_bytes,
        "{what} decodes to {} bytes, over the {limit_bytes} byte limit",
        bytes.len()
    );
    Ok(bytes)
}

fn validate_source(value: &str) -> Result<()> {
    validate_text(value, "`source`", MAX_SOURCE_CHARS, "item")
}

fn validate_media_type(value: &str, context: &str) -> Result<()> {
    validate_text(value, "`media_type`", MAX_MEDIA_TYPE_CHARS, context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn database() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory database");
        store::init(&conn).expect("initialize the revision store");
        conn
    }

    fn hex(byte: u8) -> String {
        format!("{byte:02x}").repeat(32)
    }

    fn message_item(source: &str, revision: &str, index: u64) -> Item {
        Item {
            source: source.to_string(),
            revision: revision.to_string(),
            index,
            kind: "event".to_string(),
            record_ref: None,
            value: json!({
                "kind": "message",
                "role": "user",
                "text": "hello",
                "at": null,
            }),
        }
    }

    fn seed(conn: &Connection, items: &[Item]) -> String {
        store::save(conn, items).expect("save the seed revision")
    }

    fn revision_of(result: &Value) -> String {
        result["revision"]
            .as_str()
            .expect("result revision")
            .to_string()
    }

    fn attach(conn: &Connection, revision: &str, data: &[u8], name: &str) -> Value {
        execute(
            conn,
            json!({
                "op": "attachment_attach",
                "revision": revision,
                "media_type": "image/png",
                "name": name,
                "data": STANDARD.encode(data),
            }),
        )
        .expect("attach the payload")
    }

    fn list(conn: &Connection, revision: &str) -> Value {
        execute(conn, json!({"op":"attachment_list","revision":revision}))
            .expect("list attachments")
    }

    fn read(conn: &Connection, hash: &str) -> Value {
        execute(conn, json!({"op":"attachment_read","hash":hash})).expect("read attachment")
    }

    fn export(conn: &Connection, revision: &str, history: &[&str], key: Option<&str>) -> Value {
        let mut request = json!({
            "op": "portable_export",
            "revision": revision,
            "history": history,
        });
        if let Some(key) = key {
            request["key"] = Value::String(key.to_string());
        }
        execute(conn, request).expect("export the portable package")
    }

    fn rewrite_body(package: &str, mutate: impl FnOnce(&mut Value)) -> String {
        let bytes = STANDARD.decode(package).expect("decode the package");
        let mut envelope: Value = serde_json::from_slice(&bytes).expect("parse the envelope");
        {
            let body = envelope.get_mut("body").expect("package body");
            mutate(body);
        }
        let canonical = serde_json::to_vec(envelope.get("body").expect("package body"))
            .expect("serialize the body");
        let object = envelope.as_object_mut().expect("envelope object");
        object.insert(
            "checksum".to_string(),
            Value::String(attachment_hash(&canonical)),
        );
        STANDARD.encode(serde_json::to_vec(&envelope).expect("serialize the envelope"))
    }

    #[test]
    fn attach_list_read_verify_and_detach() {
        let conn = database();
        let base = seed(&conn, &[message_item("session-a", &hex(1), 1)]);
        let payload = b"hello attachment";
        let hash = attachment_hash(payload);

        let attached = attach(&conn, &base, payload, "note.txt");
        let attached_revision = revision_of(&attached);
        assert_eq!(attached["attachment"]["hash"].as_str(), Some(hash.as_str()));
        assert_eq!(attached["attachment"]["index"].as_u64(), Some(2));
        assert_eq!(attached["items"].as_array().map(Vec::len), Some(2));

        let listed = list(&conn, &attached_revision);
        let entries = listed["attachments"].as_array().expect("attachment list");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["hash"].as_str(), Some(hash.as_str()));
        assert_eq!(entries[0]["index"].as_u64(), Some(2));

        let read_result = read(&conn, &hash);
        assert_eq!(
            read_result["attachments"][0]["data"].as_str(),
            Some(STANDARD.encode(payload).as_str())
        );

        let verified = execute(&conn, json!({"op":"attachment_verify","hash":hash}))
            .expect("verify the attachment");
        assert_eq!(verified["attachments"][0]["verified"].as_bool(), Some(true));

        let refs = execute(&conn, json!({"op":"attachment_refs","hash":hash}))
            .expect("look up attachment references");
        assert!(refs["count"].as_u64().expect("reference count") >= 1);

        let detached = execute(
            &conn,
            json!({"op":"attachment_detach","revision":attached_revision,"index":2}),
        )
        .expect("detach the attachment");
        assert_eq!(detached["remaining_refs"].as_u64(), Some(0));
        assert_eq!(detached["items"].as_array().map(Vec::len), Some(1));
        let detached_revision = revision_of(&detached);
        assert_eq!(
            list(&conn, &detached_revision)["attachments"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
    }

    #[test]
    fn same_payload_at_two_positions_survives_one_detach() {
        let conn = database();
        let base = seed(&conn, &[message_item("session-a", &hex(1), 1)]);
        let payload = b"shared payload";
        let hash = attachment_hash(payload);

        let first = attach(&conn, &base, payload, "first.png");
        let first_revision = revision_of(&first);
        let second = attach(&conn, &first_revision, payload, "second.png");
        assert_eq!(second["attachment"]["index"].as_u64(), Some(3));
        let second_revision = revision_of(&second);
        assert_eq!(
            list(&conn, &second_revision)["attachments"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );

        let detached = execute(
            &conn,
            json!({"op":"attachment_detach","revision":second_revision,"index":2}),
        )
        .expect("detach the first reference");
        assert_eq!(detached["remaining_refs"].as_u64(), Some(1));
        let detached_revision = revision_of(&detached);
        let listed = list(&conn, &detached_revision);
        let entries = listed["attachments"].as_array().expect("attachment list");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["hash"].as_str(), Some(hash.as_str()));
        assert_eq!(
            read(&conn, &hash)["attachments"][0]["data"].as_str(),
            Some(STANDARD.encode(payload).as_str())
        );
    }

    #[test]
    fn attach_rejects_a_mismatch_and_keeps_the_revision() {
        let conn = database();
        let base = seed(&conn, &[message_item("session-a", &hex(1), 1)]);

        let error = execute(
            &conn,
            json!({
                "op":"attachment_attach",
                "revision":base,
                "media_type":"image/png",
                "data":STANDARD.encode(b"payload"),
                "expected_hash":hex(9),
            }),
        )
        .expect_err("hash mismatch must fail");
        assert!(error.to_string().contains("hash mismatch"));
        assert_eq!(store::items(&conn, &base).expect("reload base").len(), 1);

        let error = execute(
            &conn,
            json!({
                "op":"attachment_attach",
                "revision":base,
                "media_type":"image/png",
                "data":"not base64",
            }),
        )
        .expect_err("invalid base64 must fail");
        assert!(error.to_string().contains("base64"));

        let error = execute(
            &conn,
            json!({
                "op":"attachment_detach",
                "revision":base,
                "index":1,
            }),
        )
        .expect_err("a message is not an attachment");
        assert!(error.to_string().contains("not an attachment"));
    }

    #[test]
    fn portable_round_trip_keeps_items_and_attachments() {
        let conn = database();
        let base = seed(&conn, &[message_item("session-a", &hex(1), 1)]);
        let first_payload = b"first";
        let second_payload = b"second";
        let first = attach(&conn, &base, first_payload, "one.txt");
        let first_revision = revision_of(&first);
        let second = attach(&conn, &first_revision, second_payload, "two.txt");
        let second_revision = revision_of(&second);

        let exported = export(&conn, &second_revision, &[base.as_str()], None);
        assert_eq!(exported["encrypted"].as_bool(), Some(false));
        assert_eq!(exported["history_count"].as_u64(), Some(1));
        assert_eq!(exported["attachment_count"].as_u64(), Some(2));
        assert_eq!(
            exported["attachment_bytes"].as_u64(),
            Some((first_payload.len() + second_payload.len()) as u64)
        );
        let package = exported["package"]
            .as_str()
            .expect("exported package")
            .to_string();

        let verified = execute(&conn, json!({"op":"portable_verify","package":package}))
            .expect("verify the portable package");
        assert_eq!(verified["valid"].as_bool(), Some(true));
        assert_eq!(verified["history_count"].as_u64(), Some(1));
        assert_eq!(
            verified["item_count"].as_u64(),
            exported["items"].as_array().map(|items| items.len() as u64)
        );

        let imported = execute(&conn, json!({"op":"portable_import","package":package}))
            .expect("import the portable package");
        assert_eq!(imported["items"], exported["items"]);
        assert_eq!(
            imported["declared_revision"].as_str(),
            Some(second_revision.as_str())
        );
        assert_eq!(imported["history"][0].as_str(), Some(base.as_str()));
        assert_eq!(imported["stored_attachment_count"].as_u64(), Some(2));
        let hash = attachment_hash(first_payload);
        assert_eq!(
            read(&conn, &hash)["attachments"][0]["data"].as_str(),
            Some(STANDARD.encode(first_payload).as_str())
        );
    }

    #[test]
    fn encrypted_package_requires_the_key() {
        let conn = database();
        let base = seed(&conn, &[message_item("session-a", &hex(1), 1)]);
        let payload = b"secret payload";
        let attached = attach(&conn, &base, payload, "secret.bin");
        let attached_revision = revision_of(&attached);
        let key = "ab".repeat(32);

        let exported = export(&conn, &attached_revision, &[], Some(key.as_str()));
        assert_eq!(exported["encrypted"].as_bool(), Some(true));
        let package = exported["package"]
            .as_str()
            .expect("exported package")
            .to_string();

        let error = execute(&conn, json!({"op":"portable_verify","package":package}))
            .expect_err("an encrypted package needs a key");
        assert!(error.to_string().contains("encrypted"));

        let error = execute(
            &conn,
            json!({"op":"portable_verify","package":package,"key":"cd".repeat(32)}),
        )
        .expect_err("a wrong key must fail");
        assert!(error.to_string().contains("decrypt"));

        let verified = execute(
            &conn,
            json!({"op":"portable_verify","package":package,"key":key}),
        )
        .expect("verify with the right key");
        assert_eq!(verified["valid"].as_bool(), Some(true));
        assert_eq!(verified["encrypted"].as_bool(), Some(true));

        let imported = execute(
            &conn,
            json!({"op":"portable_import","package":package,"key":key}),
        )
        .expect("import with the right key");
        assert_eq!(imported["encrypted"].as_bool(), Some(true));
        assert_eq!(imported["stored_attachment_count"].as_u64(), Some(1));
    }

    #[test]
    fn verify_rejects_tampered_checksums_and_references() {
        let conn = database();
        let base = seed(&conn, &[message_item("session-a", &hex(1), 1)]);
        let attached = attach(&conn, &base, b"payload", "shot.png");
        let attached_revision = revision_of(&attached);
        let exported = export(&conn, &attached_revision, &[], None);
        let package = exported["package"]
            .as_str()
            .expect("exported package")
            .to_string();

        let bytes = STANDARD
            .decode(&package)
            .expect("decode the exported package");
        let mut envelope: Value = serde_json::from_slice(&bytes).expect("parse the envelope");
        envelope
            .as_object_mut()
            .expect("envelope object")
            .insert("checksum".to_string(), Value::String(hex(0)));
        let tampered = STANDARD.encode(serde_json::to_vec(&envelope).expect("encode envelope"));
        let error = execute(&conn, json!({"op":"portable_verify","package":tampered}))
            .expect_err("a broken checksum must fail");
        assert!(error.to_string().contains("checksum"));

        let tampered = rewrite_body(&package, |body| {
            let items = body["items"].as_array_mut().expect("items");
            let attachment = items
                .iter_mut()
                .find(|item| item["value"]["kind"] == json!("attachment"))
                .expect("attachment item");
            attachment["value"]["hash"] = Value::String(hex(9));
        });
        let error = execute(&conn, json!({"op":"portable_verify","package":tampered}))
            .expect_err("a forged reference must fail");
        assert!(error.to_string().contains("not in the package"));

        let tampered = rewrite_body(&package, |body| {
            body["sources"] = json!(["session-b"]);
        });
        let error = execute(&conn, json!({"op":"portable_verify","package":tampered}))
            .expect_err("forged sources must fail");
        assert!(error.to_string().contains("do not match item provenance"));

        let tampered = rewrite_body(&package, |body| {
            let orphan = b"orphan payload";
            let hash = attachment_hash(orphan);
            let object = body.as_object_mut().expect("body object");
            let attachments = object
                .get_mut("attachments")
                .and_then(Value::as_array_mut)
                .expect("attachments");
            attachments.push(json!({
                "hash": hash,
                "media_type": "text/plain",
                "bytes": orphan.len(),
                "data": STANDARD.encode(orphan),
            }));
            attachments.sort_by(|left, right| left["hash"].as_str().cmp(&right["hash"].as_str()));
        });
        let error = execute(&conn, json!({"op":"portable_verify","package":tampered}))
            .expect_err("an unreferenced payload must fail");
        assert!(error.to_string().contains("not referenced"));

        let tampered = rewrite_body(&package, |body| {
            let items = body["items"].as_array_mut().expect("items");
            let attachment = items
                .iter_mut()
                .find(|item| item["value"]["kind"] == json!("attachment"))
                .expect("attachment item");
            attachment["value"]["name"] = Value::String("../escape.png".to_string());
        });
        let error = execute(&conn, json!({"op":"portable_verify","package":tampered}))
            .expect_err("a path escape must fail");
        assert!(error.to_string().contains("single path component"));

        let tampered = rewrite_body(&package, |body| {
            let attachments = body["attachments"].as_array_mut().expect("attachments");
            let first = attachments[0].clone();
            attachments.push(first);
        });
        let error = execute(&conn, json!({"op":"portable_verify","package":tampered}))
            .expect_err("a repeated payload must fail");
        assert!(error.to_string().contains("must not repeat"));
    }

    #[test]
    fn export_rejects_repeated_history() {
        let conn = database();
        let base = seed(&conn, &[message_item("session-a", &hex(1), 1)]);
        let attached = attach(&conn, &base, b"payload", "shot.png");
        let attached_revision = revision_of(&attached);

        let error = execute(
            &conn,
            json!({
                "op":"portable_export",
                "revision":attached_revision,
                "history":[base, base],
            }),
        )
        .expect_err("repeated history must fail");
        assert!(error.to_string().contains("repeats revision"));

        let error = execute(
            &conn,
            json!({
                "op":"portable_export",
                "revision":attached_revision,
                "history":[attached_revision],
            }),
        )
        .expect_err("history must not repeat the selected revision");
        assert!(error.to_string().contains("repeats revision"));
    }

    #[test]
    fn limits_reject_oversized_values() {
        assert!(decode_base64("AAAA", 1, "value").is_err());
        assert!(validate_attachment_name("../escape.png", "test").is_err());
        assert!(require_sha256(&"a".repeat(63), "hash").is_err());
        assert!(parse_hex_key(&"zz".repeat(32), "`key`").is_err());
    }
}
