//! One local registry for every share this device owns or created.
//!
//! Device capabilities and hosted web links used to live in separate files
//! (`web-shares.json`, `shares/*.token`). This module is the single local
//! record: listing, lookup, and revocation all read it, and each share
//! creation path writes one [`ShareRecord`].

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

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

/// File-backed share registry. Writes are atomic (temp file + rename).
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
        if self.path.exists() {
            let text = std::fs::read_to_string(&self.path)
                .with_context(|| format!("failed to read {}", self.path.display()))?;
            let file: RegistryFile = serde_json::from_str(&text)
                .with_context(|| format!("invalid share registry {}", self.path.display()))?;
            return Ok(file.shares);
        }
        let migrated = self.migrate_legacy()?;
        self.save(&migrated)?;
        Ok(migrated)
    }

    pub fn get(&self, id: &str) -> Result<Option<ShareRecord>> {
        Ok(self.list()?.into_iter().find(|share| share.id == id))
    }

    pub fn upsert(&self, record: ShareRecord) -> Result<()> {
        let mut shares = self.list()?;
        match shares.iter_mut().find(|share| share.id == record.id) {
            Some(existing) => *existing = record,
            None => shares.push(record),
        }
        self.save(&shares)
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let mut shares = self.list()?;
        let before = shares.len();
        shares.retain(|share| share.id != id);
        let removed = shares.len() != before;
        if removed {
            self.save(&shares)?;
        }
        Ok(removed)
    }

    fn save(&self, shares: &[ShareRecord]) -> Result<()> {
        let file = RegistryFile {
            version: 1,
            shares: shares.to_vec(),
        };
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let temporary = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(&file)?;
        std::fs::write(&temporary, bytes)
            .with_context(|| format!("failed to write {}", temporary.display()))?;
        restrict_permissions(&temporary)?;
        std::fs::rename(&temporary, &self.path)
            .with_context(|| format!("failed to replace {}", self.path.display()))
    }

    /// Import the two pre-registry stores exactly once: `web-shares.json`
    /// (device capabilities created from the web app) and `shares/*.token`
    /// (hosted revoke tokens). Legacy files are left in place.
    fn migrate_legacy(&self) -> Result<Vec<ShareRecord>> {
        let Some(home) = self.path.parent() else {
            return Ok(Vec::new());
        };
        let mut shares: Vec<ShareRecord> = Vec::new();

        let legacy = home.join("web-shares.json");
        if let Ok(text) = std::fs::read_to_string(&legacy) {
            if let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(&text) {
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
        }

        let tokens = home.join("shares");
        if let Ok(entries) = std::fs::read_dir(&tokens) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|value| value.to_str()) != Some("token") {
                    continue;
                }
                let Some(id) = path.file_stem().and_then(|value| value.to_str()) else {
                    continue;
                };
                let Ok(token) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let service = crate::share_service::DEFAULT_SERVICE.to_string();
                shares.push(ShareRecord {
                    id: id.to_string(),
                    kind: ShareKind::Hosted,
                    scope: None,
                    recipient: None,
                    url: Some(format!(
                        "{}/s/{id}",
                        crate::share_service::DEFAULT_PUBLIC_BASE
                    )),
                    service: Some(service),
                    revoke_token: Some(token.trim().to_string()),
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

        Ok(shares)
    }
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .with_context(|| format!("failed to restrict {}", path.display()))
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<()> {
    Ok(())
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
    fn expired_status_comes_from_expiry() {
        let mut value = record("cap-web-old");
        value.expires_at = Some("2020-01-01T00:00:00Z".to_string());
        assert_eq!(value.status(), "expired");
    }
}
