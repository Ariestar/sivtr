//! Cross-process sync lock stored in the cloud backend.

use super::*;

pub(crate) const LOCK_KEY: &str = "sync.lock";

pub(crate) const LOCK_TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LockRecord {
    owner: String,
    expires_at: u64,
}

pub(crate) struct CloudLock<'a> {
    backend: &'a dyn CloudBackend,
    owner: String,
}

impl Drop for CloudLock<'_> {
    fn drop(&mut self) {
        let _ = release_cloud_lock(self.backend, &self.owner);
    }
}

pub(crate) fn random_lock_owner() -> Result<String> {
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).context("OS random source unavailable")?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) fn acquire_cloud_lock(backend: &dyn CloudBackend) -> Result<CloudLock<'_>> {
    let owner = random_lock_owner()?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let expires_at = now.saturating_add(LOCK_TTL.as_secs());
    let payload = serde_json::to_vec(&LockRecord {
        owner: owner.clone(),
        expires_at,
    })
    .context("Failed to serialize cloud lock")?;
    for _ in 0..2 {
        if backend.put_if_absent(LOCK_KEY, &payload)? {
            return Ok(CloudLock { backend, owner });
        }
        let Some(existing) = backend.get(LOCK_KEY)? else {
            continue;
        };
        let expired = serde_json::from_slice::<LockRecord>(&existing)
            .map(|record| record.expires_at <= now)
            .unwrap_or(true);
        if !expired {
            anyhow::bail!("cloud sync is locked by another device");
        }
        backend.delete(LOCK_KEY)?;
    }
    anyhow::bail!("cloud sync is locked by another device")
}

pub(crate) fn release_cloud_lock(backend: &dyn CloudBackend, owner: &str) -> Result<()> {
    let Some(existing) = backend.get(LOCK_KEY)? else {
        return Ok(());
    };
    let Some(record) = serde_json::from_slice::<LockRecord>(&existing).ok() else {
        return Ok(());
    };
    if record.owner == owner {
        backend.delete(LOCK_KEY)?;
    }
    Ok(())
}
