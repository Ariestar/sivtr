//! Build the persisted cloud settings from CLI/web init arguments.

use std::path::PathBuf;

use anyhow::Result;
use sivtr_core::cloud::CloudSettings;
use sivtr_core::workspace::home_dir;

use crate::backend::normalize_remote;

/// Resolve `sync init` inputs into settings: normalize the remote and default
/// the library key under the sivtr home.
pub fn settings_for_init(
    remote: &str,
    key_file: Option<PathBuf>,
    credential_profile: Option<String>,
    s3_region: Option<String>,
    s3_endpoint: Option<String>,
) -> Result<CloudSettings> {
    Ok(CloudSettings {
        remote: normalize_remote(remote)?,
        key_file: key_file.unwrap_or_else(|| home_dir().join("cloud.key")),
        credential_profile,
        s3_region,
        s3_endpoint,
        format_version: sivtr_core::cloud::CURRENT_FORMAT_VERSION,
    })
}
