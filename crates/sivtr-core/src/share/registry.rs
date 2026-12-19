//! One local registry for every share this device owns or created.
//!
//! This module is the single local record: listing, lookup, and revocation
//! all read it, and each share creation path writes one [`ShareRecord`].
//!
//! Every operation holds an OS-backed exclusive file lock across the full
//! read-modify-write sequence, so the CLI and daemon cannot drop each other's
//! records. The lock is released automatically if the process dies.

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::cloud::ShareSource;

const LOCK_WAIT: Duration = Duration::from_secs(15);

/// Which transport backs a share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareKind {
    /// Capability attached to a registered device through cloud sync.
    Device,
    /// Read-only link rendered by the hosted share service.
    Hosted,
}

impl ShareKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::Hosted => "hosted",
        }
    }
}

/// Transport a share is delivered through. The domain view is shared; the
/// stores and revocation mechanics stay transport-specific.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareTransport {
    Hosted,
    Device,
    Peer,
}

impl ShareTransport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hosted => "hosted",
            Self::Device => "device",
            Self::Peer => "peer",
        }
    }
}

/// Whether a share is owned by this home or attached from another device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareDirection {
    Outgoing,
    Incoming,
}

impl ShareDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outgoing => "outgoing",
            Self::Incoming => "incoming",
        }
    }
}

/// One transport-neutral row for `share list` and the desktop console.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareSummary {
    pub id: String,
    pub direction: ShareDirection,
    pub transport: ShareTransport,
    pub name: Option<String>,
    pub scope: Option<String>,
    pub target: Option<String>,
    pub status: String,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub size_bytes: Option<u64>,
    pub revision: u64,
    pub updated_at: Option<String>,
    pub live: bool,
    /// True for a hosted or local record that never rebuilds its payload from
    /// the archive (for example a Studio snapshot).
    #[serde(default)]
    pub fixed_snapshot: bool,
    /// Digest of the exact published selection when the transport records one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub include_attachments: bool,
}

/// One share owned by this home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareRecord {
    pub id: String,
    pub kind: ShareKind,
    /// Scope expression (`all`, `session:<id>`, `provider:<name>`, or a
    /// normalized selection list).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Recipient device name for device capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient: Option<String>,
    /// Public URL for hosted links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Hosted service origin used at creation time, so revocation keeps
    /// working when `SIVTR_SHARE_SERVICE_URL` changes later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Revoke token for hosted links. Device capabilities revoke remotely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoke_token: Option<String>,
    /// Uploaded bundle size in bytes (hosted links only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// The selection to rebuild on refresh. Absent for shares created before
    /// live refresh existed; those stay frozen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ShareSource>,
    /// Whether the published payload carries image/attachment bytes.
    #[serde(default = "crate::cloud::default_include_attachments")]
    pub include_attachments: bool,
    #[serde(default)]
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Creation time of the device capability this record tracks. Used to
    /// reject refreshes that raced a revoke/recreate of the same id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability_created_at: Option<String>,
    /// Revision and digest of an upload that may have reached the remote but
    /// has not been confirmed in the registry yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_content_hash: Option<String>,
    /// Digest of the selected payload, used to skip unchanged refreshes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
}

impl ShareRecord {
    /// True when the share can rebuild its payload from the local archive.
    pub fn refreshable(&self) -> bool {
        self.source.is_some()
    }
    /// `expired` at and after the recorded expiry, `expiring` inside the final
    /// day, `active` otherwise. The boundary matches the hosted service, which
    /// stops serving at the exact expiry instant.
    pub fn status(&self) -> &'static str {
        self.status_at(Utc::now())
    }

    pub fn status_at(&self, now: DateTime<Utc>) -> &'static str {
        match self
            .expires_at
            .as_deref()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        {
            Some(expires_at) if expires_at.with_timezone(&Utc) <= now => "expired",
            Some(expires_at)
                if expires_at.with_timezone(&Utc) <= now + chrono::Duration::hours(24) =>
            {
                "expiring"
            }
            _ => "active",
        }
    }

    pub fn summary(&self) -> ShareSummary {
        ShareSummary {
            id: self.id.clone(),
            direction: ShareDirection::Outgoing,
            transport: match self.kind {
                ShareKind::Hosted => ShareTransport::Hosted,
                ShareKind::Device => ShareTransport::Device,
            },
            name: None,
            scope: self.scope.clone(),
            target: self.url.clone().or_else(|| self.recipient.clone()),
            status: self.status().to_string(),
            expires_at: self.expires_at.clone(),
            created_at: self.created_at.clone(),
            size_bytes: self.size_bytes,
            revision: self.revision,
            updated_at: self.updated_at.clone(),
            live: self.refreshable(),
            fixed_snapshot: !self.refreshable(),
            content_hash: self.content_hash.clone(),
            include_attachments: self.include_attachments,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RegistryFile {
    version: u32,
    shares: Vec<ShareRecord>,
}

struct ShareLock {
    file: File,
}

impl Drop for ShareLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// File-backed share registry. Writes are atomic (unique private temp file
/// + rename).
pub struct ShareStore {
    path: PathBuf,
}

impl ShareStore {
    /// Registry at `<SIVTR_HOME>/shares.json`.
    pub fn open() -> Self {
        Self::at(crate::workspace::home_dir().join("shares.json"))
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> Result<Vec<ShareRecord>> {
        let _lock = self.lock()?;
        self.load()
    }

    pub fn get(&self, id: &str) -> Result<Option<ShareRecord>> {
        Ok(self.list()?.into_iter().find(|share| share.id == id))
    }

    pub fn upsert(&self, record: ShareRecord) -> Result<()> {
        let _lock = self.lock()?;
        let mut shares = self.load()?;
        match shares.iter_mut().find(|share| share.id == record.id) {
            Some(existing) => *existing = record,
            None => shares.push(record),
        }
        self.save(&shares)
    }

    /// Replace a record only when it still matches the snapshot a refresh
    /// started from. A revoke/recreate or a concurrent refresh wins instead.
    pub fn replace_if_current(&self, expected: &ShareRecord, updated: ShareRecord) -> Result<bool> {
        let _lock = self.lock()?;
        let mut shares = self.load()?;
        let Some(current) = shares.iter_mut().find(|share| share.id == expected.id) else {
            return Ok(false);
        };
        if current.kind != expected.kind
            || current.revision != expected.revision
            || current.created_at != expected.created_at
            || current.revoke_token != expected.revoke_token
            || current.pending_revision != expected.pending_revision
            || current.pending_content_hash != expected.pending_content_hash
        {
            return Ok(false);
        }
        *current = updated;
        self.save(&shares)?;
        Ok(true)
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let mut shares = self.load()?;
        let before = shares.len();
        shares.retain(|share| share.id != id);
        let removed = shares.len() != before;
        if removed {
            self.save(&shares)?;
        }
        Ok(removed)
    }

    /// Remove a hosted record only when its token still matches the token used
    /// for the successful DELETE. A replacement share created in the meantime
    /// keeps its own record and token.
    pub fn remove_if_token(&self, id: &str, token: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let mut shares = self.load()?;
        let before = shares.len();
        shares.retain(|share| !(share.id == id && share.revoke_token.as_deref() == Some(token)));
        let removed = shares.len() != before;
        if removed {
            self.save(&shares)?;
        }
        Ok(removed)
    }

    /// Persist a freshly uploaded hosted share. A second create with the same
    /// ID on a different service is refused, and the new upload is revoked.
    /// If the registry write fails, the live link is revoked; when that also
    /// fails, the token is kept in a recovery file that `share revoke` reads.
    pub fn persist_hosted(&self, record: &ShareRecord) -> Result<()> {
        let persisted = (|| -> Result<()> {
            let _lock = self.lock()?;
            let mut shares = self.load()?;
            match shares.iter().find(|share| share.id == record.id) {
                Some(existing) if existing.service != record.service => Err(anyhow::anyhow!(
                    "share id `{}` already belongs to a different share service",
                    record.id
                )),
                Some(_) => {
                    let mut replacement = shares;
                    if let Some(existing) =
                        replacement.iter_mut().find(|share| share.id == record.id)
                    {
                        *existing = record.clone();
                    }
                    self.save(&replacement)
                }
                None => {
                    shares.push(record.clone());
                    self.save(&shares)
                }
            }
        })();

        match persisted {
            Ok(()) => Ok(()),
            Err(persist_error) => {
                let service = record
                    .service
                    .clone()
                    .unwrap_or_else(super::hosted::service_url);
                if let Some(token) = record.revoke_token.as_deref() {
                    if super::hosted::revoke_hosted(&service, &record.id, token).is_ok() {
                        return Err(persist_error.context(
                            "hosted share was revoked because the registry could not record it",
                        ));
                    }
                }
                match self.write_recovery(record) {
                    Ok(path) => Err(persist_error.context(format!(
                        "hosted share is live but the registry update failed; revoke token saved to {} (run `sivtr share revoke {}` to clear it)",
                        path.display(),
                        record.id
                    ))),
                    Err(recovery_error) => {
                        let token = record.revoke_token.as_deref().unwrap_or("");
                        Err(persist_error.context(format!(
                            "hosted share is live and could not be recorded or revoked: {recovery_error:#}. Manual revoke: sivtr share revoke {} --service {} --token {}",
                            record.id, service, token
                        )))
                    }
                }
            }
        }
    }

    /// Recovery records left behind when a hosted share could not be written
    /// to the registry. Calling `share revoke <id>` drains matching files.
    pub fn recovery_records(&self) -> Result<Vec<(PathBuf, ShareRecord)>> {
        let Some(directory) = self.recovery_dir() else {
            return Ok(Vec::new());
        };
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to read {}", directory.display()));
            }
        };
        let mut records = Vec::new();
        for entry in entries {
            let entry = entry.with_context(|| format!("failed to read {}", directory.display()))?;
            let path = entry.path();
            if !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".recovery.json"))
            {
                continue;
            }
            let text = fs::read_to_string(&path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            let record: ShareRecord = serde_json::from_str(&text)
                .with_context(|| format!("invalid recovery file {}", path.display()))?;
            records.push((path, record));
        }
        Ok(records)
    }

    pub fn remove_recovery(&self, path: &Path) -> Result<()> {
        fs::remove_file(path).with_context(|| format!("failed to remove {}", path.display()))
    }

    fn write_recovery(&self, record: &ShareRecord) -> Result<PathBuf> {
        let directory = self
            .recovery_dir()
            .context("share registry has no parent directory")?;
        create_private_dir(&directory)?;
        let mut hasher = DefaultHasher::new();
        record.service.hash(&mut hasher);
        let path = directory.join(format!("{}-{:x}.recovery.json", record.id, hasher.finish()));
        write_private(&path, &serde_json::to_vec_pretty(record)?)?;
        Ok(path)
    }

    fn recovery_dir(&self) -> Option<PathBuf> {
        self.path.parent().map(|parent| parent.join("shares"))
    }

    fn load(&self) -> Result<Vec<ShareRecord>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(&self.path)
            .with_context(|| format!("failed to read {}", self.path.display()))?;
        let file: RegistryFile = serde_json::from_str(&text)
            .with_context(|| format!("invalid share registry {}", self.path.display()))?;
        anyhow::ensure!(
            file.version == 1,
            "unsupported share registry version {} in {}",
            file.version,
            self.path.display()
        );
        Ok(file.shares)
    }

    fn save(&self, shares: &[ShareRecord]) -> Result<()> {
        let file = RegistryFile {
            version: 1,
            shares: shares.to_vec(),
        };
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let temporary = self
            .path
            .with_extension(format!("json.{}.tmp", std::process::id()));
        write_private(&temporary, &serde_json::to_vec_pretty(&file)?)?;
        fs::rename(&temporary, &self.path)
            .with_context(|| format!("failed to replace {}", self.path.display()))
    }

    fn lock(&self) -> Result<ShareLock> {
        let path = self.path.with_extension("json.lock");
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let started = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(ShareLock { file }),
                Err(std::fs::TryLockError::WouldBlock) => {
                    if started.elapsed() >= LOCK_WAIT {
                        bail!("timed out waiting for the share registry lock");
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(std::fs::TryLockError::Error(error)) => {
                    return Err(error)
                        .with_context(|| format!("failed to lock {}", path.display()));
                }
            }
        }
    }
}

#[cfg(unix)]
fn create_private_dir(path: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .with_context(|| format!("failed to create {}", path.display()))
}

#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("failed to create {}", path.display()))
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("failed to open {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("failed to write {}", path.display()))
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes).with_context(|| format!("failed to write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{ShareKind, ShareRecord, ShareStore, ShareTransport};

    fn record(id: &str) -> ShareRecord {
        ShareRecord {
            id: id.to_string(),
            kind: ShareKind::Hosted,
            scope: Some("session:abc".to_string()),
            recipient: None,
            url: Some(format!("https://example.test/s/{id}")),
            service: Some("https://example.test".to_string()),
            revoke_token: Some("token".to_string()),
            size_bytes: Some(1024),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            expires_at: Some("2099-01-01T00:00:00Z".to_string()),
            source: None,
            revision: 1,
            updated_at: None,
            capability_created_at: None,
            pending_revision: None,
            pending_content_hash: None,
            content_hash: None,
            include_attachments: true,
        }
    }

    #[test]
    fn summary_uses_transport_neutral_fields() {
        let summary = record("cap-web-a").summary();
        assert_eq!(summary.transport, ShareTransport::Hosted);
        assert_eq!(summary.transport.as_str(), "hosted");
        assert_eq!(summary.id, "cap-web-a");
        assert_eq!(
            summary.target.as_deref(),
            Some("https://example.test/s/cap-web-a")
        );
        assert_eq!(summary.status, "active");
        assert_eq!(summary.size_bytes, Some(1024));
    }

    #[test]
    fn upsert_list_and_remove_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ShareStore::at(dir.path().join("shares.json"));
        store.upsert(record("cap-web-a")).unwrap();
        store.upsert(record("cap-web-b")).unwrap();
        store.upsert(record("cap-web-a")).unwrap();

        let shares = store.list().unwrap();
        assert_eq!(shares.len(), 2);
        assert_eq!(store.get("cap-web-a").unwrap().unwrap().status(), "active");

        assert!(store.remove("cap-web-a").unwrap());
        assert!(!store.remove("cap-web-a").unwrap());
        assert_eq!(store.list().unwrap().len(), 1);
    }

    #[test]
    fn concurrent_writers_do_not_drop_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.json");
        let mut handles = Vec::new();
        for worker in 0..4 {
            let path = path.clone();
            handles.push(std::thread::spawn(move || {
                let store = ShareStore::at(path);
                for item in 0..5 {
                    store
                        .upsert(record(&format!("cap-web-{worker}-{item}")))
                        .unwrap();
                }
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(ShareStore::at(path).list().unwrap().len(), 20);
    }

    #[test]
    fn recovery_records_are_discoverable_and_removable() {
        let dir = tempfile::tempdir().unwrap();
        let store = ShareStore::at(dir.path().join("shares.json"));
        let path = store.write_recovery(&record("cap-web-r")).unwrap();
        let found = store.recovery_records().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.id, "cap-web-r");
        store.remove_recovery(&path).unwrap();
        assert!(store.recovery_records().unwrap().is_empty());
    }

    #[test]
    fn remove_if_token_keeps_a_replacement_record() {
        let dir = tempfile::tempdir().unwrap();
        let store = ShareStore::at(dir.path().join("shares.json"));
        let mut replacement = record("cap-web-r");
        replacement.revoke_token = Some("new-token".to_string());
        store.upsert(replacement).unwrap();
        assert!(!store.remove_if_token("cap-web-r", "old-token").unwrap());
        assert!(store.get("cap-web-r").unwrap().is_some());
        assert!(store.remove_if_token("cap-web-r", "new-token").unwrap());
        assert!(store.get("cap-web-r").unwrap().is_none());
    }

    #[test]
    fn registry_load_failure_still_writes_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shares.json");
        std::fs::write(&path, "{not json").unwrap();
        let store = ShareStore::at(path);
        let mut value = record("cap-web-load");
        value.service = Some("http://127.0.0.1:1".to_string());
        let error = store.persist_hosted(&value).unwrap_err().to_string();
        assert!(error.contains("revoke token saved"), "{error}");
        let recovered = store.recovery_records().unwrap();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].1.id, "cap-web-load");
    }

    #[test]
    fn triple_persistence_failure_keeps_a_manual_revoke_hint() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("home");
        std::fs::write(&blocker, "not a directory").unwrap();
        let store = ShareStore::at(blocker.join("shares.json"));
        let mut value = record("cap-web-triple");
        value.service = Some("http://127.0.0.1:1".to_string());
        let error = store.persist_hosted(&value).unwrap_err().to_string();
        assert!(error.contains("cap-web-triple"), "{error}");
        assert!(error.contains("--token token"), "{error}");
        assert!(error.contains("Manual revoke"), "{error}");
    }

    #[test]
    fn expired_status_comes_from_expiry() {
        let mut value = record("cap-web-old");
        value.expires_at = Some("2020-01-01T00:00:00Z".to_string());
        assert_eq!(value.status(), "expired");
        let expiry = chrono::DateTime::parse_from_rfc3339("2030-01-02T03:04:05Z")
            .expect("expiry")
            .with_timezone(&chrono::Utc);
        assert_eq!(
            value.status_at(expiry - chrono::Duration::seconds(1)),
            "expired"
        );
        value.expires_at = Some("2030-01-02T03:04:05Z".to_string());
        assert_eq!(
            value.status_at(expiry - chrono::Duration::seconds(1)),
            "expiring"
        );
        assert_eq!(value.status_at(expiry), "expired");
        assert_eq!(
            value.status_at(expiry + chrono::Duration::seconds(1)),
            "expired"
        );
    }

    #[test]
    fn summary_marks_fixed_snapshots_and_carries_the_digest() {
        let mut value = record("cap-web-fixed");
        value.source = None;
        value.content_hash = Some("abc".to_string());
        let summary = value.summary();
        assert!(!summary.live);
        assert!(summary.fixed_snapshot);
        assert_eq!(summary.content_hash.as_deref(), Some("abc"));

        value.source = Some(crate::cloud::ShareSource::Scope(
            crate::cloud::CapabilityScope::All,
        ));
        let summary = value.summary();
        assert!(summary.live);
        assert!(!summary.fixed_snapshot);
    }
}
