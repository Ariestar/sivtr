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
    /// Include image/attachment payloads in the encrypted cloud copy.
    #[serde(default = "default_include_attachments")]
    pub include_attachments: bool,
}

/// Attachments are on unless the settings file opts out.
fn default_include_attachments() -> bool {
    true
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
    use super::CloudSettings;

    #[test]
    fn settings_parse_remote_and_key_file() {
        let settings: CloudSettings =
            toml::from_str("remote = \"file:///tmp/library\"\nkey_file = \"/tmp/cloud.key\"\n")
                .expect("parse settings");
        assert_eq!(settings.remote, "file:///tmp/library");
        assert_eq!(settings.key_file, std::path::Path::new("/tmp/cloud.key"));
        assert!(settings.include_attachments);
    }
}
