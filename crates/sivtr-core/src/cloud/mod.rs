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
mod guard;
mod inspect;
mod lifecycle;
mod rekey;
mod service;
mod sync;
mod versions;

pub use bundle::*;
pub use capability::*;
pub use catalog::*;
pub use crypto::*;
pub use doctor::*;
pub use inspect::*;
pub use lifecycle::*;
pub use rekey::*;
pub use service::*;
pub use sync::*;
pub use versions::*;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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

use crate::archive::store::{self, BlobMode, SessionUpsert};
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
mod lock;
mod settings;

pub use backend::{CloudBackend, CloudObject, LocalDirBackend};
pub use settings::{device_id, load_settings, save_settings, settings_path, CloudSettings};

pub(crate) use guard::*;
pub(crate) use lock::*;

#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod tests;
