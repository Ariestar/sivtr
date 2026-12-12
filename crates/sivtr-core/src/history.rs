//! Import existing shell history as terminal memory.
//!
//! History files are the one source that predates installation, so this is a
//! bootstrap path rather than a sync adapter: each shell becomes one managed
//! `history-<shell>` session of commands without output.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

use crate::record::WorkRecord;
use crate::session::{Session, SessionEntry, SessionId};

/// One shell whose history file this importer understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryShell {
    Bash,
    Zsh,
    Fish,
    PowerShell,
}

impl HistoryShell {
    /// PowerShell's `ConsoleHost_history.txt` carries no timestamps, so those
    /// commands import untimed; bash/zsh/fish provide them when available.
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "bash" => Some(Self::Bash),
            "zsh" => Some(Self::Zsh),
            "fish" => Some(Self::Fish),
            "powershell" | "pwsh" | "powershell.exe" | "pwsh.exe" => Some(Self::PowerShell),
            _ => None,
        }
    }

    pub fn command_name(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Fish => "fish",
            Self::PowerShell => "powershell",
        }
    }

    /// The shell's standard history file for this user.
    pub fn default_path(self) -> Result<PathBuf> {
        let home = crate::workspace::home_dir();
        if self == Self::Zsh {
            if let Some(path) = std::env::var_os("HISTFILE") {
                let path = PathBuf::from(path);
                if path.is_file() {
                    return Ok(path);
                }
            }
        }
        Ok(match self {
            Self::Bash => home.join(".bash_history"),
            Self::Zsh => home.join(".zsh_history"),
            Self::Fish => std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local").join("share"))
                .join("fish")
                .join("fish_history"),
            Self::PowerShell => {
                #[cfg(windows)]
                {
                    dirs::config_dir()
                        .unwrap_or(home)
                        .join("Microsoft")
                        .join("Windows")
                        .join("PowerShell")
                        .join("PSReadLine")
                        .join("ConsoleHost_history.txt")
                }
                #[cfg(not(windows))]
                {
                    home.join(".local")
                        .join("share")
                        .join("powershell")
                        .join("PSReadLine")
                        .join("ConsoleHost_history.txt")
                }
            }
        })
    }
}

/// One imported history file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryImportReport {
    pub shell: &'static str,
    pub path: PathBuf,
    pub commands: usize,
    /// Canonical archive id of the `history-<shell>` session.
    pub session_id: String,
}

/// Import `path` (or the shell's default history file) into the archive.
///
/// Re-importing the same shell replaces its session, so the command is
/// idempotent. Only the most recent `limit` commands are kept.
///
/// # Errors
///
/// Returns an error when the file cannot be read, contains no commands, or
/// the archive write fails.
pub fn import_history(
    shell: HistoryShell,
    path: Option<&Path>,
    limit: usize,
) -> Result<HistoryImportReport> {
    let path = match path {
        Some(path) => path.to_path_buf(),
        None => shell.default_path()?,
    };
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("failed to read shell history {}", path.display()))?;
    let mut entries = parse_history(shell, &text);
    dedupe_consecutive(&mut entries);
    if limit > 0 && entries.len() > limit {
        entries.drain(0..entries.len() - limit);
    }
    anyhow::ensure!(
        !entries.is_empty(),
        "no commands found in {}",
        path.display()
    );

    let session_path = crate::workspace::home_dir()
        .join("imports")
        .join(format!("history-{}.jsonl", shell.command_name()));
    let records: Vec<WorkRecord> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| WorkRecord::terminal(entry, &session_path, index))
        .collect();
    anyhow::ensure!(
        !records.is_empty(),
        "no importable commands found in {}",
        path.display()
    );
    let commands = records.len();
    let id = SessionId::new(format!("history-{}", shell.command_name()))?;
    let mut session = Session::from_records(id, "terminal", records);
    session.source_path = Some(path.display().to_string());
    let conn = crate::archive::open()?;
    let canonical = crate::archive::session_store::ingest(
        &conn,
        &session,
        None,
        crate::archive::SessionOrigin::Import,
    )?;
    Ok(HistoryImportReport {
        shell: shell.command_name(),
        path,
        commands,
        session_id: canonical.as_str().to_string(),
    })
}

/// Parse one shell history file into session entries.
///
/// Commands are kept in file order with whatever timestamp the format
/// provides; bash's `#<epoch>` markers, zsh's extended header, and fish's
/// `when:` field are all understood. Formats without timestamps stay
/// untimed.
pub fn parse_history(shell: HistoryShell, text: &str) -> Vec<SessionEntry> {
    match shell {
        HistoryShell::Bash => parse_bash(text),
        HistoryShell::Zsh => parse_zsh(text),
        HistoryShell::Fish => parse_fish(text),
        HistoryShell::PowerShell => parse_plain(text),
    }
}

fn parse_bash(text: &str) -> Vec<SessionEntry> {
    let mut entries = Vec::new();
    let mut timestamp = None;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if let Some(raw) = line.strip_prefix('#') {
            if let Ok(seconds) = raw.trim().parse::<i64>() {
                timestamp = epoch_rfc3339(seconds);
            }
            continue;
        }
        // A trailing backslash means the command continued on the next line;
        // history stores one logical command across those physical lines.
        let mut command = line.to_string();
        while command.ends_with('\\') && !command.ends_with("\\\\") {
            command.pop();
            match lines.next() {
                Some(next) => {
                    command.push('\n');
                    command.push_str(next);
                }
                None => break,
            }
        }
        if let Some(entry) = entry(&command, timestamp.take(), None) {
            entries.push(entry);
        }
    }
    entries
}

/// Shell history often repeats the previous command; collapse consecutive
/// duplicates so the imported session is one entry per action.
fn dedupe_consecutive(entries: &mut Vec<SessionEntry>) {
    entries.dedup_by(|left, right| left.command == right.command);
}

fn parse_zsh(text: &str) -> Vec<SessionEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let mut entry_line = line;
        let mut at = None;
        let mut duration = None;
        if let Some(rest) = line.strip_prefix(": ") {
            if let Some((meta, command)) = rest.split_once(';') {
                let mut parts = meta.split(':');
                if let (Some(seconds), Some(end)) = (parts.next(), parts.next()) {
                    if let Ok(seconds) = seconds.trim().parse::<i64>() {
                        at = epoch_rfc3339(seconds);
                    }
                    duration = end
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .map(|seconds| seconds.saturating_mul(1000));
                    entry_line = command;
                }
            }
        }
        if let Some(entry) = entry(entry_line, at, duration) {
            entries.push(entry);
        }
    }
    entries
}

fn parse_fish(text: &str) -> Vec<SessionEntry> {
    let mut entries = Vec::new();
    let mut command = None;
    let mut timestamp = None;
    let flush = |command: &mut Option<String>,
                 timestamp: &mut Option<String>,
                 entries: &mut Vec<SessionEntry>| {
        if let Some(command) = command.take() {
            if let Some(entry) = entry(&fish_unescape(&command), timestamp.take(), None) {
                entries.push(entry);
            }
        }
        *timestamp = None;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("- cmd: ") {
            flush(&mut command, &mut timestamp, &mut entries);
            command = Some(rest.to_string());
        } else if let Some(rest) = line.trim().strip_prefix("when: ") {
            timestamp = rest.trim().parse::<i64>().ok().and_then(epoch_rfc3339);
        }
    }
    flush(&mut command, &mut timestamp, &mut entries);
    entries
}

fn parse_plain(text: &str) -> Vec<SessionEntry> {
    text.lines()
        .filter_map(|line| entry(line, None, None))
        .collect()
}

fn entry(command: &str, at: Option<String>, duration_ms: Option<u64>) -> Option<SessionEntry> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    Some(SessionEntry::new("", command, "").with_metadata(None, at, duration_ms, None))
}

fn epoch_rfc3339(seconds: i64) -> Option<String> {
    chrono::DateTime::<chrono::Utc>::from_timestamp(seconds, 0)
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn fish_unescape(value: &str) -> String {
    value.replace("\\n", "\n").replace("\\\\", "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn epoch(entry: &SessionEntry) -> i64 {
        crate::time::parse_timestamp(entry.ended_at.as_deref().unwrap_or_default())
            .expect("timestamp")
            .timestamp()
    }

    #[test]
    fn bash_timestamps_apply_to_the_next_command() {
        let entries = parse_history(
            HistoryShell::Bash,
            "#1700000000\necho one\n#1700000010\necho two\n",
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "echo one");
        assert_eq!(epoch(&entries[0]), 1_700_000_000);
        assert_eq!(epoch(&entries[1]), 1_700_000_010);
    }

    #[test]
    fn bash_continuation_lines_join_one_command() {
        let entries = parse_history(
            HistoryShell::Bash,
            "echo first \\\necho second\necho third\n",
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "echo first \necho second");
        assert_eq!(entries[1].command, "echo third");
    }

    #[test]
    fn consecutive_duplicates_are_collapsed() {
        let mut entries = parse_history(
            HistoryShell::PowerShell,
            "git status\ngit status\nls\ngit status\n",
        );
        dedupe_consecutive(&mut entries);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.command.as_str())
                .collect::<Vec<_>>(),
            vec!["git status", "ls", "git status"]
        );
    }

    #[test]
    fn zsh_prefers_the_histfile_override() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        let histfile = dir.path().join("zsh_history");
        std::fs::write(&histfile, "echo one\n").unwrap();
        std::env::set_var("HISTFILE", &histfile);
        assert_eq!(HistoryShell::Zsh.default_path().unwrap(), histfile);
        std::env::remove_var("HISTFILE");
    }

    #[test]
    fn zsh_extended_headers_are_parsed() {
        let entries = parse_history(
            HistoryShell::Zsh,
            ": 1700000000:5;git status\nplain command\n",
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "git status");
        assert_eq!(entries[0].duration_ms, Some(5000));
        assert_eq!(entries[1].command, "plain command");
    }

    #[test]
    fn fish_blocks_are_parsed() {
        let entries = parse_history(
            HistoryShell::Fish,
            "- cmd: echo one\n  when: 1700000000\n- cmd: echo one\\ntwo\n",
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "echo one");
        assert_eq!(epoch(&entries[0]), 1_700_000_000);
        assert_eq!(entries[1].command, "echo one\ntwo");
    }

    #[test]
    fn powershell_lines_are_parsed() {
        let entries = parse_history(HistoryShell::PowerShell, "Get-ChildItem\n\n  git log  \n");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "Get-ChildItem");
        assert_eq!(entries[1].command, "git log");
    }

    #[test]
    fn import_is_idempotent() {
        let _guard = crate::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SIVTR_HOME", dir.path());
        let history = dir.path().join("bash_history");
        std::fs::write(&history, "echo one\necho two\n").unwrap();

        let first = import_history(HistoryShell::Bash, Some(&history), 10).unwrap();
        assert_eq!(first.commands, 2);
        let conn = crate::archive::open().unwrap();
        let session = crate::archive::session_store::load(
            &conn,
            &SessionId::new(first.session_id.clone()).unwrap(),
        )
        .unwrap()
        .expect("imported session");
        assert_eq!(session.body.len(), 2);

        let second = import_history(HistoryShell::Bash, Some(&history), 10).unwrap();
        assert_eq!(first.session_id, second.session_id);
        let session = crate::archive::session_store::load(
            &conn,
            &SessionId::new(second.session_id.clone()).unwrap(),
        )
        .unwrap()
        .expect("imported session");
        assert_eq!(session.body.len(), 2);
        std::env::remove_var("SIVTR_HOME");
    }
}
