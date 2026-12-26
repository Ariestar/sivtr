//! Chunking, compression, envelope encryption, and key material.

use super::*;
pub const DEFAULT_CHUNK_BYTES: usize = 1024 * 1024;

pub(crate) const CHUNK_MIN_BYTES: usize = DEFAULT_CHUNK_BYTES / 4;

pub(crate) const CHUNK_MAX_BYTES: usize = DEFAULT_CHUNK_BYTES * 4;

pub(crate) const CHUNK_MASK: u64 = (1 << 20) - 1;

pub(crate) fn gear(byte: u8) -> u64 {
    let mut value = byte as u64;
    value = value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    value ^ (value >> 29)
}

/// Content-defined cuts: a boundary is taken when the low 20 bits of the
/// rolling gear hash are zero, bounded by min/max sizes. Insertions therefore
/// move only the affected region instead of shifting every later fixed cut.
pub(crate) fn split_chunks(jsonl: &[u8]) -> Vec<&[u8]> {
    if jsonl.is_empty() {
        return Vec::new();
    }
    let mut pieces = Vec::new();
    let mut start = 0usize;
    let mut hash = 0u64;
    for (index, byte) in jsonl.iter().enumerate() {
        hash = (hash << 1).wrapping_add(gear(*byte));
        let size = index + 1 - start;
        if size >= CHUNK_MAX_BYTES || (size >= CHUNK_MIN_BYTES && (hash & CHUNK_MASK) == 0) {
            pieces.push(&jsonl[start..=index]);
            start = index + 1;
            hash = 0;
        }
    }
    if start < jsonl.len() {
        pieces.push(&jsonl[start..]);
    }
    pieces
}

pub(crate) const ENVELOPE_MAGIC: &[u8; 8] = b"SIVBKP01";

pub(crate) const ENVELOPE_HEADER_BYTES: usize = 8 + 1 + 12;

pub(crate) const TAG_BYTES: usize = 16;

pub(crate) fn write_new_secret(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create key directory {}", parent.display()))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("Failed to create {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("Failed to write {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("Failed to sync {}", path.display()))?;
    Ok(())
}

pub fn create_library_key(path: &Path) -> Result<[u8; 32]> {
    if path.exists() {
        return load_library_key(path);
    }
    let mut key = [0_u8; MASTER_KEY_BYTES];
    getrandom::fill(&mut key).context("OS random source unavailable")?;
    write_new_secret(path, &key)
        .with_context(|| format!("Failed to create library key {}", path.display()))?;
    Ok(key)
}

/// Copy the library key to a new path, refusing to overwrite an existing file.
pub fn export_library_key(source: &Path, destination: &Path) -> Result<()> {
    let key = load_library_key(source)?;
    write_new_secret(destination, &key)
        .with_context(|| format!("Failed to export library key to {}", destination.display()))
}

/// Import a 32-byte library key, refusing to overwrite an existing key file.
pub fn import_library_key(source: &Path, destination: &Path) -> Result<()> {
    let bytes = fs::read(source)
        .with_context(|| format!("Failed to read imported key {}", source.display()))?;
    let key: [u8; 32] = bytes.try_into().map_err(|_| {
        anyhow::anyhow!(
            "imported key at {} must contain exactly 32 bytes",
            source.display()
        )
    })?;
    write_new_secret(destination, &key)
        .with_context(|| format!("Failed to install library key at {}", destination.display()))
}

pub fn load_library_key(path: &Path) -> Result<[u8; 32]> {
    let bytes =
        fs::read(path).with_context(|| format!("Failed to read library key {}", path.display()))?;
    let key: [u8; 32] = bytes.try_into().map_err(|_| {
        anyhow::anyhow!(
            "library key at {} must contain exactly 32 bytes",
            path.display()
        )
    })?;
    Ok(key)
}

pub fn create_recipient_key(path: &Path) -> Result<[u8; 32]> {
    if path.exists() {
        return load_recipient_key(path);
    }
    let mut secret = [0_u8; 32];
    getrandom::fill(&mut secret).context("OS random source unavailable")?;
    write_new_secret(path, &secret)
        .with_context(|| format!("Failed to create recipient key {}", path.display()))?;
    Ok(secret)
}

pub fn load_recipient_key(path: &Path) -> Result<[u8; 32]> {
    let bytes = fs::read(path)
        .with_context(|| format!("Failed to read recipient key {}", path.display()))?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("recipient key must contain exactly 32 bytes"))
}

pub fn recipient_public_key(secret: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*secret)).to_bytes()
}

pub fn session_key(library_key: &[u8; 32], provider: &str, session_id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"sivtr-cloud-session-v1");
    hasher.update(library_key);
    hasher.update(b"\0");
    hasher.update(provider.as_bytes());
    hasher.update(b"\0");
    hasher.update(session_id.as_bytes());
    hasher.finalize().into()
}

pub(crate) struct PreparedChunk {
    pub(crate) hash: String,
    pub(crate) envelope: Vec<u8>,
    pub(crate) bytes: u64,
}

pub(crate) fn prepare_chunk(
    key: &[u8; 32],
    session_id: &str,
    piece: &[u8],
    codec: ChunkCodec,
) -> Result<PreparedChunk> {
    let hash = sha256_hex(piece);
    let compressed = compress(piece, codec)?;
    let envelope = encrypt(&compressed, key, &chunk_aad(session_id, &hash))?;
    Ok(PreparedChunk {
        hash,
        envelope,
        bytes: piece.len() as u64,
    })
}

/// Compression used for one encrypted payload. Cloud sync and device
/// capabilities use zstd; hosted bundles keep gzip because the share worker
/// decodes them with Web `DecompressionStream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChunkCodec {
    Gzip,
    Zstd,
}

pub(crate) fn compress(bytes: &[u8], codec: ChunkCodec) -> Result<Vec<u8>> {
    match codec {
        ChunkCodec::Gzip => {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            encoder
                .write_all(bytes)
                .context("Failed to compress cloud data")?;
            encoder
                .finish()
                .context("Failed to finish cloud compression")
        }
        ChunkCodec::Zstd => {
            zstd::stream::encode_all(bytes, 3).context("Failed to compress cloud data")
        }
    }
}

pub(crate) fn decompress(bytes: &[u8], codec: ChunkCodec) -> Result<Vec<u8>> {
    match codec {
        ChunkCodec::Gzip => decompress_gzip(bytes),
        ChunkCodec::Zstd => {
            let mut decoder = ruzstd::decoding::StreamingDecoder::new(bytes)
                .context("Failed to initialize the zstd decoder")?;
            let mut output = Vec::new();
            decoder
                .read_to_end(&mut output)
                .context("Failed to decompress cloud data")?;
            Ok(output)
        }
    }
}

fn decompress_gzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = GzDecoder::new(bytes);
    let mut output = Vec::new();
    decoder
        .read_to_end(&mut output)
        .context("Failed to decompress gzip cloud data")?;
    Ok(output)
}

/// Decrypt, decompress, and verify one stored chunk. Every read path uses this
/// helper so the integrity checks cannot drift between sync, verify, and
/// hosted bundles.
pub(crate) fn decode_chunk(
    envelope: &[u8],
    key: &[u8; 32],
    session_id: &str,
    hash: &str,
    codec: ChunkCodec,
) -> Result<Vec<u8>> {
    let plaintext = decrypt(envelope, key, &chunk_aad(session_id, hash))?;
    let bytes = decompress(&plaintext, codec)
        .with_context(|| format!("Failed to decompress cloud chunk {hash}"))?;
    ensure!(
        sha256_hex(&bytes) == hash,
        "cloud chunk {hash} hash mismatch"
    );
    Ok(bytes)
}

pub(crate) fn encrypt(plaintext: &[u8], key: &[u8; 32], aad: &str) -> Result<Vec<u8>> {
    let mut nonce_bytes = [0_u8; 12];
    getrandom::fill(&mut nonce_bytes).context("OS random source unavailable")?;
    let cipher_key = Key::<Aes256Gcm>::try_from(key.as_slice())
        .map_err(|_| anyhow::anyhow!("invalid library master key"))?;
    let nonce = Nonce::try_from(nonce_bytes.as_slice())
        .map_err(|_| anyhow::anyhow!("invalid cloud nonce"))?;
    let cipher = Aes256Gcm::new(&cipher_key);
    let sealed = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| anyhow::anyhow!("AES-GCM cloud encryption failed"))?;
    let mut envelope = Vec::with_capacity(ENVELOPE_HEADER_BYTES + sealed.len());
    envelope.extend_from_slice(ENVELOPE_MAGIC);
    envelope.push(SCHEMA_VERSION as u8);
    envelope.extend_from_slice(&nonce_bytes);
    envelope.extend_from_slice(&sealed);
    Ok(envelope)
}

pub(crate) fn decrypt(envelope: &[u8], key: &[u8; 32], aad: &str) -> Result<Vec<u8>> {
    ensure!(
        envelope.len() >= ENVELOPE_HEADER_BYTES + TAG_BYTES,
        "cloud envelope is truncated"
    );
    ensure!(
        &envelope[..8] == ENVELOPE_MAGIC,
        "cloud envelope has an invalid header"
    );
    ensure!(
        envelope[8] == SCHEMA_VERSION as u8,
        "unsupported cloud envelope version {}",
        envelope[8]
    );
    let nonce_bytes = &envelope[9..21];
    let sealed = &envelope[ENVELOPE_HEADER_BYTES..];
    let cipher_key = Key::<Aes256Gcm>::try_from(key.as_slice())
        .map_err(|_| anyhow::anyhow!("invalid library master key"))?;
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| anyhow::anyhow!("invalid cloud nonce"))?;
    let cipher = Aes256Gcm::new(&cipher_key);
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: sealed,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| {
            anyhow::anyhow!("cloud decryption failed; check the master key and remote data")
        })
}

pub(crate) fn manifest_aad() -> String {
    format!("sivtr-cloud-catalog-v{SCHEMA_VERSION}")
}

pub(crate) fn chunk_aad(session_id: &str, hash: &str) -> String {
    format!("sivtr-cloud-chunk-v{SCHEMA_VERSION}:{session_id}:{hash}")
}

pub(crate) fn chunk_key(hash: &str, scope: &str) -> Result<String> {
    ensure!(hash.len() >= 2, "invalid cloud chunk hash");
    Ok(format!("objects/{}/{}/{}", scope, &hash[..2], hash))
}

pub(crate) fn chunk_scope(key: &[u8; 32], session_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"sivtr-cloud-scope-v1");
    hasher.update(key);
    hasher.update(b"\0");
    hasher.update(session_id.as_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Short stable fingerprint for displaying a configured library key without
/// exposing the key bytes.
pub fn key_fingerprint(key: &[u8; 32]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"sivtr-cloud-key-fingerprint-v1");
    hasher.update(key);
    let digest = hasher.finalize();
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex_digest(Sha256::digest(bytes).as_slice())
}

pub(crate) fn hex_digest(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

pub(crate) fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::{export_library_key, import_library_key, load_library_key};

    #[test]
    fn library_key_export_import_round_trips() {
        let directory = tempfile::tempdir().expect("create temporary directory");
        let source = directory.path().join("cloud.key");
        let backup = directory.path().join("backup.key");
        let restored = directory.path().join("restored.key");
        std::fs::write(&source, [7_u8; 32]).expect("seed key");
        export_library_key(&source, &backup).expect("export key");
        import_library_key(&backup, &restored).expect("import key");
        assert_eq!(load_library_key(&restored).expect("load key"), [7_u8; 32]);
        assert!(import_library_key(&backup, &restored).is_err());
    }
}
