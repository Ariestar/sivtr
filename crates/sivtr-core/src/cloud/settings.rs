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
    #[serde(default = "crate::cloud::default_include_attachments")]
    pub include_attachments: bool,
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
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    let mut suffix = [0_u8; 4];
    let _ = getrandom::fill(&mut suffix);
    let temporary = path.with_extension(format!(
        "toml.tmp-{}-{}",
        std::process::id(),
        u32::from_le_bytes(suffix)
    ));
    fs::write(&temporary, contents)
        .with_context(|| format!("Failed to write {}", temporary.display()))?;
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(error).with_context(|| format!("Failed to install {}", path.display()));
    }
    Ok(())
}

/// Stable per-install device id used by the cloud catalog and share grants.
/// `SIVTR_DEVICE_ID` overrides it for tests or explicit device naming.
pub fn device_id() -> Result<String> {
    if let Some(raw) = std::env::var("SIVTR_DEVICE_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return normalize_device_id(&raw);
    }
    let path = workspace::home_dir().join("device-id");
    if let Ok(text) = fs::read_to_string(&path) {
        let existing = text.trim();
        if !existing.is_empty() {
            return normalize_device_id(existing);
        }
    }
    let generated = uuid::Uuid::new_v4().to_string();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&path) {
        Ok(mut file) => {
            file.write_all(generated.as_bytes())
                .with_context(|| format!("Failed to write {}", path.display()))?;
            file.write_all(b"\n")
                .with_context(|| format!("Failed to write {}", path.display()))?;
            file.sync_all()
                .with_context(|| format!("Failed to sync {}", path.display()))?;
            Ok(generated)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            for attempt in 0..20 {
                let text = fs::read_to_string(&path)
                    .with_context(|| format!("Failed to read {}", path.display()))?;
                if !text.trim().is_empty() {
                    return normalize_device_id(text.trim());
                }
                if attempt < 19 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            anyhow::bail!(
                "device id file {} was created empty and could not be read",
                path.display()
            )
        }
        Err(error) => Err(error).with_context(|| format!("Failed to create {}", path.display())),
    }
}

fn normalize_device_id(raw: &str) -> Result<String> {
    let normalized: String = raw
        .trim()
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
    ensure!(!normalized.is_empty(), "device id is empty");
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
