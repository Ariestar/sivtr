use anyhow::{bail, Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::WorkSet;

pub fn save_named(name: &str, set: &WorkSet) -> Result<()> {
    let path = set_path(name)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create WorkSet directory {}", parent.display()))?;
    }
    let contents = serde_json::to_string_pretty(set)?;
    write_atomic(&path, contents.as_bytes())
        .with_context(|| format!("Failed to write WorkSet @{} to {}", name, path.display()))
}

/// Write through a sibling temp file and rename, so readers and a crash see
/// either the previous file or the complete new one — never a torn write.
fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .context("WorkSet path has no parent directory")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .context("Failed to create a temporary WorkSet file")?;
    temp.write_all(contents)
        .context("Failed to write the temporary WorkSet file")?;
    temp.persist(path)
        .map_err(|error| error.error)
        .context("Failed to replace the WorkSet file")?;
    Ok(())
}

pub fn load_saved(name: &str) -> Result<WorkSet> {
    validate_name(name)?;
    let path = set_path(name)?;
    let content = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read WorkSet @{name} from {}", path.display()))?;
    let set: WorkSet = serde_json::from_str(&content)
        .with_context(|| format!("Failed to parse WorkSet @{name} from {}", path.display()))?;
    set.validate()
        .with_context(|| format!("Invalid WorkSet @{name}"))?;
    Ok(set)
}

pub fn delete_saved(name: &str) -> Result<()> {
    validate_name(name)?;
    let path = set_path(name)?;
    fs::remove_file(&path)
        .with_context(|| format!("Failed to delete WorkSet @{name} at {}", path.display()))
}

pub fn cleanup_saved() -> Result<usize> {
    let dir = sets_dir()?;
    if !dir.exists() {
        return Ok(0);
    }

    let mut removed = 0;
    for entry in fs::read_dir(&dir)
        .with_context(|| format!("Failed to read WorkSet directory {}", dir.display()))?
    {
        let entry = entry.with_context(|| format!("Failed to read entry in {}", dir.display()))?;
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            fs::remove_file(entry.path()).with_context(|| {
                format!("Failed to delete WorkSet file {}", entry.path().display())
            })?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn list_saved() -> Result<Vec<SavedWorkSetInfo>> {
    let dir = sets_dir()?;
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut vars = Vec::new();
    for entry in fs::read_dir(&dir)
        .with_context(|| format!("Failed to read WorkSet directory {}", dir.display()))?
    {
        let entry = entry.with_context(|| format!("Failed to read entry in {}", dir.display()))?;
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let set = load_saved(name)?;
        vars.push(SavedWorkSetInfo {
            name: name.to_string(),
            items: set.anchors().len(),
            created_at: set.created_at,
        });
    }
    vars.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(vars)
}

pub struct SavedWorkSetInfo {
    pub name: String,
    pub items: usize,
    pub created_at: String,
}

fn set_path(name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    Ok(sets_dir()?.join(format!("{name}.json")))
}

fn sets_dir() -> Result<PathBuf> {
    Ok(sivtr_core::workspace::home_dir().join("sets"))
}

pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        bail!("WorkSet name cannot be empty");
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        bail!("Invalid WorkSet name `{name}`; use letters, numbers, '-' or '_'");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_the_previous_file_cleanly() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("last.json");
        write_atomic(&path, b"old").unwrap();
        write_atomic(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        let files = fs::read_dir(directory.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect::<Vec<_>>();
        assert_eq!(files, vec![path.file_name().unwrap().to_os_string()]);
    }
}
