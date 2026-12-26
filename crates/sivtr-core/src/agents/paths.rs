//! Shared path helpers for provider roots.

use std::path::PathBuf;

/// A non-empty environment override. Providers treat a blank value as unset,
/// so whitespace does not silently redirect a root to the current directory.
pub(crate) fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
}

/// Expand a leading `~` using the platform home directory.
pub(crate) fn expand_home_path(value: &str) -> PathBuf {
    if value == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    }
    if let Some(rest) = value
        .strip_prefix("~/")
        .or_else(|| value.strip_prefix("~\\"))
    {
        return dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(rest);
    }
    PathBuf::from(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_env_values_are_unset() {
        std::env::set_var("SIVTR_PATH_HELPER_TEST", "   ");
        assert!(env_path("SIVTR_PATH_HELPER_TEST").is_none());
        std::env::remove_var("SIVTR_PATH_HELPER_TEST");
    }

    #[test]
    fn home_expansion_keeps_plain_paths() {
        assert_eq!(expand_home_path("/tmp/x"), PathBuf::from("/tmp/x"));
        assert!(expand_home_path("~/x").ends_with("x"));
    }
}
