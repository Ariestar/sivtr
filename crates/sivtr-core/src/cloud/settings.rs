//! Cloud sync settings on disk.

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudSettings {
    pub remote: String,
    pub key_file: PathBuf,
    #[serde(default)]
    pub credential_profile: Option<String>,
    #[serde(default)]
    pub s3_region: Option<String>,
    #[serde(default)]
    pub s3_endpoint: Option<String>,
    /// Cloud write format. Existing settings default to gzip (1) and must be
    /// opted into zstd (2) after every device sharing the remote upgrades.
    #[serde(default = "legacy_format")]
    pub format_version: u64,
}

fn legacy_format() -> u64 {
    1
}

pub const CURRENT_FORMAT_VERSION: u64 = 2;

pub fn ensure_write_format(settings: &CloudSettings) -> Result<()> {
    ensure!(
        settings.format_version >= CURRENT_FORMAT_VERSION,
        "cloud format {} cannot write zstd; upgrade every device sharing this remote, then run `sivtr sync upgrade --yes`",
        settings.format_version
    );
    Ok(())
}

pub fn upgrade_format() -> Result<CloudSettings> {
    let mut settings = load_settings()?.context("cloud sync is not configured")?;
    settings.format_version = CURRENT_FORMAT_VERSION;
    save_settings(&settings)?;
    Ok(settings)
}

pub fn settings_path() -> PathBuf {
    workspace::home_dir().join("cloud.toml")
}

pub fn load_settings() -> Result<Option<CloudSettings>> {
    let path = settings_path();
    if !path.exists() {
        return Ok(None);
    }
    let contents = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read cloud settings {}", path.display()))?;
    let settings: CloudSettings = toml::from_str(&contents)
        .with_context(|| format!("Failed to parse cloud settings {}", path.display()))?;
    Ok(Some(settings))
}

pub fn save_settings(settings: &CloudSettings) -> Result<()> {
    let path = settings_path();
    let contents =
        toml::to_string_pretty(settings).context("Failed to serialize cloud settings")?;
    fs::write(&path, contents)
        .with_context(|| format!("Failed to write cloud settings {}", path.display()))
}

/// Stable device label used by the cloud catalog and share grants. The label
/// is derived from the host name so two devices do not need a separate
/// enrollment step; peer keys remain the actual identity.
pub fn device_id() -> Result<String> {
    let name = std::env::var("SIVTR_DEVICE_NAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "sivtr-device".to_string());
    let normalized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let normalized = normalized.trim_matches('-');
    ensure!(!normalized.is_empty(), "device name is empty");
    Ok(normalized.to_string())
}

#[cfg(test)]
mod tests {
    use super::{ensure_write_format, CloudSettings, CURRENT_FORMAT_VERSION};

    #[test]
    fn existing_settings_need_an_explicit_format_upgrade() {
        let settings: CloudSettings =
            toml::from_str("remote = \"file:///tmp/library\"\nkey_file = \"/tmp/cloud.key\"\n")
                .expect("parse legacy settings");
        assert_eq!(settings.format_version, 1);
        assert!(ensure_write_format(&settings).is_err());

        let mut upgraded = settings;
        upgraded.format_version = CURRENT_FORMAT_VERSION;
        assert!(ensure_write_format(&upgraded).is_ok());
    }
}
