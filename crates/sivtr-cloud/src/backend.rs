//! Cloud backend construction: local directories and S3-compatible stores.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, ensure, Context, Result};
use object_store::{
    aws::{AmazonS3Builder, AmazonS3ConfigKey},
    path::Path as ObjectPath,
    ObjectStore, ObjectStoreExt, PutMode, PutOptions, UpdateVersion,
};
use sivtr_core::cloud::{CloudBackend, CloudObject, CloudSettings, LocalDirBackend};

use crate::credentials::load_credentials;

/// Resolve a `file://` remote to an absolute platform path. Other schemes are
/// returned unchanged for the backend factory.
pub fn normalize_remote(remote: &str) -> Result<String> {
    if let Some(path) = remote.strip_prefix("file://") {
        let path = PathBuf::from(path);
        let absolute = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .context("Failed to resolve current directory")?
                .join(path)
        };
        return Ok(format!(
            "file://{}",
            absolute.to_string_lossy().replace('\\', "/")
        ));
    }
    Ok(remote.to_string())
}

pub fn backend_for_settings(settings: &CloudSettings) -> Result<Box<dyn CloudBackend>> {
    backend_for_remote(
        &settings.remote,
        settings.credential_profile.as_deref(),
        settings.s3_region.as_deref(),
        settings.s3_endpoint.as_deref(),
    )
}

pub fn backend_for_remote(
    remote: &str,
    credential_profile: Option<&str>,
    region_override: Option<&str>,
    endpoint_override: Option<&str>,
) -> Result<Box<dyn CloudBackend>> {
    if let Some(path) = remote.strip_prefix("file://") {
        ensure!(!path.is_empty(), "file:// remote requires a path");
        return Ok(Box::new(LocalDirBackend::new(PathBuf::from(path))));
    }
    if let Some(rest) = remote.strip_prefix("s3://") {
        let (bucket, prefix) = match rest.split_once('/') {
            Some((bucket, prefix)) => (bucket, prefix),
            None => (rest, ""),
        };
        ensure!(!bucket.is_empty(), "s3:// remote requires a bucket");
        let region = region_override
            .map(str::to_string)
            .or_else(|| std::env::var("SIVTR_S3_REGION").ok())
            .or_else(|| std::env::var("AWS_REGION").ok())
            .unwrap_or_else(|| "auto".to_string());
        let mut builder = if credential_profile.is_some() {
            AmazonS3Builder::new()
        } else {
            AmazonS3Builder::from_env()
        }
        .with_bucket_name(bucket)
        .with_region(region);
        if let Some(profile) = credential_profile {
            let credentials = load_credentials(profile)?.with_context(|| {
                format!("credential profile `{profile}` is not configured; run `sivtr sync credentials set`")
            })?;
            builder = builder
                .with_access_key_id(credentials.access_key_id)
                .with_secret_access_key(credentials.secret_access_key);
            if let Some(token) = credentials.session_token {
                builder = builder.with_token(token);
            }
        }
        if let Some(endpoint) = endpoint_override
            .map(str::to_string)
            .or_else(|| std::env::var("SIVTR_S3_ENDPOINT").ok())
            .or_else(|| std::env::var("AWS_ENDPOINT_URL").ok())
        {
            builder = builder
                .with_config(AmazonS3ConfigKey::S3Endpoint, endpoint)
                .with_allow_http(true);
        }
        let store = builder
            .build()
            .context("Failed to configure S3-compatible cloud backend")?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("Failed to create the S3 runtime")?;
        return Ok(Box::new(S3Backend {
            store,
            prefix: prefix.trim_matches('/').to_string(),
            runtime,
        }));
    }
    bail!("unsupported cloud remote `{remote}`; use file:// or s3://");
}

struct S3Backend {
    store: object_store::aws::AmazonS3,
    prefix: String,
    runtime: tokio::runtime::Runtime,
}

impl S3Backend {
    fn path(&self, key: &str) -> ObjectPath {
        if self.prefix.is_empty() {
            ObjectPath::from(key)
        } else {
            ObjectPath::from(format!("{}/{}", self.prefix, key))
        }
    }

    fn put_with_retry(&self, key: &str, bytes: &[u8], mode: PutMode) -> Result<bool> {
        const ATTEMPTS: usize = 3;
        self.runtime.block_on(async {
            let path = self.path(key);
            let mut prior_error = None;
            // R2 can accept a PUT and still drop the connection before the response.
            for attempt in 0..ATTEMPTS {
                let options = PutOptions {
                    mode: mode.clone(),
                    ..Default::default()
                };
                match self
                    .store
                    .put_opts(&path, bytes.to_vec().into(), options)
                    .await
                {
                    Ok(_) => return Ok(true),
                    Err(object_store::Error::AlreadyExists { .. }) => {
                        // A later create may find the object written by an
                        // earlier attempt that lost its response.
                        return prior_error.map_or(Ok(false), Err);
                    }
                    Err(error) if attempt + 1 == ATTEMPTS => return Err(error.into()),
                    Err(error) => {
                        prior_error = Some(error.into());
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            }
            unreachable!("retry loop returns on every path")
        })
    }

    fn modified_time(meta: &object_store::ObjectMeta) -> Option<SystemTime> {
        let millis = meta.last_modified.timestamp_millis();
        u64::try_from(millis)
            .ok()
            .map(|millis| UNIX_EPOCH + Duration::from_millis(millis))
    }
}

impl CloudBackend for S3Backend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        self.put_with_retry(key, bytes, PutMode::Overwrite)
            .map(|_| ())
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        self.put_with_retry(key, bytes, PutMode::Create)
    }

    fn put_if_unchanged(&self, key: &str, expected: Option<&[u8]>, bytes: &[u8]) -> Result<bool> {
        let Some(expected) = expected else {
            return self.put_with_retry(key, bytes, PutMode::Create);
        };
        self.runtime.block_on(async {
            let path = self.path(key);
            let current = match self.store.get(&path).await {
                Ok(result) => Some(result.bytes().await?.to_vec()),
                Err(object_store::Error::NotFound { .. }) => None,
                Err(error) => return Err(error.into()),
            };
            if current.as_deref() != Some(expected) {
                return Ok(false);
            }
            let meta = match self.store.head(&path).await {
                Ok(meta) => meta,
                Err(object_store::Error::NotFound { .. }) => return Ok(false),
                Err(error) => return Err(error.into()),
            };
            let mode = PutMode::Update(UpdateVersion {
                e_tag: meta.e_tag,
                version: meta.version,
            });
            const ATTEMPTS: usize = 3;
            for attempt in 0..ATTEMPTS {
                let options = PutOptions {
                    mode: mode.clone(),
                    ..Default::default()
                };
                match self
                    .store
                    .put_opts(&path, bytes.to_vec().into(), options)
                    .await
                {
                    Ok(_) => return Ok(true),
                    Err(object_store::Error::Precondition { .. })
                    | Err(object_store::Error::NotFound { .. }) => return Ok(false),
                    Err(error) if attempt + 1 == ATTEMPTS => return Err(error.into()),
                    Err(_) => {
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            }
            unreachable!("retry loop returns on every path")
        })
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.runtime.block_on(async {
            match self.store.get(&self.path(key)).await {
                Ok(result) => {
                    let bytes: bytes::Bytes = result.bytes().await?;
                    Ok(Some(bytes.to_vec()))
                }
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(error) => Err(anyhow::Error::from(error)),
            }
        })
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.runtime.block_on(async {
            self.store
                .delete(&self.path(key))
                .await
                .map_err(anyhow::Error::from)
        })
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        let prefix = prefix.trim_matches('/');
        self.runtime.block_on(async {
            use futures_util::TryStreamExt;
            let location = if prefix.is_empty() {
                if self.prefix.is_empty() {
                    None
                } else {
                    // Keep an empty-prefix listing inside the configured
                    // remote prefix; a bucket-rooted list would report
                    // unrelated objects and require bucket-wide permissions.
                    Some(ObjectPath::from(self.prefix.clone()))
                }
            } else {
                Some(self.path(prefix))
            };
            let metas: Vec<object_store::ObjectMeta> = self
                .store
                .list(location.as_ref())
                .try_collect()
                .await
                .map_err(anyhow::Error::from)?;
            Ok(metas
                .into_iter()
                .map(|meta| {
                    let full = meta.location.to_string();
                    let key = if self.prefix.is_empty() {
                        full
                    } else {
                        full.strip_prefix(&format!("{}/", self.prefix))
                            .unwrap_or(&full)
                            .to_string()
                    };
                    CloudObject {
                        key,
                        modified: Self::modified_time(&meta),
                        size: meta.size,
                    }
                })
                .collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::backend_for_remote;

    #[test]
    fn rejects_unknown_backend() {
        assert!(backend_for_remote("gs://bucket", None, None, None).is_err());
    }

    #[test]
    fn local_backend_requires_a_path() {
        assert!(backend_for_remote("file://", None, None, None).is_err());
    }

    #[test]
    fn local_backend_roundtrips_and_lists() {
        let directory = tempfile::tempdir().expect("create temporary directory");
        let remote = format!("file://{}", directory.path().display());
        let backend = backend_for_remote(&remote, None, None, None).expect("open local backend");
        backend.put("objects/a", b"one").expect("put a");
        assert!(backend.put_if_absent("objects/b", b"two").expect("put b"));
        assert!(!backend
            .put_if_absent("objects/b", b"three")
            .expect("reject duplicate b"));
        assert_eq!(
            backend.get("objects/a").expect("get a"),
            Some(b"one".to_vec())
        );

        let mut keys: Vec<String> = backend
            .list("objects")
            .expect("list objects")
            .into_iter()
            .map(|object| object.key)
            .collect();
        keys.sort();
        assert_eq!(keys, vec!["objects/a", "objects/b"]);

        backend.delete("objects/a").expect("delete a");
        assert!(backend.get("objects/a").expect("get deleted a").is_none());
    }
}
