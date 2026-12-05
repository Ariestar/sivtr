//! One local registry for every share this device owns or created.
//!
//! Device capabilities and hosted web links used to live in separate files
//! (`web-shares.json`, `shares/*.token`). This module is the single local
//! record: listing, lookup, and revocation all read it, and each share
//! creation path writes one [`ShareRecord`].
//!
//! Every operation holds an OS-backed exclusive file lock across the full
//! read-modify-write sequence, so the CLI and daemon cannot drop each other's
//! records. The lock is released automatically if the process dies.

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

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
}

impl ShareRecord {
    /// `expired` once the recorded expiry has passed; `active` otherwise.
    pub fn status(&self) -> &'static str {
        match self
            .expires_at
            .as_deref()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        {
            Some(expires_at) if expires_at.with_timezone(&Utc) <= Utc::now() => "expired",
            _ => "active",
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
        self.load_or_migrate()
    }

    pub fn get(&self, id: &str) -> Result<Option<ShareRecord>> {
        Ok(self.list()?.into_iter().find(|share| share.id == id))
    }

    pub fn upsert(&self, record: ShareRecord) -> Result<()> {
        let _lock = self.lock()?;
        let mut shares = self.load_or_migrate()?;
        match shares.iter_mut().find(|share| share.id == record.id) {
            Some(existing) => *existing = record,
            None => shares.push(record),
        }
        self.save(&shares)
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let mut shares = self.load_or_migrate()?;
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
        let mut shares = self.load_or_migrate()?;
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
            let mut shares = self.load_or_migrate()?;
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
                    .unwrap_or_else(crate::share_service::service_url);
                if let Some(token) = record.revoke_token.as_deref() {
                    if crate::share_service::revoke_hosted(&service, &record.id, token).is_ok() {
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

    fn load_or_migrate(&self) -> Result<Vec<ShareRecord>> {
        if self.path.exists() {
            let text = fs::read_to_string(&self.path)
                .with_context(|| format!("failed to read {}", self.path.display()))?;
            let file: RegistryFile = serde_json::from_str(&text)
                .with_context(|| format!("invalid share registry {}", self.path.display()))?;
            return Ok(file.shares);
        }
        let migrated = self.migrate_legacy()?;
        self.save(&migrated)?;
        Ok(migrated)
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

    /// Import the two pre-registry stores exactly once: `web-shares.json`
    /// (device capabilities created from the web app) and `shares/*.token`
    /// (hosted revoke tokens). Legacy files are left in place. Any read error
    /// aborts the migration so a later run can import the complete set.
    fn migrate_legacy(&self) -> Result<Vec<ShareRecord>> {
        let Some(home) = self.path.parent() else {
            return Ok(Vec::new());
        };
        let mut shares: Vec<ShareRecord> = Vec::new();

        let legacy = home.join("web-shares.json");
        if let Some(text) = read_optional(&legacy)? {
            let values: Vec<serde_json::Value> = serde_json::from_str(&text)
                .with_context(|| format!("invalid legacy share file {}", legacy.display()))?;
            for value in values {
                let Some(id) = value.get("id").and_then(|id| id.as_str()) else {
                    continue;
                };
                shares.push(ShareRecord {
                    id: id.to_string(),
                    kind: ShareKind::Device,
                    scope: value
                        .get("scope")
                        .and_then(|scope| scope.as_str())
                        .map(str::to_string),
                    recipient: value
                        .get("recipient")
                        .and_then(|recipient| recipient.as_str())
                        .map(str::to_string),
                    url: None,
                    service: None,
                    revoke_token: None,
                    size_bytes: None,
                    created_at: value
                        .get("createdAt")
                        .and_then(|created| created.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    expires_at: value
                        .get("expiresAt")
                        .and_then(|expires| expires.as_str())
                        .map(str::to_string),
                });
            }
        }

        let tokens = home.join("shares");
        match fs::read_dir(&tokens) {
            Ok(entries) => {
                for entry in entries {
                    let entry =
                        entry.with_context(|| format!("failed to read {}", tokens.display()))?;
                    let path = entry.path();
                    if path.extension().and_then(|value| value.to_str()) != Some("token") {
                        continue;
                    }
                    let Some(id) = path.file_stem().and_then(|value| value.to_str()) else {
                        continue;
                    };
                    let token = fs::read_to_string(&path)
                        .with_context(|| format!("failed to read {}", path.display()))?;
                    // The pre-registry CLI used the configured service; keep it
                    // when the environment still provides one.
                    let service = crate::share_service::service_url();
                    let public_base = migration_public_base();
                    shares.push(ShareRecord {
                        id: id.to_string(),
                        kind: ShareKind::Hosted,
                        scope: None,
                        recipient: None,
                        url: Some(format!("{public_base}/s/{id}")),
                        service: Some(service),
                        revoke_token: Some(token.trim().to_string()),
                        size_bytes: None,
                        created_at: path
                            .metadata()
                            .ok()
                            .and_then(|meta| meta.modified().ok())
                            .map(DateTime::<Utc>::from)
                            .map(|time| time.to_rfc3339())
                            .unwrap_or_default(),
                        expires_at: None,
                    });
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("failed to read {}", tokens.display()));
            }
        }

        Ok(shares)
    }
}

/// Public origin for migrated links: the explicit override when present,
/// otherwise the default Pages address.
fn migration_public_base() -> String {
    std::env::var("SIVTR_SHARE_BASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.trim_end_matches('/').to_string())
        .unwrap_or_else(|| crate::share_service::DEFAULT_PUBLIC_BASE.to_string())
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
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
    use super::{ShareKind, ShareRecord, ShareStore};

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
        }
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
    fn invalid_legacy_share_file_aborts_migration() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("web-shares.json"), "{not json").unwrap();
        let store = ShareStore::at(dir.path().join("shares.json"));
        assert!(store.list().is_err());
        assert!(!dir.path().join("shares.json").exists());
    }

    #[test]
    fn expired_status_comes_from_expiry() {
        let mut value = record("cap-web-old");
        value.expires_at = Some("2020-01-01T00:00:00Z".to_string());
        assert_eq!(value.status(), "expired");
    }
}
