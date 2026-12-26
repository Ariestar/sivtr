//! Shared on-disk cache helpers.
//!
//! These caches use a stamp-validated pattern: a payload is stored alongside
//! a source file's `(mtime, size)` fingerprint, and reads only pay the cost
//! of recomputation when the fingerprint no longer matches. The listing
//! cache ([`crate::agents::jsonl`]) applies it to session discovery so
//! listing is a stat sweep, and the BM25 index cache
//! ([`crate::search::index_cache`]) applies it to the search index keyed by
//! the corpus fingerprint. Parsed records themselves live in the unified
//! archive ([`crate::archive`]).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Cache root under the single home (`SIVTR_HOME` / `~/.sivtr/cache`).
/// Safe to delete; search rebuilds BM25 and the archive from native sources.
pub fn cache_dir() -> PathBuf {
    cache_dir_in(&crate::workspace::home_dir())
}

/// Cache root under an explicit home.
pub fn cache_dir_in(home: &Path) -> PathBuf {
    home.join("cache")
}

/// `(mtime secs, mtime nanos, size)` fingerprint of a file; `None` when the
/// file cannot be stamped (missing, unreadable, clock before epoch).
pub fn file_stamp(path: &Path) -> Option<(u64, u32, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let duration = meta
        .modified()
        .ok()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?;
    Some((duration.as_secs(), duration.subsec_nanos(), meta.len()))
}

/// Cache file for a BM25 index, keyed by the fingerprint of the record corpus
/// and the index format version. Putting the version in the file name means a
/// format bump never reads an old layout and stale files can be pruned.
pub fn index_cache_path(records_fingerprint: u64, version: u32) -> PathBuf {
    cache_dir().join(format!("bm25-v{version}-{:016x}.bin", records_fingerprint))
}

/// Deterministic fingerprint of a record corpus: the ordered sequence of
/// whole work refs. A record's presence, order, or identity change alters the
/// fingerprint; same-ref records with edited body content are represented as
/// new records by the query layer, so refs alone are a sound index key.
pub fn records_fingerprint(records: &[crate::record::WorkRef]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for reference in records {
        reference.hash(&mut hasher);
    }
    hasher.finish()
}

/// Cache file for a session listing, keyed by provider name, root directory,
/// and the listing format version.
pub fn listing_cache_path(provider: &str, root: &Path, version: u32) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    provider.hash(&mut hasher);
    root.hash(&mut hasher);
    cache_dir().join(format!("listing-v{version}-{:016x}.bin", hasher.finish()))
}

/// Best-effort atomic write (tmp + rename, same volume); callers ignore
/// failures because a stale cache only costs a re-parse on the next run.
/// Returns `true` on success, `false` on any failure so expensive-cache
/// callers can diagnose persistent I/O problems.
pub fn write_cache_atomic(target: &Path, bytes: &[u8]) -> bool {
    if std::fs::create_dir_all(cache_dir()).is_err() {
        return false;
    }
    let tmp = target.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        if std::fs::rename(&tmp, target).is_ok() {
            return true;
        }
        // rename failed; clean up the temp file.
        let _ = std::fs::remove_file(&tmp);
    }
    false
}

/// Remove cache files in `prefix` that were written by a different format
/// version, including pre-version names. Called after a successful write so a
/// version bump leaves no stale entries behind.
pub fn prune_cache_versions(prefix: &str, keep_version: u32) -> usize {
    let directory = cache_dir();
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return 0;
    };
    let keep = format!("{prefix}v{keep_version}-");
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(prefix) || name.starts_with(&keep) {
            continue;
        }
        let rest = &name[prefix.len()..];
        let versioned = rest
            .strip_prefix('v')
            .and_then(|rest| rest.split_once('-'))
            .is_some_and(|(version, _)| {
                !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit())
            });
        if (versioned || is_hex_cache_name(name, prefix))
            && std::fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

fn is_hex_cache_name(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(".bin"))
        .is_some_and(|middle| {
            middle.len() == 16
                && middle
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}

#[cfg(test)]
mod tests {
    use super::{index_cache_path, listing_cache_path};
    use std::path::Path;

    #[test]
    fn cache_paths_carry_the_format_version() {
        let listing = listing_cache_path("grok", Path::new("root"), 7);
        let name = listing.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("listing-v7-"), "{name}");
        assert!(name.ends_with(".bin"), "{name}");

        let index = index_cache_path(0x1234, 3);
        let name = index.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("bm25-v3-"), "{name}");
    }
}
