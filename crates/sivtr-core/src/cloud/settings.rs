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
