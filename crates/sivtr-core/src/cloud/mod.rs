//! Encrypted cloud sync, capabilities, and hosted share bundles.
//!
//! The archive database is never uploaded. Each session is exported as
//! canonical JSONL, split into chunks, compressed, encrypted, and stored by
//! plaintext content hash. The encrypted manifest is written last so a crash
//! during sync leaves the previous generation readable.

pub mod audit;
mod bundle;
mod capability;
mod catalog;
mod crypto;
mod doctor;
mod lock;
mod service;
mod settings;

pub use bundle::*;
pub use capability::*;
pub use catalog::*;
pub use crypto::*;
pub use doctor::*;
pub use service::*;
pub use settings::*;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Key, Nonce,
};
use anyhow::{ensure, Context, Result};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::archive::store::{self, BlobMode};
use crate::record::{WorkAt, WorkRecord, WorkRef};
use crate::workspace;

pub const SCHEMA_VERSION: u32 = 1;

pub const MASTER_KEY_BYTES: usize = 32;

/// Attachments are part of a share or cloud copy unless the caller opts out.
pub const DEFAULT_INCLUDE_ATTACHMENTS: bool = true;

/// The hosted share worker rejects decoded bundles above this size. Keep the
/// producer and consumer on one number.
pub const MAX_ATTACHMENT_BUNDLE_BYTES: u64 = 48 * 1024 * 1024;

pub fn default_include_attachments() -> bool {
    DEFAULT_INCLUDE_ATTACHMENTS
}

pub(crate) type PreparedAttachment = (AttachmentEntry, Vec<(String, Vec<u8>)>);

/// Chunk one attachment with a caller-supplied compressor. Hosted shares keep
/// the encrypted chunk envelopes inline; cloud sync uploads them to a backend.
pub(crate) fn pack_attachment(
    attachment: &crate::archive::session_log::StoredAttachment,
    mut prepare: impl FnMut(&[u8]) -> anyhow::Result<crypto::PreparedChunk>,
) -> anyhow::Result<PreparedAttachment> {
    let mut refs = Vec::new();
    let mut envelopes = Vec::new();
    for piece in crypto::split_chunks(&attachment.data) {
        let prepared = prepare(piece)?;
        refs.push(ChunkRef {
            hash: prepared.hash.clone(),
            bytes: prepared.bytes,
        });
        envelopes.push((prepared.hash, prepared.envelope));
    }
    Ok((AttachmentEntry::from_stored(attachment, refs), envelopes))
}

mod backend;

pub use backend::{CloudBackend, CloudObject, LocalDirBackend};
pub(crate) use lock::*;

pub(crate) struct SessionTarget<'a> {
    pub session_id: &'a str,
    pub source_path: &'a str,
}

pub(crate) struct SessionEntryInput<'a> {
    pub target: SessionTarget<'a>,
    pub content_hash: String,
    pub usage_events: Vec<crate::usage::UsageEvent>,
    pub preview: String,
    pub record_count: usize,
    pub chunks: Vec<ChunkRef>,
    pub attachments: Vec<AttachmentEntry>,
}

pub(crate) fn session_entry(
    row: &store::SessionRow,
    input: SessionEntryInput<'_>,
) -> Result<SessionEntry> {
    let SessionEntryInput {
        target,
        content_hash,
        usage_events,
        preview,
        record_count,
        chunks,
        attachments,
    } = input;
    Ok(SessionEntry {
        provider: row.provider.clone(),
        session_id: target.session_id.to_string(),
        source_path: target.source_path.to_string(),
        cwd: row.cwd.clone(),
        workspace_key: row.workspace_key.clone(),
        title: row.title.clone(),
        project: row.project.clone(),
        starred: row.starred,
        started_at: row.started_at.clone(),
        ended_at: row.ended_at.clone(),
        content_hash,
        usage_events,
        record_count,
        preview,
        chunks,
        attachments,
    })
}

pub(crate) fn chunk_keys_for_entry(
    entry: &SessionEntry,
    session_key: &[u8; 32],
) -> Result<Vec<String>> {
    let scope = chunk_scope(session_key, &entry.session_id);
    entry
        .chunks
        .iter()
        .chain(
            entry
                .attachments
                .iter()
                .flat_map(|attachment| attachment.chunks.iter()),
        )
        .map(|chunk| chunk_key(&chunk.hash, &scope))
        .collect()
}

pub(crate) fn decode_attachment_payload(
    key: &[u8; 32],
    session_id: &str,
    attachment: &AttachmentEntry,
    codec: ChunkCodec,
    mut load: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<crate::archive::session_log::StoredAttachment> {
    let mut data = Vec::new();
    for chunk in &attachment.chunks {
        let envelope = load(&chunk.hash)?
            .with_context(|| format!("attachment chunk {} is missing", chunk.hash))?;
        data.extend_from_slice(&decode_chunk(
            &envelope,
            key,
            session_id,
            &chunk.hash,
            codec,
        )?);
    }
    ensure!(
        data.len() as u64 == attachment.bytes,
        "attachment {} declares {} bytes but contains {}",
        attachment.hash,
        attachment.bytes,
        data.len()
    );
    ensure!(
        sha256_hex(&data) == attachment.hash,
        "attachment {} hash mismatch",
        attachment.hash
    );
    Ok(crate::archive::session_log::StoredAttachment {
        hash: attachment.hash.clone(),
        media_type: attachment.media_type.clone(),
        name: attachment.name.clone(),
        at: attachment.at.clone(),
        data,
    })
}
