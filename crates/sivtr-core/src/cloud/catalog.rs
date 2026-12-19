//! Encrypted catalog entries and canonical session JSONL helpers.

use super::*;
pub(crate) const CATALOG_KEY: &str = "catalog.json.enc";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkRef {
    pub hash: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentEntry {
    pub hash: String,
    pub media_type: String,
    pub name: Option<String>,
    pub at: Option<String>,
    pub bytes: u64,
    pub chunks: Vec<ChunkRef>,
}

impl AttachmentEntry {
    pub(crate) fn from_stored(
        attachment: &crate::archive::session_log::StoredAttachment,
        chunks: Vec<ChunkRef>,
    ) -> Self {
        Self {
            hash: attachment.hash.clone(),
            media_type: attachment.media_type.clone(),
            name: attachment.name.clone(),
            at: attachment.at.clone(),
            bytes: attachment.data.len() as u64,
            chunks,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntry {
    pub provider: String,
    pub session_id: String,
    pub source_path: String,
    pub cwd: Option<String>,
    pub workspace_key: String,
    pub title: Option<String>,
    pub project: String,
    pub starred: bool,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub content_hash: String,
    pub usage_events: Vec<crate::usage::UsageEvent>,
    pub record_count: usize,
    pub preview: String,
    pub chunks: Vec<ChunkRef>,
    /// Attachment payloads carried by an opt-in share or cloud copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<AttachmentEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tombstone {
    pub provider: String,
    pub session_id: String,
    pub content_hash: String,
    pub removed_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub schema_version: u32,
    pub device_id: String,
    pub generation: u64,
    pub created_at: String,
    pub sessions: Vec<SessionEntry>,
    /// Sessions removed from the catalog. A local cache that still holds the
    /// same content must not re-upload them on the next push.
    #[serde(default)]
    pub tombstones: Vec<Tombstone>,
}

pub fn read_catalog(backend: &dyn CloudBackend, key: &[u8; 32]) -> Result<Catalog> {
    Ok(read_catalog_if_present(backend, key)?.unwrap_or_default())
}

/// Read and decrypt the cloud catalog, distinguishing a missing catalog from
/// one that fails authentication under `key`. Key installation and write
/// admission must not treat a missing catalog as an empty readable library.
pub(crate) fn read_catalog_if_present(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<Option<Catalog>> {
    let Some(envelope) = backend.get(CATALOG_KEY)? else {
        return Ok(None);
    };
    let plaintext = decrypt(&envelope, key, &manifest_aad())?;
    let json =
        decompress(&plaintext, ChunkCodec::Zstd).context("Failed to decompress cloud catalog")?;
    let manifest: Catalog =
        serde_json::from_slice(&json).context("Failed to parse cloud catalog")?;
    ensure!(
        manifest.schema_version == SCHEMA_VERSION,
        "unsupported cloud catalog schema version {}",
        manifest.schema_version
    );
    Ok(Some(manifest))
}

pub(crate) fn session_hash(jsonl: &[u8], usage_json: &[u8]) -> String {
    session_hash_with(jsonl, usage_json, &[])
}

pub(crate) fn session_hash_with(
    jsonl: &[u8],
    usage_json: &[u8],
    attachment_manifest: &[u8],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(jsonl);
    hasher.update(usage_json);
    if !attachment_manifest.is_empty() {
        hasher.update(b"\0sivtr-attachments\0");
        hasher.update(attachment_manifest);
    }
    hex_digest(&hasher.finalize())
}

#[derive(Serialize)]
struct AttachmentManifestItem<'a> {
    hash: &'a str,
    media_type: &'a str,
    name: Option<&'a str>,
    at: Option<&'a str>,
}

fn encode_manifest(items: Vec<AttachmentManifestItem<'_>>) -> Result<Vec<u8>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    serde_json::to_vec(&items).context("failed to encode the attachment manifest")
}

pub(crate) fn attachment_manifest(
    attachments: &[crate::archive::session_log::StoredAttachment],
) -> Result<Vec<u8>> {
    encode_manifest(
        attachments
            .iter()
            .map(|attachment| AttachmentManifestItem {
                hash: &attachment.hash,
                media_type: &attachment.media_type,
                name: attachment.name.as_deref(),
                at: attachment.at.as_deref(),
            })
            .collect(),
    )
}

pub(crate) fn attachment_manifest_for_entry(entry: &SessionEntry) -> Result<Vec<u8>> {
    encode_manifest(
        entry
            .attachments
            .iter()
            .map(|attachment| AttachmentManifestItem {
                hash: &attachment.hash,
                media_type: &attachment.media_type,
                name: attachment.name.as_deref(),
                at: attachment.at.as_deref(),
            })
            .collect(),
    )
}

pub(crate) fn session_preview(records: &[WorkRecord]) -> String {
    const LIMIT: usize = 4096;
    let mut preview = String::new();
    let mut count = 0usize;
    for record in records {
        if count >= LIMIT {
            break;
        }
        if !preview.is_empty() {
            preview.push('\n');
            count += 1;
        }
        for ch in record.combined_text().chars() {
            if count >= LIMIT {
                break;
            }
            preview.push(ch);
            count += 1;
        }
    }
    preview
}

/// Sync serialization order. Cloud catalogs store content hashes computed from
/// this ordering, so it must stay string-ordered for backward compatibility;
/// changing it makes unchanged sessions look modified during pull/verify.
pub(crate) fn canonical_jsonl(records: &[WorkRecord]) -> Result<Vec<u8>> {
    let mut ordered: Vec<&WorkRecord> = records.iter().collect();
    ordered.sort_by_cached_key(|record| record.work_ref.to_string());
    write_jsonl(ordered)
}

/// Hosted share serialization order. Record indices are numeric; string
/// ordering puts 10 before 2, so new bundles sort by the record index.
pub(crate) fn canonical_jsonl_ordered(records: &[WorkRecord]) -> Result<Vec<u8>> {
    let mut ordered: Vec<&WorkRecord> = records.iter().collect();
    ordered.sort_by_cached_key(|record| (record.work_ref.index(), record.work_ref.to_string()));
    write_jsonl(ordered)
}

fn write_jsonl(records: Vec<&WorkRecord>) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    for record in records {
        serde_json::to_writer(&mut output, record).context("Failed to serialize cloud record")?;
        output.push(b'\n');
    }
    Ok(output)
}

pub(crate) fn parse_jsonl(bytes: &[u8], session_id: &str) -> Result<Vec<WorkRecord>> {
    let text = std::str::from_utf8(bytes).context("Backup session is not valid UTF-8")?;
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            serde_json::from_str(line).with_context(|| {
                format!(
                    "Failed to parse record {} of cloud session {session_id}",
                    index + 1
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{canonical_jsonl, canonical_jsonl_ordered};

    fn record_indices(bytes: Vec<u8>) -> Vec<usize> {
        String::from_utf8(bytes)
            .expect("utf8")
            .lines()
            .map(|line| {
                let record: crate::record::WorkRecord =
                    serde_json::from_str(line).expect("parse record");
                record.work_ref.index()
            })
            .collect()
    }

    fn numeric_records() -> Vec<crate::record::WorkRecord> {
        (1..=12)
            .map(|index| {
                crate::test_fixtures::terminal_record("numeric-order", index, "record", "m")
            })
            .collect()
    }

    #[test]
    fn hosted_serializer_orders_records_by_numeric_index() {
        let bytes = canonical_jsonl_ordered(&numeric_records()).expect("serialize records");
        assert_eq!(record_indices(bytes), (1..=12).collect::<Vec<_>>());
    }

    #[test]
    fn sync_serializer_keeps_legacy_string_order() {
        let bytes = canonical_jsonl(&numeric_records()).expect("serialize records");
        assert_eq!(
            record_indices(bytes),
            vec![1, 10, 11, 12, 2, 3, 4, 5, 6, 7, 8, 9]
        );
    }
}
