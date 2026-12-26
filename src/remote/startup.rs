//! Per-user login startup for the daemon.
//!
//! The entry launches `serve start`; the daemon itself remains a normal
//! background process, so disabling startup never depends on a service
//! manager being available.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

#[derive(Debug, Clone)]
pub struct StartupStatus {
    pub enabled: bool,
    pub path: PathBuf,
}

pub fn status() -> Result<StartupStatus> {
    let path = startup_path()?;
    Ok(StartupStatus {
        enabled: path.exists(),
        path,
    })
}

pub fn enable() -> Result<PathBuf> {
    let path = startup_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    let exe = std::env::current_exe().context("Failed to resolve the sivtr executable")?;
    std::fs::write(&path, startup_contents(&exe)?)
        .with_context(|| format!("Failed to write {}", path.display()))?;
    Ok(path)
}

pub fn disable() -> Result<StartupStatus> {
    let status = status()?;
    if status.enabled {
        std::fs::remove_file(&status.path)
            .with_context(|| format!("Failed to remove {}", status.path.display()))?;
    }
    Ok(StartupStatus {
        enabled: false,
        path: status.path,
    })
}

#[cfg(target_os = "windows")]
fn startup_path() -> Result<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .map(|home| home.join("AppData").join("Roaming"))
        })
        .context("APPDATA or USERPROFILE must be set to install startup")?;
    Ok(base
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Startup")
        .join("sivtr-daemon.cmd"))
}

#[cfg(target_os = "windows")]
fn startup_contents(exe: &Path) -> Result<String> {
    Ok(format!(
        "@echo off\r\nstart \"\" /min \"{}\" serve start\r\n",
        exe.display()
    ))
}

#[cfg(target_os = "macos")]
fn startup_path() -> Result<PathBuf> {
    Ok(sivtr_core::workspace::home_dir()
        .join("Library")
        .join("LaunchAgents")
        .join("dev.sivtr.daemon.plist"))
}

#[cfg(target_os = "macos")]
fn startup_contents(exe: &Path) -> Result<String> {
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>dev.sivtr.daemon</string>
  <key>ProgramArguments</key>
  <array><string>{}</string><string>serve</string><string>start</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
        exe.display()
    ))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn startup_path() -> Result<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| sivtr_core::workspace::home_dir().join(".config"));
    Ok(config.join("autostart").join("sivtr-daemon.desktop"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn startup_contents(exe: &Path) -> Result<String> {
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=sivtr daemon\nExec=\"{}\" serve start\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    ))
}

#[cfg(not(any(unix, target_os = "windows")))]
fn startup_path() -> Result<PathBuf> {
    anyhow::bail!("daemon startup is not supported on this platform")
}

#[cfg(not(any(unix, target_os = "windows")))]
fn startup_contents(_exe: &Path) -> Result<String> {
    anyhow::bail!("daemon startup is not supported on this platform")
}
