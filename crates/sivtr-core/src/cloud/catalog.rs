//! Encrypted catalog entries and canonical session JSONL helpers.

use super::*;
pub(crate) const CATALOG_KEY: &str = "catalog.json.enc";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkRef {
    pub hash: String,
    pub bytes: u64,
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
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub schema_version: u32,
    pub device_id: String,
    pub generation: u64,
    pub created_at: String,
    pub sessions: Vec<SessionEntry>,
}

pub fn read_catalog(backend: &dyn CloudBackend, key: &[u8; 32]) -> Result<Catalog> {
    let Some(envelope) = backend.get(CATALOG_KEY)? else {
        return Ok(Catalog::default());
    };
    let plaintext = decrypt(&envelope, key, &manifest_aad())?;
    let json = decompress(&plaintext).context("Failed to decompress cloud catalog")?;
    let manifest: Catalog =
        serde_json::from_slice(&json).context("Failed to parse cloud catalog")?;
    ensure!(
        manifest.schema_version == SCHEMA_VERSION,
        "unsupported cloud catalog schema version {}",
        manifest.schema_version
    );
    Ok(manifest)
}

pub(crate) fn session_hash(jsonl: &[u8], usage_json: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(jsonl);
    hasher.update(usage_json);
    hex_digest(&hasher.finalize())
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

pub(crate) fn canonical_jsonl(records: &[WorkRecord]) -> Result<Vec<u8>> {
    let mut ordered: Vec<&WorkRecord> = records.iter().collect();
    // Record indices are numeric; string ordering puts 10 before 2.
    ordered.sort_by_cached_key(|record| (record.work_ref.index(), record.work_ref.to_string()));
    let mut output = Vec::new();
    for record in ordered {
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
    use super::canonical_jsonl;

    #[test]
    fn canonical_jsonl_orders_records_by_numeric_index() {
        let records: Vec<_> = (1..=12)
            .map(|index| {
                crate::test_fixtures::terminal_record("numeric-order", index, "record", "m")
            })
            .collect();
        let bytes = canonical_jsonl(&records).expect("serialize records");
        let text = String::from_utf8(bytes).expect("utf8");
        let indices: Vec<usize> = text
            .lines()
            .map(|line| {
                let record: crate::record::WorkRecord =
                    serde_json::from_str(line).expect("parse record");
                record.work_ref.index()
            })
            .collect();
        assert_eq!(indices, (1..=12).collect::<Vec<_>>());
    }
}
