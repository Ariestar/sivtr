//! Encrypted per-session version history stored beside the cloud catalog.
//!
//! The catalog only describes the newest copy of a session. A version object
//! freezes one [`SessionEntry`] (chunk refs, usage events, attachment refs) by
//! content hash, so an older copy can be restored without rewriting history.
//! Version objects are encrypted with the library key and bind the canonical
//! session id and content hash through the AEAD associated data.
//!
//! Garbage collection treats every published version and every chunk it
//! references as live. A corrupt version object therefore aborts collection
//! instead of silently deleting data an old version still needs.

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

use super::*;

/// Object-key prefix reserved for session version history.
pub const VERSION_PREFIX: &str = "drive/versions/";

const VERSION_SCHEMA: u32 = 1;

/// One frozen session entry, stored encrypted under `drive/versions/`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub schema_version: u32,
    pub canonical_id: String,
    pub provider: String,
    pub session_id: String,
    pub content_hash: String,
    pub generation: u64,
    pub device_id: String,
    pub saved_at: String,
    pub record_count: usize,
    pub entry: SessionEntry,
}

/// Summary of one remote version, safe to return to callers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RemoteVersion {
    pub canonical_id: String,
    pub content_hash: String,
    pub provider: String,
    pub session_id: String,
    pub generation: u64,
    pub device_id: String,
    pub saved_at: String,
    pub record_count: usize,
    pub bytes: u64,
}

/// A decrypted version object.
#[derive(Debug, Clone)]
pub struct LoadedVersion {
    pub manifest: VersionManifest,
    pub version: RemoteVersion,
}

pub(crate) fn validate_canonical_id(canonical_id: &str) -> Result<()> {
    let parsed = uuid::Uuid::parse_str(canonical_id)
        .with_context(|| format!("`{canonical_id}` is not a canonical session id"))?;
    ensure!(
        parsed.to_string() == canonical_id,
        "`{canonical_id}` is not a canonical session id"
    );
    Ok(())
}

pub(crate) fn validate_content_hash(content_hash: &str) -> Result<()> {
    ensure!(
        content_hash.len() == 64
            && content_hash
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
        "`{content_hash}` is not a lowercase sha256 content hash"
    );
    Ok(())
}

pub(crate) fn version_key(canonical_id: &str, content_hash: &str) -> Result<String> {
    validate_canonical_id(canonical_id)?;
    validate_content_hash(content_hash)?;
    Ok(format!("{VERSION_PREFIX}{canonical_id}/{content_hash}.enc"))
}

pub(crate) fn version_aad(canonical_id: &str, content_hash: &str) -> String {
    format!("sivtr-cloud-version-v{VERSION_SCHEMA}:{canonical_id}:{content_hash}")
}

pub(crate) fn parse_version_key(object_key: &str) -> Result<(&str, &str)> {
    let rest = object_key
        .strip_prefix(VERSION_PREFIX)
        .with_context(|| format!("`{object_key}` is not a version object key"))?;
    let (canonical_id, file_name) = rest
        .split_once('/')
        .with_context(|| format!("version object `{object_key}` has no canonical id"))?;
    let content_hash = file_name
        .strip_suffix(".enc")
        .with_context(|| format!("version object `{object_key}` has no .enc suffix"))?;
    validate_canonical_id(canonical_id)?;
    validate_content_hash(content_hash)?;
    Ok((canonical_id, content_hash))
}

fn entry_bytes(entry: &SessionEntry) -> u64 {
    entry
        .chunks
        .iter()
        .map(|chunk| chunk.bytes)
        .chain(entry.attachments.iter().map(|attachment| attachment.bytes))
        .sum()
}

pub(crate) fn remote_version(manifest: &VersionManifest) -> RemoteVersion {
    RemoteVersion {
        canonical_id: manifest.canonical_id.clone(),
        content_hash: manifest.content_hash.clone(),
        provider: manifest.provider.clone(),
        session_id: manifest.session_id.clone(),
        generation: manifest.generation,
        device_id: manifest.device_id.clone(),
        saved_at: manifest.saved_at.clone(),
        record_count: manifest.record_count,
        bytes: entry_bytes(&manifest.entry),
    }
}

pub(crate) fn validate_manifest(
    manifest: &VersionManifest,
    canonical_id: &str,
    content_hash: &str,
) -> Result<()> {
    ensure!(
        manifest.schema_version == VERSION_SCHEMA,
        "unsupported cloud version schema {}",
        manifest.schema_version
    );
    ensure!(
        manifest.canonical_id == canonical_id,
        "cloud version object belongs to `{}` but `{canonical_id}` was requested",
        manifest.canonical_id
    );
    ensure!(
        manifest.content_hash == content_hash,
        "cloud version object declares hash `{}` but `{content_hash}` was requested",
        manifest.content_hash
    );
    ensure!(
        manifest.entry.content_hash == content_hash,
        "cloud version entry hash `{}` does not match `{content_hash}`",
        manifest.entry.content_hash
    );
    ensure!(
        manifest.entry.provider == manifest.provider
            && manifest.entry.session_id == manifest.session_id,
        "cloud version session metadata is inconsistent"
    );
    ensure!(
        crate::record::global_session_id_for(&manifest.provider, &manifest.session_id)
            == canonical_id,
        "cloud version `{canonical_id}` does not match provider `{}` session `{}`",
        manifest.provider,
        manifest.session_id
    );
    Ok(())
}

/// One decrypted version object as stored on the remote. Rekey and cleanup
/// operate on the raw ciphertext digest so a concurrent rewrite invalidates
/// a preview or staging plan.
#[derive(Debug, Clone)]
pub(crate) struct RawVersionObject {
    pub object_key: String,
    pub canonical_id: String,
    pub content_hash: String,
    pub manifest: VersionManifest,
    pub ciphertext: Vec<u8>,
    pub ciphertext_sha256: String,
}

pub(crate) fn read_version_object(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    canonical_id: &str,
    content_hash: &str,
) -> Result<RawVersionObject> {
    let object_key = version_key(canonical_id, content_hash)?;
    let envelope = backend
        .get(&object_key)?
        .with_context(|| format!("cloud version `{canonical_id}/{content_hash}` is missing"))?;
    let plaintext = decrypt(&envelope, key, &version_aad(canonical_id, content_hash))?;
    let bytes = decompress(&plaintext, ChunkCodec::Zstd)
        .with_context(|| format!("failed to decompress cloud version `{object_key}`"))?;
    let manifest: VersionManifest = serde_json::from_slice(&bytes)
        .with_context(|| format!("failed to parse cloud version `{object_key}`"))?;
    validate_manifest(&manifest, canonical_id, content_hash)?;
    Ok(RawVersionObject {
        ciphertext_sha256: sha256_hex(&envelope),
        ciphertext: envelope,
        object_key,
        canonical_id: canonical_id.to_string(),
        content_hash: content_hash.to_string(),
        manifest,
    })
}

/// Decrypt and validate every version object on the remote, sorted by object key.
pub(crate) fn load_version_objects(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<Vec<RawVersionObject>> {
    let mut objects = backend.list(VERSION_PREFIX)?;
    objects.sort_by(|left, right| left.key.cmp(&right.key));
    let mut versions = Vec::with_capacity(objects.len());
    for object in objects {
        let (canonical_id, content_hash) = parse_version_key(&object.key)?;
        versions.push(read_version_object(
            backend,
            key,
            canonical_id,
            content_hash,
        )?);
    }
    Ok(versions)
}

/// Encrypt one decompressed version manifest under `key` for its fixed key path.
pub(crate) fn encrypt_version_plaintext(
    key: &[u8; 32],
    canonical_id: &str,
    content_hash: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    encrypt(plaintext, key, &version_aad(canonical_id, content_hash))
}

fn read_manifest(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    canonical_id: &str,
    content_hash: &str,
) -> Result<VersionManifest> {
    Ok(read_version_object(backend, key, canonical_id, content_hash)?.manifest)
}

/// Publish one session entry as a version. Publishing is content addressed and
/// idempotent; the return flag is true when the object was newly written.
pub fn publish_version(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    canonical_id: &str,
    generation: u64,
    entry: &SessionEntry,
) -> Result<(RemoteVersion, bool)> {
    validate_canonical_id(canonical_id)?;
    validate_content_hash(&entry.content_hash)?;
    ensure!(
        crate::record::global_session_id_for(&entry.provider, &entry.session_id) == canonical_id,
        "catalog entry `{}/{}` does not belong to `{canonical_id}`",
        entry.provider,
        entry.session_id
    );
    let (lock, _catalog) = acquire_library_write_lock(backend, key, Some(generation))?;
    publish_version_locked(
        backend,
        key,
        device_id,
        canonical_id,
        generation,
        entry,
        &lock,
    )
}

/// Publish a version while the caller already holds the validated cloud
/// write lock, avoiding a reentrant lock acquisition.
pub(crate) fn publish_version_locked(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    device_id: &str,
    canonical_id: &str,
    generation: u64,
    entry: &SessionEntry,
    lock: &CloudLock<'_>,
) -> Result<(RemoteVersion, bool)> {
    validate_canonical_id(canonical_id)?;
    validate_content_hash(&entry.content_hash)?;
    ensure!(
        crate::record::global_session_id_for(&entry.provider, &entry.session_id) == canonical_id,
        "catalog entry `{}/{}` does not belong to `{canonical_id}`",
        entry.provider,
        entry.session_id
    );
    validate_library_write_locked(backend, key, Some(generation))?;
    lock.ensure_held()?;
    let object_key = version_key(canonical_id, &entry.content_hash)?;
    if backend.get(&object_key)?.is_some() {
        let manifest = read_manifest(backend, key, canonical_id, &entry.content_hash)?;
        return Ok((remote_version(&manifest), false));
    }
    let manifest = VersionManifest {
        schema_version: VERSION_SCHEMA,
        canonical_id: canonical_id.to_string(),
        provider: entry.provider.clone(),
        session_id: entry.session_id.clone(),
        content_hash: entry.content_hash.clone(),
        generation,
        device_id: device_id.to_string(),
        saved_at: now_rfc3339(),
        record_count: entry.record_count,
        entry: entry.clone(),
    };
    let plaintext = compress(
        &serde_json::to_vec(&manifest).context("failed to serialize cloud version")?,
        ChunkCodec::Zstd,
    )?;
    let envelope = encrypt(
        &plaintext,
        key,
        &version_aad(canonical_id, &entry.content_hash),
    )?;
    lock.ensure_held()?;
    let written = backend.put_if_absent(&object_key, &envelope)?;
    if !written {
        let manifest = read_manifest(backend, key, canonical_id, &entry.content_hash)?;
        return Ok((remote_version(&manifest), false));
    }
    Ok((remote_version(&manifest), true))
}

/// List every version published for one canonical session, oldest first.
pub fn list_versions(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    canonical_id: &str,
) -> Result<Vec<RemoteVersion>> {
    validate_canonical_id(canonical_id)?;
    let prefix = format!("{VERSION_PREFIX}{canonical_id}/");
    let mut versions = Vec::new();
    for object in backend.list(&prefix)? {
        let (object_canonical, content_hash) = parse_version_key(&object.key)?;
        let manifest = read_manifest(backend, key, object_canonical, content_hash)?;
        versions.push(remote_version(&manifest));
    }
    versions.sort_by(|left, right| {
        left.generation
            .cmp(&right.generation)
            .then_with(|| left.saved_at.cmp(&right.saved_at))
            .then_with(|| left.content_hash.cmp(&right.content_hash))
    });
    Ok(versions)
}

/// Load one version object for restore.
pub fn load_version(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    canonical_id: &str,
    content_hash: &str,
) -> Result<LoadedVersion> {
    let manifest = read_manifest(backend, key, canonical_id, content_hash)?;
    Ok(LoadedVersion {
        version: remote_version(&manifest),
        manifest,
    })
}

/// Chunk and attachment object keys referenced by one session entry, using
/// the library key's session scope.
pub(crate) fn entry_object_keys(key: &[u8; 32], entry: &SessionEntry) -> Result<Vec<String>> {
    let session_key = session_key(key, &entry.provider, &entry.session_id);
    let scope = chunk_scope(&session_key, &entry.session_id);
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

/// Attachment-only object keys referenced by one entry.
pub(crate) fn entry_attachment_object_keys(
    key: &[u8; 32],
    entry: &SessionEntry,
) -> Result<Vec<String>> {
    let session_key = session_key(key, &entry.provider, &entry.session_id);
    let scope = chunk_scope(&session_key, &entry.session_id);
    entry
        .attachments
        .iter()
        .flat_map(|attachment| attachment.chunks.iter())
        .map(|chunk| chunk_key(&chunk.hash, &scope))
        .collect()
}

/// Object keys that cloud garbage collection must keep alive: every version
/// manifest and every chunk an older version references. A corrupt manifest
/// aborts collection rather than risking deletion of a referenced chunk.
pub fn protected_object_keys(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> Result<BTreeSet<String>> {
    protected_object_keys_excluding(backend, key, &BTreeSet::new())
}

/// Like [`protected_object_keys`], ignoring version object keys listed in
/// `exclude` (used to preview reclamation after an explicit version prune).
pub(crate) fn protected_object_keys_excluding(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    exclude: &BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    let mut protected = BTreeSet::new();
    for object in backend.list(VERSION_PREFIX)? {
        if exclude.contains(&object.key) {
            continue;
        }
        let (canonical_id, content_hash) = parse_version_key(&object.key)?;
        let manifest =
            read_manifest(backend, key, canonical_id, content_hash).with_context(|| {
                format!(
                    "refusing to garbage collect: version `{}` is unreadable",
                    object.key
                )
            })?;
        protected.insert(object.key);
        protected.extend(entry_object_keys(key, &manifest.entry)?);
    }
    Ok(protected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(session_id: &str, content_hash: &str) -> SessionEntry {
        SessionEntry {
            provider: "terminal".to_string(),
            session_id: session_id.to_string(),
            source_path: String::new(),
            cwd: None,
            workspace_key: String::new(),
            title: None,
            project: String::new(),
            starred: false,
            started_at: None,
            ended_at: None,
            content_hash: content_hash.to_string(),
            usage_events: Vec::new(),
            record_count: 0,
            preview: String::new(),
            chunks: Vec::new(),
            attachments: Vec::new(),
        }
    }

    fn hash(byte: u8) -> String {
        format!("{byte:02x}").repeat(32)
    }

    #[test]
    fn version_round_trips_and_lists() {
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let key = [9_u8; 32];
        let canonical = crate::record::global_session_id_for("terminal", "versioned");
        let entry = entry("versioned", &hash(1));
        let (published, written) =
            publish_version(&backend, &key, "device", &canonical, 3, &entry).expect("publish");
        assert!(written);
        let (again, written) =
            publish_version(&backend, &key, "device", &canonical, 3, &entry).expect("publish");
        assert!(!written);
        assert_eq!(published, again);

        let versions = list_versions(&backend, &key, &canonical).expect("list");
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].content_hash, hash(1));
        let loaded = load_version(&backend, &key, &canonical, &hash(1)).expect("load");
        assert_eq!(loaded.manifest.entry.session_id, "versioned");
        let protected = protected_object_keys(&backend, &key).expect("protect");
        assert!(protected.iter().any(|key| key.starts_with(VERSION_PREFIX)));
    }

    #[test]
    fn version_rejects_foreign_canonical_id() {
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let key = [10_u8; 32];
        let canonical = crate::record::global_session_id_for("terminal", "versioned");
        let error = publish_version(
            &backend,
            &key,
            "device",
            &canonical,
            1,
            &entry("other", &hash(2)),
        )
        .expect_err("mismatched session must be rejected");
        assert!(format!("{error:#}").contains("does not belong"));
    }

    #[test]
    fn corrupt_version_aborts_protection() {
        let directory = tempfile::tempdir().expect("temporary cloud directory");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        let key = [11_u8; 32];
        let canonical = crate::record::global_session_id_for("terminal", "versioned");
        publish_version(
            &backend,
            &key,
            "device",
            &canonical,
            1,
            &entry("versioned", &hash(3)),
        )
        .expect("publish");
        let object_key = version_key(&canonical, &hash(3)).expect("version key");
        backend
            .put(&object_key, b"not an envelope")
            .expect("corrupt");
        assert!(protected_object_keys(&backend, &key).is_err());
    }
}
