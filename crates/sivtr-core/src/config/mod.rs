use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Top-level configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SivtrConfig {
    /// Editor settings.
    pub editor: EditorConfig,
    /// Unified archive sync settings.
    pub sync: SyncConfig,
    /// Global hotkey settings.
    pub hotkey: HotkeyConfig,
    /// TUI theme settings.
    pub theme: ThemeConfig,
    /// MCP stdio server settings.
    pub mcp: McpConfig,
    /// OpenAI-compatible embedding service for semantic search.
    pub embedding: EmbeddingConfig,
    /// Terminal capture proxy settings.
    pub pty_proxy: PtyProxyConfig,
    /// Sharing defaults.
    pub share: ShareConfig,
    /// Background provider capture.
    pub capture: CaptureConfig,
    /// Scheduled local retention.
    pub retention: RetentionConfig,
}

/// Editor configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorConfig {
    /// Editor command. If empty, auto-detect from PATH.
    /// Examples: "hx", "nvim", "vim", "code --wait"
    pub command: String,
}

/// Unified archive sync settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncConfig {
    /// How stale the archive may be (seconds since the last sync pass)
    /// before a query triggers an incremental re-sync. `0` re-lists on
    /// every query; raise it to trade freshness for latency.
    pub max_age_secs: u64,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self { max_age_secs: 15 }
    }
}

/// Global hotkey configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    /// Hotkey chord used by `sivtr hotkey start`.
    pub chord: String,
}

/// TUI color scheme preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Detect light/dark and truecolor support from the terminal environment.
    #[default]
    Auto,
    /// Always use the dark palette.
    Dark,
    /// Always use the light palette.
    Light,
}

/// TUI theme configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeConfig {
    /// Color scheme: `"auto"` (default), `"dark"`, or `"light"`.
    pub mode: ThemeMode,
}

/// MCP stdio server settings (shared by every agent host registration —
/// hosts all run plain `sivtr mcp serve`, behavior is configured here once).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    /// Seconds of no tool calls after which the stdio MCP server exits.
    /// Default 60 (idle exit on); set 0 to keep the server alive until the
    /// host closes stdin. Hosts respawn the server on the next tool use, so
    /// an idle server never lingers.
    pub idle_exit_secs: u64,
}

/// Semantic-search embedding service. An empty endpoint deliberately disables
/// semantic modes; callers must configure a concrete local or remote service.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingConfig {
    /// Full OpenAI-compatible `/embeddings` endpoint.
    pub endpoint: String,
    /// Model name sent in each request.
    pub model: String,
    /// Environment variable containing the bearer token; set empty for a
    /// local endpoint that does not require authentication.
    pub api_key_env: String,
    /// Maximum inputs per request.
    pub batch_size: usize,
}

/// Sharing defaults.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShareConfig {
    /// Default TUI hosted-link lifetime: `2h`, `1d`, `3d`, `7d`, or `30d`.
    pub expires: String,
}

impl Default for ShareConfig {
    fn default() -> Self {
        Self {
            expires: "7d".to_string(),
        }
    }
}

/// Background provider capture.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CaptureConfig {
    /// Scan provider stores continuously while the daemon runs.
    pub enabled: bool,
    /// Seconds between capture passes; values below 5 are raised to 5.
    pub interval_secs: u64,
    /// Push changed sessions to the configured cloud remote after each pass.
    pub cloud_push: bool,
    /// Pull remote sessions that are not offloaded after each push.
    pub cloud_pull: bool,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: 60,
            cloud_push: true,
            cloud_pull: true,
        }
    }
}

/// Scheduled local retention.
///
/// When enabled, the daemon applies `session prune --days <days> --apply`
/// after each background capture pass. Only local archive rows are removed;
/// native sources and cloud copies stay.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RetentionConfig {
    /// Apply retention during background capture.
    pub enabled: bool,
    /// Remove sessions inactive for at least this many days.
    pub days: u64,
    /// Keep starred sessions.
    pub keep_starred: bool,
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            days: 30,
            keep_starred: true,
        }
    }
}

/// Terminal capture settings.
///
/// Installing shell integration with `init` or `setup` enables capture by
/// default. An explicit `enabled = false` keeps it off across hook upgrades.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PtyProxyConfig {
    /// Whether the shell runs inside the capture proxy.
    pub enabled: bool,
}

impl Default for PtyProxyConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

// --- Defaults ---

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            chord: "alt+y".to_string(),
        }
    }
}

impl Default for McpConfig {
    fn default() -> Self {
        Self { idle_exit_secs: 60 }
    }
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            model: "text-embedding-3-small".to_string(),
            api_key_env: "OPENAI_API_KEY".to_string(),
            batch_size: 64,
        }
    }
}

// --- Loading / Saving ---

impl SivtrConfig {
    /// Load config from the default config file.
    /// If the file doesn't exist, return defaults.
    pub fn load() -> Result<Self> {
        let path = Self::config_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read config file: {}", path.display()))?;
        let config: SivtrConfig = toml::from_str(&content)
            .with_context(|| format!("Failed to parse config file: {}", path.display()))?;
        Ok(config)
    }

    /// Save config to the default config file.
    pub fn save(&self) -> Result<()> {
        let path = Self::config_path()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self).context("Failed to serialize config")?;
        std::fs::write(&path, content)
            .with_context(|| format!("Failed to write config file: {}", path.display()))?;
        Ok(())
    }

    /// Generate the default config file if it doesn't exist.
    /// Returns the path to the config file.
    pub fn init_default() -> Result<PathBuf> {
        let path = Self::config_path()?;
        if !path.exists() {
            let config = Self::default();
            config.save()?;
        }
        Ok(path)
    }

    /// Config file under the single home (`SIVTR_HOME` / `~/.sivtr`).
    pub fn config_path() -> Result<PathBuf> {
        Ok(crate::workspace::home_dir().join("config.toml"))
    }
}

/// Serialize a SivtrConfig to a pretty TOML string.
pub fn to_toml_string(config: &SivtrConfig) -> Result<String> {
    toml::to_string_pretty(config).context("Failed to serialize config to TOML")
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfigText {
    pub text: String,
    pub exists: bool,
}

/// Read the config file as text for `config show` and the web editor.
pub fn read_text() -> Result<ConfigText> {
    let path = SivtrConfig::config_path()?;
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(ConfigText { text, exists: true }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(ConfigText {
            text: String::new(),
            exists: false,
        }),
        Err(error) => Err(error).with_context(|| format!("Failed to read {}", path.display())),
    }
}

/// Create the config file only when it does not exist. Returns `false` when a
/// file is already present.
pub fn create_text(text: &str) -> Result<bool> {
    use std::io::Write;

    let path = SivtrConfig::config_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            file.write_all(text.as_bytes())
                .with_context(|| format!("Failed to write {}", path.display()))?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error).with_context(|| format!("Failed to create {}", path.display())),
    }
}

/// Replace the config file with `text` using a temporary file.
pub fn write_text(text: &str) -> Result<()> {
    let path = SivtrConfig::config_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    let temporary = path.with_extension("toml.web.tmp");
    std::fs::write(&temporary, text)
        .with_context(|| format!("Failed to write {}", temporary.display()))?;
    std::fs::rename(&temporary, &path)
        .with_context(|| format!("Failed to replace {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_hotkey_config() {
        let config = SivtrConfig {
            hotkey: HotkeyConfig {
                chord: "alt+y".to_string(),
            },
            ..SivtrConfig::default()
        };

        let toml = to_toml_string(&config).expect("serialize hotkey config");

        assert!(toml.contains("[hotkey]"));
        assert!(toml.contains("chord = \"alt+y\""));
    }

    #[test]
    fn serializes_sync_config() {
        let config = SivtrConfig {
            sync: SyncConfig { max_age_secs: 120 },
            ..SivtrConfig::default()
        };

        let toml = to_toml_string(&config).expect("serialize sync config");

        assert!(toml.contains("[sync]"));
        assert!(toml.contains("max_age_secs = 120"));
        assert_eq!(SivtrConfig::default().sync.max_age_secs, 15);
    }

    #[test]
    fn retention_defaults_off_and_serializes() {
        let config = SivtrConfig::default();
        assert!(!config.retention.enabled);
        assert_eq!(config.retention.days, 30);
        assert!(config.retention.keep_starred);
        let toml = to_toml_string(&config).expect("serialize retention config");
        assert!(toml.contains("[retention]"));
        assert!(toml.contains("days = 30"));
        let parsed: SivtrConfig =
            toml::from_str("[retention]\nenabled = true\ndays = 7\n").expect("parse retention");
        assert!(parsed.retention.enabled);
        assert_eq!(parsed.retention.days, 7);
        assert!(parsed.retention.keep_starred);
    }

    #[test]
    fn serializes_embedding_config_without_inventing_an_endpoint() {
        let config = SivtrConfig {
            embedding: EmbeddingConfig {
                endpoint: "http://127.0.0.1:9000/v1/embeddings".to_string(),
                api_key_env: String::new(),
                ..EmbeddingConfig::default()
            },
            ..SivtrConfig::default()
        };
        let toml = to_toml_string(&config).expect("serialize embedding config");
        assert!(toml.contains("[embedding]"));
        assert!(toml.contains("127.0.0.1:9000"));
        assert!(SivtrConfig::default().embedding.endpoint.is_empty());
    }

    #[test]
    fn terminal_capture_defaults_on_and_preserves_explicit_opt_out() {
        let default = to_toml_string(&SivtrConfig::default()).expect("serialize");
        assert!(default.contains("[pty_proxy]"));
        assert!(default.contains("enabled = true"));
        assert!(SivtrConfig::default().pty_proxy.enabled);
        // Existing configurations without this section use the new capture
        // implementation as soon as their shell hook is upgraded.
        for legacy in ["", "[editor]\ncommand = 'vim'\n", "[pty_proxy]\n"] {
            assert!(
                toml::from_str::<SivtrConfig>(legacy)
                    .unwrap()
                    .pty_proxy
                    .enabled
            );
        }

        let off = SivtrConfig {
            pty_proxy: PtyProxyConfig { enabled: false },
            ..SivtrConfig::default()
        };
        let toml = to_toml_string(&off).expect("serialize");
        assert!(
            !toml::from_str::<SivtrConfig>(&toml)
                .expect("parse")
                .pty_proxy
                .enabled
        );

        // A typo must fail loudly instead of silently leaving capture off.
        assert!(toml::from_str::<SivtrConfig>("[pty_proxy]\nenabld = true\n").is_err());
    }

    #[test]
    fn serializes_mcp_idle_exit_config() {
        let config = SivtrConfig {
            mcp: McpConfig { idle_exit_secs: 60 },
            ..SivtrConfig::default()
        };

        let toml = to_toml_string(&config).expect("serialize MCP config");

        assert!(toml.contains("[mcp]"));
        assert!(toml.contains("idle_exit_secs = 60"));
        assert_eq!(SivtrConfig::default().mcp.idle_exit_secs, 60);
    }

    #[test]
    fn theme_config_round_trips_and_rejects_typos() {
        let config = SivtrConfig {
            theme: ThemeConfig {
                mode: ThemeMode::Light,
            },
            ..SivtrConfig::default()
        };

        let toml = to_toml_string(&config).expect("serialize theme config");
        assert!(toml.contains("[theme]"));
        assert!(toml.contains("mode = \"light\""));

        // A typo such as `mode = "ligth"` must fail loudly instead of silently
        // falling back to auto (which made the setting look ignored).
        assert!(toml::from_str::<SivtrConfig>("[theme]\nmode = \"ligth\"\n").is_err());
        assert!(toml::from_str::<SivtrConfig>("[theme]\nmode = \"light\"\n").is_ok());

        // A misspelled key (`mod` instead of `mode`) is rejected too; serde
        // would otherwise ignore the unknown field and keep `mode` at auto.
        assert!(toml::from_str::<SivtrConfig>("[theme]\nmod = \"light\"\n").is_err());
    }

    #[test]
    fn rejects_removed_history_config() {
        assert!(
            toml::from_str::<SivtrConfig>("[history]\nauto_save = true\nmax_entries = 0\n")
                .is_err()
        );
    }
}
