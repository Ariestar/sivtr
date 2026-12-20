//! Blocking object backend and the local-directory implementation.

use super::*;

/// Blocking object backend. Implementations must keep secrets out of errors.
#[derive(Debug, Clone)]
pub struct CloudObject {
    pub key: String,
    pub modified: Option<SystemTime>,
    pub size: u64,
}

pub trait CloudBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()>;
    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool>;
    /// Atomically write `bytes` only when the current value equals `expected`
    /// (`None` means the object must not exist yet). Returns `false` when the
    /// precondition failed.
    fn put_if_unchanged(&self, key: &str, expected: Option<&[u8]>, bytes: &[u8]) -> Result<bool>;
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>>;
    fn delete(&self, key: &str) -> Result<()>;
    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>>;
}

#[derive(Debug, Clone)]
pub struct LocalDirBackend {
    root: PathBuf,
}

impl LocalDirBackend {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn resolve(&self, key: &str) -> Result<PathBuf> {
        ensure!(
            !key.starts_with('/') && !key.starts_with('\\') && !key.contains('\\'),
            "invalid cloud object key"
        );
        let segments: Vec<&str> = key.split('/').collect();
        ensure!(
            !segments.is_empty()
                && segments
                    .iter()
                    .all(|segment| !segment.is_empty() && *segment != ".."),
            "invalid cloud object key"
        );
        Ok(self.root.join(segments.iter().collect::<PathBuf>()))
    }
}

pub(crate) fn unique_temp_path(path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .with_context(|| format!("cloud object {} has no file name", path.display()))?;
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).context("OS random source unavailable")?;
    let suffix: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut temporary = name.to_os_string();
    temporary.push(format!(".tmp-{suffix}"));
    Ok(path.with_file_name(temporary))
}

pub(crate) fn collect_cloud_objects(
    root: &Path,
    key_prefix: &str,
    relative: &Path,
    output: &mut Vec<CloudObject>,
) -> Result<()> {
    for entry in fs::read_dir(root)
        .with_context(|| format!("Failed to list cloud directory {}", root.display()))?
    {
        let entry = entry?;
        let file_type = entry
            .file_type()
            .with_context(|| format!("Failed to inspect cloud entry {}", entry.path().display()))?;
        let name = entry.file_name();
        let relative = relative.join(&name);
        if file_type.is_dir() {
            collect_cloud_objects(&entry.path(), key_prefix, &relative, output)?;
        } else if file_type.is_file() {
            if name == ".sivtr-put.lock" {
                continue;
            }
            let metadata = entry.metadata().with_context(|| {
                format!("Failed to read cloud entry {}", entry.path().display())
            })?;
            let relative_key = relative.to_string_lossy().replace('\\', "/");
            output.push(CloudObject {
                key: if key_prefix.is_empty() {
                    relative_key
                } else {
                    format!("{key_prefix}/{relative_key}")
                },
                modified: metadata.modified().ok(),
                size: metadata.len(),
            });
        }
    }
    Ok(())
}

impl CloudBackend for LocalDirBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        let path = self.resolve(key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create cloud directory {}", parent.display())
            })?;
        }
        let temporary = unique_temp_path(&path)?;
        fs::write(&temporary, bytes)
            .with_context(|| format!("Failed to write cloud object {}", path.display()))?;
        fs::rename(&temporary, &path)
            .with_context(|| format!("Failed to install cloud object {}", path.display()))?;
        Ok(())
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        let path = self.resolve(key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create cloud directory {}", parent.display())
            })?;
        }
        let temporary = unique_temp_path(&path)?;
        fs::write(&temporary, bytes)
            .with_context(|| format!("Failed to stage cloud object {}", path.display()))?;
        match fs::hard_link(&temporary, &path) {
            Ok(()) => {
                let _ = fs::remove_file(&temporary);
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&temporary);
                Ok(false)
            }
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                Err(error)
                    .with_context(|| format!("Failed to publish cloud object {}", path.display()))
            }
        }
    }

    fn put_if_unchanged(&self, key: &str, expected: Option<&[u8]>, bytes: &[u8]) -> Result<bool> {
        use fs2::FileExt;
        fs::create_dir_all(&self.root)
            .with_context(|| format!("Failed to create cloud directory {}", self.root.display()))?;
        let lock_path = self.root.join(".sivtr-put.lock");
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .with_context(|| format!("Failed to open cloud lock {}", lock_path.display()))?;
        lock.lock_exclusive()
            .with_context(|| format!("Failed to lock cloud directory {}", self.root.display()))?;
        let current = self.get(key)?;
        if current.as_deref() != expected {
            return Ok(false);
        }
        self.put(key, bytes)?;
        Ok(true)
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let path = self.resolve(key)?;
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .with_context(|| format!("Failed to read cloud object {}", path.display()))?;
        Ok(Some(bytes))
    }

    fn delete(&self, key: &str) -> Result<()> {
        let path = self.resolve(key)?;
        if path.exists() {
            fs::remove_file(&path)
                .with_context(|| format!("Failed to delete cloud object {}", path.display()))?;
        }
        Ok(())
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        let prefix = prefix.trim_matches('/');
        let root = if prefix.is_empty() {
            self.root.clone()
        } else {
            self.resolve(prefix)?
        };
        if !root.is_dir() {
            return Ok(Vec::new());
        }
        let mut objects = Vec::new();
        collect_cloud_objects(&root, prefix, Path::new(""), &mut objects)?;
        Ok(objects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_backend_compare_and_swap_detects_changed_value() {
        let directory = tempfile::tempdir().expect("tempdir");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        assert!(backend
            .put_if_unchanged("catalog", None, b"v1")
            .expect("initial create"));
        assert!(!backend
            .put_if_unchanged("catalog", None, b"v2")
            .expect("duplicate create rejected"));
        assert!(backend
            .put_if_unchanged("catalog", Some(b"v1"), b"v2")
            .expect("matching update"));
        assert!(!backend
            .put_if_unchanged("catalog", Some(b"v1"), b"v3")
            .expect("stale update rejected"));
        assert_eq!(backend.get("catalog").expect("read"), Some(b"v2".to_vec()));
    }
}
