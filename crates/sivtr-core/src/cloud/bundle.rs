//! Hosted read-only share bundles and record-level selection.

use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostedChunk {
    /// Provider owning the session.
    pub provider: String,
    pub session_id: String,
    pub hash: String,
    pub envelope: Vec<u8>,
}

/// Encrypted payload uploaded to the hosted share service. The service holds
/// the capability recipient key; nothing here is plaintext session data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostedShareBundle {
    pub schema_version: u32,
    pub capability: Capability,
    pub chunks: Vec<HostedChunk>,
    /// Digest of the plaintext selection, used to recognize an already
    /// accepted bundle when a revoke races a stale refresh.
    #[serde(default)]
    pub content_hash: String,
}

/// One selected session with only the records/parts that should be shared.
#[derive(Debug, Clone)]
pub struct ShareSessionSelection {
    pub row: store::SessionRow,
    pub records: Vec<WorkRecord>,
    pub attachments: Vec<crate::archive::session_log::StoredAttachment>,
}

/// How a share selection was requested. Persisting this lets a live share
/// rebuild the same selection after the archive changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareSource {
    Scope(CapabilityScope),
    Refs(Vec<WorkRef>),
}

/// Canonical record-level share selection. `scope` is capability metadata
/// only; every entry point loads records through this same representation.
#[derive(Debug, Clone)]
pub struct ShareSelection {
    pub scope: CapabilityScope,
    pub source: ShareSource,
    pub sessions: Vec<ShareSessionSelection>,
    pub include_attachments: bool,
}

/// Deterministic digest of the records and metadata a share publishes.
pub fn selection_digest(selection: &ShareSelection) -> Result<String> {
    fn text(hasher: &mut Sha256, value: &str) {
        hasher.update(value.as_bytes());
        hasher.update([0]);
    }
    let mut hasher = Sha256::new();
    text(&mut hasher, &selection.scope.label());
    for selected in &selection.sessions {
        let row = &selected.row;
        text(&mut hasher, &row.provider);
        text(&mut hasher, &row.session_id);
        text(&mut hasher, &row.source_path);
        text(&mut hasher, row.cwd.as_deref().unwrap_or_default());
        text(&mut hasher, &row.workspace_key);
        text(&mut hasher, row.title.as_deref().unwrap_or_default());
        text(&mut hasher, &row.project);
        text(&mut hasher, row.started_at.as_deref().unwrap_or_default());
        text(&mut hasher, row.ended_at.as_deref().unwrap_or_default());
        hasher.update([u8::from(row.starred)]);
        hasher.update(canonical_jsonl_ordered(&selected.records)?);
        for attachment in &selected.attachments {
            text(&mut hasher, &attachment.hash);
            text(&mut hasher, &attachment.media_type);
            text(&mut hasher, attachment.name.as_deref().unwrap_or_default());
            text(&mut hasher, attachment.at.as_deref().unwrap_or_default());
        }
    }
    Ok(hex_digest(hasher.finalize().as_slice()))
}

/// Hosted bundles are rejected above this decoded size by the share worker;
/// stop before uploading a link that cannot render.
const MAX_SHARE_ATTACHMENT_BYTES: u64 = 48 * 1024 * 1024;

fn ensure_attachment_budget(sessions: &[ShareSessionSelection]) -> Result<()> {
    let total = sessions
        .iter()
        .flat_map(|session| session.attachments.iter())
        .map(|attachment| attachment.data.len() as u64)
        .sum::<u64>();
    ensure!(
        total <= MAX_SHARE_ATTACHMENT_BYTES,
        "attachments total {} MiB, over the {} MiB share limit; pass --no-attachments or narrow the selection",
        total / (1024 * 1024),
        MAX_SHARE_ATTACHMENT_BYTES / (1024 * 1024)
    );
    Ok(())
}

impl ShareSelection {
    /// Normalize `all` / `session:<id>` / `provider:<name>` into the same
    /// record-level selection the TUI produces.
    ///
    /// Returns `None` when the scope legitimately matches no archived
    /// sessions; archive and read failures are propagated.
    pub fn try_from_scope(conn: &Connection, scope: &CapabilityScope) -> Result<Option<Self>> {
        Self::try_from_scope_with(conn, scope, true)
    }

    /// Like [`Self::try_from_scope`] with an explicit attachment policy.
    pub fn try_from_scope_with(
        conn: &Connection,
        scope: &CapabilityScope,
        include_attachments: bool,
    ) -> Result<Option<Self>> {
        let mut rows = rows_for_scope(conn, scope)?;
        if rows.is_empty() {
            // A locally absent session can still exist remotely; the caller
            // decides whether that is acceptable.
            return Ok(None);
        }
        // The stored canonical id is the row's identity; do not re-derive it.
        rows.sort_by_cached_key(|row| row.global_id.clone());
        if let CapabilityScope::Session(session_id) = scope {
            ensure!(
                rows.len() == 1,
                "session `{session_id}` matched {} archived sessions; expected exactly one",
                rows.len()
            );
        }
        let mut sessions = Vec::with_capacity(rows.len());
        for row in rows {
            let records = load_row_records(conn, &row)?;
            let attachments = if include_attachments {
                crate::archive::session_log::load_session_attachments(conn, row.row_id)?
            } else {
                Vec::new()
            };
            sessions.push(ShareSessionSelection {
                row,
                records,
                attachments,
            });
        }
        ensure_attachment_budget(&sessions)?;
        Ok(Some(Self {
            scope: scope.clone(),
            source: ShareSource::Scope(scope.clone()),
            sessions,
            include_attachments,
        }))
    }

    /// Like [`Self::try_from_scope`], but requires a non-empty selection.
    pub fn from_scope(conn: &Connection, scope: &CapabilityScope) -> Result<Self> {
        Self::try_from_scope(conn, scope)?
            .ok_or_else(|| anyhow::anyhow!("share scope matched no archived sessions"))
    }

    pub fn from_scope_with(
        conn: &Connection,
        scope: &CapabilityScope,
        include_attachments: bool,
    ) -> Result<Self> {
        Self::try_from_scope_with(conn, scope, include_attachments)?
            .ok_or_else(|| anyhow::anyhow!("share scope matched no archived sessions"))
    }

    /// Normalize a TUI WorkSet anchor list (whole records or part subsets)
    /// into the same record-level selection.
    pub fn from_anchors(conn: &Connection, anchors: &[WorkRef]) -> Result<Self> {
        Self::from_anchors_with(conn, anchors, true)
    }

    /// Like [`Self::from_anchors`] with an explicit attachment policy.
    pub fn from_anchors_with(
        conn: &Connection,
        anchors: &[WorkRef],
        include_attachments: bool,
    ) -> Result<Self> {
        ensure!(!anchors.is_empty(), "share selection is empty");
        ensure!(
            anchors.iter().all(|anchor| anchor.scope.is_local()),
            "remote selections cannot be shared through the hosted web service"
        );

        let mut groups: BTreeMap<(String, String), BTreeMap<usize, RecordSelection>> =
            BTreeMap::new();
        for anchor in anchors {
            let selection = groups
                .entry(("session".to_string(), anchor.session().to_string()))
                .or_default()
                .entry(anchor.index())
                .or_default();
            match anchor.at {
                WorkAt::Whole => selection.whole = true,
                WorkAt::Part(seq) => {
                    selection.parts.insert(seq);
                }
            }
        }

        let mut sessions = Vec::with_capacity(groups.len());
        let mut scope_ids = Vec::with_capacity(groups.len());
        for ((provider, session_id), selected) in groups {
            let row = one_selected_row(conn, &provider, &session_id)?;
            let records = load_row_records(conn, &row)?;
            let mut selected_records = Vec::with_capacity(selected.len());
            for (index, selection) in selected {
                let mut record = records
                    .iter()
                    .find(|record| record.work_ref.index() == index)
                    .with_context(|| {
                        format!("selected record {provider}/{session_id}/{index} is not archived")
                    })?
                    .clone();
                if !selection.whole {
                    record
                        .parts
                        .retain(|part| selection.parts.contains(&part.seq));
                    ensure!(
                        record.parts.len() == selection.parts.len(),
                        "selected record {index} references {} parts but {} were found",
                        selection.parts.len(),
                        record.parts.len()
                    );
                }
                selected_records.push(record);
            }
            scope_ids.push(format!("{}/{}", row.provider, row.session_id));
            let attachments = if include_attachments {
                crate::archive::session_log::load_session_attachments(conn, row.row_id)?
            } else {
                Vec::new()
            };
            sessions.push(ShareSessionSelection {
                row,
                records: selected_records,
                attachments,
            });
        }

        ensure_attachment_budget(&sessions)?;
        Ok(Self {
            scope: CapabilityScope::Selection(scope_ids),
            source: ShareSource::Refs(anchors.to_vec()),
            sessions,
            include_attachments,
        })
    }
}

#[derive(Debug, Default)]
pub(crate) struct RecordSelection {
    whole: bool,
    parts: BTreeSet<usize>,
}

/// Match a user-facing session id against an archive row: the canonical id,
/// the provider's own id, or an id-shaped path segment (some providers key
/// sessions by their source path).
pub(crate) fn session_row_matches(row: &store::SessionRow, session_id: &str) -> bool {
    if row.session_id == session_id || row.global_id == session_id {
        return true;
    }
    row.source_path.split(['\\', '/']).any(|segment| {
        segment == session_id
            || segment
                .strip_prefix(session_id)
                .is_some_and(|rest| rest.starts_with('-') || rest.starts_with('.'))
    })
}

pub(crate) fn rows_for_scope(
    conn: &Connection,
    scope: &CapabilityScope,
) -> Result<Vec<store::SessionRow>> {
    Ok(store::list_session_rows(conn, None, None, None)?
        .into_iter()
        .filter(|row| match scope {
            CapabilityScope::All => true,
            CapabilityScope::Session(session_id) => session_row_matches(row, session_id),
            CapabilityScope::Provider(provider) => row.provider == *provider,
            CapabilityScope::Selection(ids) => ids.iter().any(|id| {
                id.split_once('/').is_some_and(|(provider, session)| {
                    row.provider == provider && session_row_matches(row, session)
                })
            }),
        })
        .collect())
}

pub(crate) fn one_selected_row(
    conn: &Connection,
    provider: &str,
    session_id: &str,
) -> Result<store::SessionRow> {
    let provider_filter = (provider != "session").then_some(provider);
    let rows: Vec<store::SessionRow> = store::list_session_rows(conn, provider_filter, None, None)?
        .into_iter()
        .filter(|row| session_row_matches(row, session_id))
        .collect();
    ensure!(
        rows.len() == 1,
        "selected session `{provider}/{session_id}` matched {} archived sessions; expected exactly one",
        rows.len()
    );
    Ok(rows.into_iter().next().expect("one row"))
}

pub(crate) fn load_row_records(
    conn: &Connection,
    row: &store::SessionRow,
) -> Result<Vec<WorkRecord>> {
    store::load_records_by_key(conn, &row.provider, &row.session_id, BlobMode::Full)?.with_context(
        || {
            format!(
                "archived session {}/{} disappeared",
                row.provider, row.session_id
            )
        },
    )
}

/// Share payloads are read by recipients and, for hosted links, by the share
/// service. Redact detected secrets before anything leaves this archive.
fn redact_records(records: &mut [WorkRecord]) -> Result<()> {
    for record in records {
        *record = crate::privacy::redact_record(record)?;
    }
    Ok(())
}

pub(crate) struct MaterializedSession {
    pub entry: SessionEntry,
    pub session_key: [u8; 32],
    /// `(chunk hash, encrypted envelope)` pairs.
    pub chunks: Vec<(String, Vec<u8>)>,
}

/// Normalize selected records into one encrypted session entry. Hosted
/// bundles and device excerpts both consume this, so chunking, compression,
/// hashing, and encryption have one implementation.
pub(crate) fn materialize_records(
    row: &store::SessionRow,
    session_id: &str,
    source_path: &str,
    records: &[WorkRecord],
    attachments: &[crate::archive::session_log::StoredAttachment],
    library_key: &[u8; 32],
    codec: ChunkCodec,
) -> Result<MaterializedSession> {
    let mut row = row.clone();
    row.title = row
        .title
        .as_deref()
        .map(crate::privacy::redact_text)
        .transpose()?;
    let mut records = records.to_vec();
    redact_records(&mut records)?;
    let records = records.as_slice();
    let canonical = canonical_jsonl_ordered(records)?;
    let key = session_key(library_key, &row.provider, session_id);
    let mut refs = Vec::new();
    let mut chunks = Vec::new();
    for piece in split_chunks(&canonical) {
        let prepared = prepare_chunk(&key, session_id, piece, codec)?;
        refs.push(ChunkRef {
            hash: prepared.hash.clone(),
            bytes: prepared.bytes,
        });
        chunks.push((prepared.hash, prepared.envelope));
    }
    let mut attachment_entries = Vec::with_capacity(attachments.len());
    let mut attachment_manifest = Vec::with_capacity(attachments.len());
    for attachment in attachments {
        let mut attachment_refs = Vec::new();
        for piece in split_chunks(&attachment.data) {
            let prepared = prepare_chunk(&key, session_id, piece, codec)?;
            attachment_refs.push(ChunkRef {
                hash: prepared.hash.clone(),
                bytes: prepared.bytes,
            });
            chunks.push((prepared.hash, prepared.envelope));
        }
        attachment_manifest.push(serde_json::json!({
            "hash": attachment.hash,
            "media_type": attachment.media_type,
            "name": attachment.name,
            "at": attachment.at,
        }));
        attachment_entries.push(crate::cloud::AttachmentEntry {
            hash: attachment.hash.clone(),
            media_type: attachment.media_type.clone(),
            name: attachment.name.clone(),
            at: attachment.at.clone(),
            bytes: attachment.data.len() as u64,
            chunks: attachment_refs,
        });
    }
    let manifest = if attachment_manifest.is_empty() {
        Vec::new()
    } else {
        serde_json::to_vec(&attachment_manifest)
            .context("failed to encode the attachment manifest")?
    };
    Ok(MaterializedSession {
        entry: session_entry(
            &row,
            SessionEntryInput {
                target: SessionTarget {
                    session_id,
                    source_path,
                },
                content_hash: session_hash_with(&canonical, b"[]", &manifest),
                usage_events: Vec::new(),
                preview: session_preview(records),
                record_count: records.len(),
                chunks: refs,
                attachments: attachment_entries,
            },
        )?,
        session_key: key,
        chunks,
    })
}

/// The single hosted bundle builder. It only consumes a normalized
/// `ShareSelection`; scope loading and anchor filtering happen at the boundary.
pub fn prepare_hosted_share(
    selection: &ShareSelection,
    recipient_public: &[u8; 32],
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    revision: u64,
) -> Result<HostedShareBundle> {
    ensure!(!selection.sessions.is_empty(), "share selection is empty");
    let mut library_key = [0_u8; 32];
    getrandom::fill(&mut library_key).context("OS random source unavailable")?;
    let mut chunks = Vec::new();
    let mut sessions = Vec::with_capacity(selection.sessions.len());
    for selected in &selection.sessions {
        let row = &selected.row;
        let materialized = materialize_records(
            row,
            &row.session_id,
            &row.source_path,
            &selected.records,
            &selected.attachments,
            &library_key,
            ChunkCodec::Gzip,
        )?;
        for (hash, envelope) in materialized.chunks {
            chunks.push(HostedChunk {
                provider: row.provider.clone(),
                session_id: row.session_id.clone(),
                hash,
                envelope,
            });
        }
        sessions.push(ScopedSession {
            entry: materialized.entry,
            session_key: materialized.session_key,
        });
    }
    let payload = CapabilityPayload { sessions };
    Ok(HostedShareBundle {
        schema_version: SCHEMA_VERSION,
        capability: wrap_capability_payload(
            &payload,
            recipient_public,
            selection.scope.clone(),
            id,
            expires_at,
            revision,
            None,
        )?,
        chunks,
        content_hash: selection_digest(selection)?,
    })
}

/// Read-only browser view of one capability. The caller supplies the
/// recipient secret held by the share service; the secret never leaves the
/// server process.
#[derive(Debug, Clone, Serialize)]
pub struct SharedAttachmentView {
    pub media_type: String,
    pub name: Option<String>,
    pub at: Option<String>,
    pub data: Vec<u8>,
}

#[derive(Debug, Serialize)]
pub struct SharedSessionView {
    pub provider: String,
    pub session_id: String,
    pub title: String,
    pub project: String,
    pub cwd: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub record_count: usize,
    pub records: Vec<WorkRecord>,
    pub attachments: Vec<SharedAttachmentView>,
}

pub(crate) fn shared_session_view(
    entry: &SessionEntry,
    records: Vec<WorkRecord>,
    attachments: Vec<SharedAttachmentView>,
) -> SharedSessionView {
    SharedSessionView {
        provider: entry.provider.clone(),
        session_id: entry.session_id.clone(),
        title: entry
            .title
            .clone()
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| entry.preview.clone()),
        project: entry.project.clone(),
        cwd: entry.cwd.clone(),
        started_at: entry.started_at.clone(),
        ended_at: entry.ended_at.clone(),
        record_count: entry.record_count,
        records,
        attachments,
    }
}

pub fn open_hosted_share(
    bundle: &HostedShareBundle,
    recipient_secret: &[u8; 32],
) -> Result<Vec<SharedSessionView>> {
    ensure!(
        bundle.schema_version == SCHEMA_VERSION,
        "unsupported hosted share schema version {}",
        bundle.schema_version
    );
    let payload = unwrap_capability(&bundle.capability, recipient_secret)?;
    let chunks: HashMap<(&str, &str, &str), &[u8]> = bundle
        .chunks
        .iter()
        .map(|chunk| {
            (
                (
                    chunk.provider.as_str(),
                    chunk.session_id.as_str(),
                    chunk.hash.as_str(),
                ),
                chunk.envelope.as_slice(),
            )
        })
        .collect();
    let mut sessions = Vec::with_capacity(payload.sessions.len());
    for scoped in &payload.sessions {
        let entry = &scoped.entry;
        let mut jsonl = Vec::new();
        for chunk in &entry.chunks {
            let envelope = chunks
                .get(&(
                    entry.provider.as_str(),
                    entry.session_id.as_str(),
                    chunk.hash.as_str(),
                ))
                .with_context(|| format!("hosted chunk {} is missing", chunk.hash))?;
            let bytes = decode_chunk(
                envelope,
                &scoped.session_key,
                &entry.session_id,
                &chunk.hash,
                ChunkCodec::Gzip,
            )
            .with_context(|| format!("Failed to decode hosted chunk {}", chunk.hash))?;
            jsonl.extend_from_slice(&bytes);
        }
        let records = parse_jsonl(&jsonl, &entry.session_id)?;
        ensure!(
            records.len() == entry.record_count,
            "hosted session {}/{} declares {} records but contains {}",
            entry.provider,
            entry.session_id,
            entry.record_count,
            records.len()
        );
        let mut attachments = Vec::with_capacity(entry.attachments.len());
        for attachment in &entry.attachments {
            let mut data = Vec::new();
            for chunk in &attachment.chunks {
                let envelope = chunks
                    .get(&(
                        entry.provider.as_str(),
                        entry.session_id.as_str(),
                        chunk.hash.as_str(),
                    ))
                    .with_context(|| {
                        format!("hosted attachment chunk {} is missing", chunk.hash)
                    })?;
                data.extend_from_slice(&decode_chunk(
                    envelope,
                    &scoped.session_key,
                    &entry.session_id,
                    &chunk.hash,
                    ChunkCodec::Gzip,
                )?);
            }
            ensure!(
                data.len() as u64 == attachment.bytes,
                "hosted attachment {} declares {} bytes but contains {}",
                attachment.hash,
                attachment.bytes,
                data.len()
            );
            ensure!(
                crate::cloud::sha256_hex(&data) == attachment.hash,
                "hosted attachment {} hash mismatch",
                attachment.hash
            );
            attachments.push(SharedAttachmentView {
                media_type: attachment.media_type.clone(),
                name: attachment.name.clone(),
                at: attachment.at.clone(),
                data,
            });
        }
        sessions.push(shared_session_view(entry, records, attachments));
    }
    Ok(sessions)
}

#[cfg(test)]
mod tests {
    use super::redact_records;

    #[test]
    fn share_materialization_redacts_detected_secrets() {
        let mut records = vec![crate::test_fixtures::terminal_record(
            "share-session",
            1,
            "command",
            "export OPENAI_API_KEY=sk-abcdefghijklmnop",
        )];
        redact_records(&mut records).expect("redact");
        assert!(!records[0].combined_text().contains("sk-abcdefghijklmnop"));
        assert!(records[0].combined_text().contains("[REDACTED]"));
    }
}
