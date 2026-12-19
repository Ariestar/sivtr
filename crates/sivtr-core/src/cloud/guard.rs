//! Shared write admission for every remote mutation.
//!
//! All library writers take the cloud lock, reject a pending rekey journal,
//! and verify that the library key still decrypts the current catalog before
//! mutating anything. A writer using an old key after a rotation fails here
//! instead of inserting old-key objects into the new-key library.

use anyhow::{bail, Context, Result};

use super::*;
use crate::studio::replica;
use crate::studio::replica::{org as replica_org, snapshot as replica_snapshot};

/// Verify that `key` is the current library key while the caller already
/// holds the cloud lock. Returns the decrypted catalog when one exists.
pub(crate) fn validate_library_write_locked(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    expected_generation: Option<u64>,
) -> Result<Catalog> {
    ensure!(
        !super::rekey::pending_rekey(backend)?,
        "a cloud rekey is in progress or pending recovery; finish it with \
         `sivtr sync rekey --yes` before writing"
    );
    let catalog = super::catalog::read_catalog_if_present(backend, key).with_context(|| {
        "cloud catalog cannot be decrypted with this library key; the key may have been \
         rotated or the catalog is corrupt; refusing the write (restore the current key or \
         run `sivtr sync rekey --yes` to recover)"
    })?;
    match catalog {
        Some(catalog) => {
            if let Some(expected) = expected_generation {
                ensure!(
                    catalog.generation == expected,
                    "cloud catalog generation changed (expected {expected}, found {}); \
                     refresh before writing",
                    catalog.generation
                );
            }
            Ok(catalog)
        }
        None => {
            verify_key_bound_objects(backend, key).with_context(|| {
                "cloud library has no catalog and its existing objects do not all decrypt \
                 with this library key; refusing the write (restore a consistent key or run \
                 `sivtr sync rekey --yes` to recover)"
            })?;
            Ok(Catalog::default())
        }
    }
}

/// Acquire the cloud lock and verify current-key write admission under it.
pub(crate) fn acquire_library_write_lock<'a>(
    backend: &'a dyn CloudBackend,
    key: &[u8; 32],
    expected_generation: Option<u64>,
) -> Result<(CloudLock<'a>, Catalog)> {
    let lock = acquire_cloud_lock(backend)?;
    let catalog = validate_library_write_locked(backend, key, expected_generation)?;
    lock.ensure_held()?;
    Ok((lock, catalog))
}

/// Reject an unsafe pending-rekey state for writes that do not carry a key
/// (for example capability revocation).
pub(crate) fn ensure_no_pending_rekey(backend: &dyn CloudBackend) -> Result<()> {
    if super::rekey::pending_rekey(backend)? {
        bail!(
            "a cloud rekey is in progress or pending recovery; finish it with \
             `sivtr sync rekey --yes` before writing"
        );
    }
    Ok(())
}

fn verify_key_bound_objects(backend: &dyn CloudBackend, key: &[u8; 32]) -> Result<()> {
    for object in backend.list(versions::VERSION_PREFIX)? {
        let (canonical_id, content_hash) = versions::parse_version_key(&object.key)?;
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!(
                "cloud version `{}` disappeared during write validation",
                object.key
            )
        })?;
        super::rekey::decode_version_object_checked(
            &bytes,
            key,
            canonical_id,
            content_hash,
            &object.key,
        )?;
    }
    for object in backend.list(replica::PREFIX)? {
        let id = replica::parse_object_id(&object.key)?;
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!(
                "replica `{}` disappeared during write validation",
                object.key
            )
        })?;
        replica::decrypt_replica_plaintext(key, id, &bytes)?;
    }
    for object in backend.list(replica::SNAPSHOT_PREFIX)? {
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!(
                "metadata snapshot `{}` disappeared during write validation",
                object.key
            )
        })?;
        replica_snapshot::decrypt_snapshot_bytes(key, &object.key, &bytes)?;
    }
    for object in backend.list(replica::ORG_PREFIX)? {
        let bytes = backend.get(&object.key)?.with_context(|| {
            format!(
                "organization sync `{}` disappeared during write validation",
                object.key
            )
        })?;
        replica_org::decrypt_org_document(key, &object.key, &bytes)?;
    }
    Ok(())
}
