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
mod inspect;
mod service;
mod sync;

pub use bundle::*;
pub use capability::*;
pub use catalog::*;
pub use crypto::*;
pub use doctor::*;
pub use inspect::*;
pub use service::*;
pub use sync::*;

// Sibling modules resolve private helpers through the crate-visible glob.
#[allow(unused_imports)]
pub(crate) use bundle::*;
#[allow(unused_imports)]
pub(crate) use capability::*;
#[allow(unused_imports)]
pub(crate) use catalog::*;
#[allow(unused_imports)]
pub(crate) use crypto::*;
#[allow(unused_imports)]
pub(crate) use service::*;
#[allow(unused_imports)]
pub(crate) use sync::*;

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

mod backend;
mod lock;
mod settings;

pub use backend::{CloudBackend, CloudObject, LocalDirBackend};
pub use settings::{
    device_id, ensure_write_format, load_settings, save_settings, settings_path, upgrade_format,
    CloudSettings, CURRENT_FORMAT_VERSION,
};

#[allow(unused_imports)]
pub(crate) use backend::*;
#[allow(unused_imports)]
pub(crate) use lock::*;
#[allow(unused_imports)]
pub(crate) use settings::*;

#[cfg(test)]
mod tests;
