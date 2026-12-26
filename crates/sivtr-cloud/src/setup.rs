//! Shared cloud setup orchestration for the CLI and daemon.
//!
//! Core owns crypto, settings types and sync/share algorithms; this module is
//! the one place that validates a remote, probes it, creates/imports the
//! library key, registers the device public key and atomically persists
//! `cloud.toml`. The desktop never writes these files directly.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;
use sivtr_core::cloud::{self, BackendProbe, CloudSettings};
use sivtr_core::workspace::home_dir;

use crate::backend::backend_for_settings;
use crate::settings::settings_for_init;

#[derive(Debug, Clone, Serialize)]
pub struct CloudSetupStatus {
    pub configured: bool,
    pub remote: Option<String>,
    pub key_file: String,
    pub key_configured: bool,
    pub key_fingerprint: Option<String>,
    pub credential_profile: Option<String>,
    pub s3_region: Option<String>,
    pub s3_endpoint: Option<String>,
    pub include_attachments: bool,
    pub device_id: String,
    pub config_path: String,
}

#[derive(Debug, Clone)]
pub struct CloudSetupInput {
    pub remote: String,
    pub key_file: Option<PathBuf>,
    pub credential_profile: Option<String>,
    pub s3_region: Option<String>,
    pub s3_endpoint: Option<String>,
    pub include_attachments: bool,
    pub generate_key_if_missing: bool,
}

pub fn default_key_file() -> PathBuf {
    home_dir().join("cloud.key")
}

fn key_file_for(settings: Option<&CloudSettings>) -> PathBuf {
    settings
        .map(|settings| settings.key_file.clone())
        .unwrap_or_else(default_key_file)
}

fn key_fingerprint_for(path: &Path) -> Result<Option<String>> {
    if !path.is_file() {
        return Ok(None);
    }
    let key = cloud::load_library_key(path)?;
    Ok(Some(cloud::key_fingerprint(&key)))
}

pub fn status() -> Result<CloudSetupStatus> {
    let settings = cloud::load_settings()?;
    let key_file = key_file_for(settings.as_ref());
    let key_fingerprint = key_fingerprint_for(&key_file)?;
    Ok(CloudSetupStatus {
        configured: settings.is_some(),
        remote: settings.as_ref().map(|settings| settings.remote.clone()),
        key_file: key_file.display().to_string(),
        key_configured: key_fingerprint.is_some(),
        key_fingerprint,
        credential_profile: settings
            .as_ref()
            .and_then(|settings| settings.credential_profile.clone()),
        s3_region: settings
            .as_ref()
            .and_then(|settings| settings.s3_region.clone()),
        s3_endpoint: settings
            .as_ref()
            .and_then(|settings| settings.s3_endpoint.clone()),
        include_attachments: settings
            .as_ref()
            .map_or(cloud::DEFAULT_INCLUDE_ATTACHMENTS, |settings| {
                settings.include_attachments
            }),
        device_id: cloud::device_id()?,
        config_path: cloud::settings_path().display().to_string(),
    })
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn settings_from_input(input: &CloudSetupInput) -> Result<CloudSettings> {
    let remote = input.remote.trim();
    ensure_remote(remote)?;
    let existing = cloud::load_settings()?;
    let key_file = input
        .key_file
        .clone()
        .or_else(|| existing.map(|settings| settings.key_file));
    settings_for_init(
        remote,
        key_file,
        clean_opt(input.credential_profile.clone()),
        clean_opt(input.s3_region.clone()),
        clean_opt(input.s3_endpoint.clone()),
        input.include_attachments,
    )
}

fn ensure_remote(remote: &str) -> Result<()> {
    if remote.is_empty() {
        bail!("remote is required (file://path or s3://bucket/prefix)");
    }
    Ok(())
}

fn ensure_device_registered(backend: &dyn cloud::CloudBackend) -> Result<()> {
    let recipient_path = home_dir().join("recipient.key");
    let recipient_secret = if recipient_path.exists() {
        cloud::load_recipient_key(&recipient_path)?
    } else {
        cloud::create_recipient_key(&recipient_path)?
    };
    cloud::register_public_key(
        backend,
        &cloud::device_id()?,
        &cloud::recipient_public_key(&recipient_secret),
    )
}

/// Validate inputs, probe the remote, ensure the library key exists and save
/// the settings atomically. Existing settings are updated in place.
pub fn apply(input: &CloudSetupInput) -> Result<CloudSetupStatus> {
    let settings = settings_from_input(input)?;
    let backend = backend_for_settings(&settings)?;
    cloud::probe_backend(backend.as_ref()).context("cloud target validation failed")?;
    if !settings.key_file.is_file() {
        if input.generate_key_if_missing {
            cloud::create_library_key(&settings.key_file)?;
        } else {
            bail!(
                "library key is missing at {}; generate or import one first",
                settings.key_file.display()
            );
        }
    } else {
        cloud::load_library_key(&settings.key_file)?;
    }
    ensure_device_registered(backend.as_ref())?;
    cloud::save_settings(&settings)?;
    status()
}

pub fn test_connection(input: &CloudSetupInput) -> Result<BackendProbe> {
    let settings = settings_from_input(input)?;
    let backend = backend_for_settings(&settings)?;
    cloud::probe_backend(backend.as_ref()).context("cloud target validation failed")
}

pub fn generate_library_key() -> Result<CloudSetupStatus> {
    let settings = cloud::load_settings()?;
    let key_file = key_file_for(settings.as_ref());
    if key_file.exists() {
        bail!(
            "library key already exists at {}; export or remove it explicitly before generating a new one",
            key_file.display()
        );
    }
    cloud::create_library_key(&key_file)?;
    status()
}

pub fn import_library_key(source: &Path) -> Result<CloudSetupStatus> {
    if !source.is_file() {
        bail!("library key file {} does not exist", source.display());
    }
    let settings = cloud::load_settings()?;
    let destination = key_file_for(settings.as_ref());
    if destination.exists() {
        bail!(
            "library key already exists at {}; export or remove it explicitly before importing",
            destination.display()
        );
    }
    cloud::import_library_key(source, &destination)?;
    status()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize_remote;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn setup_apply_generates_key_and_updates_existing_remote() {
        let _guard = ENV_LOCK.lock().expect("env lock");
        let home = tempfile::tempdir().expect("temp home");
        let remote_a = tempfile::tempdir().expect("remote a");
        let remote_b = tempfile::tempdir().expect("remote b");
        let previous_home = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", home.path());
        let input = |remote: String| CloudSetupInput {
            remote,
            key_file: None,
            credential_profile: None,
            s3_region: None,
            s3_endpoint: None,
            include_attachments: true,
            generate_key_if_missing: true,
        };
        let first =
            apply(&input(format!("file://{}", remote_a.path().display()))).expect("initial setup");
        assert!(first.configured);
        assert!(first.key_configured);
        assert!(first.key_fingerprint.is_some());
        assert!(home.path().join("cloud.key").is_file());
        assert!(home.path().join("cloud.toml").is_file());
        let second = apply(&input(format!("file://{}", remote_b.path().display())))
            .expect("update existing setup");
        let expected_remote = normalize_remote(&format!("file://{}", remote_b.path().display()))
            .expect("normalize expected remote");
        assert_eq!(second.remote, Some(expected_remote));
        assert_eq!(second.key_fingerprint, first.key_fingerprint);
        assert!(
            generate_library_key().is_err(),
            "existing key is never overwritten"
        );
        match previous_home {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }
}
