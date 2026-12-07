use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::time;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntry {
    pub prompt: String,
    pub command: String,
    pub output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_ansi: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_ansi: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

impl SessionEntry {
    pub fn new(
        prompt: impl Into<String>,
        command: impl Into<String>,
        output: impl Into<String>,
    ) -> Self {
        Self::from_raw(prompt.into(), command.into(), output.into())
    }

    pub fn with_metadata(
        mut self,
        cwd: Option<String>,
        ended_at: Option<String>,
        duration_ms: Option<u64>,
        exit_code: Option<i32>,
    ) -> Self {
        self.cwd = non_empty(cwd);
        self.ended_at = normalize_timestamp(ended_at);
        self.duration_ms = duration_ms;
        self.exit_code = exit_code;
        self
    }

    pub fn render_input(&self) -> String {
        render_input(&self.prompt, &self.command)
    }

    pub fn render_input_ansi(&self) -> String {
        render_input(
            self.prompt_ansi.as_deref().unwrap_or(&self.prompt),
            &self.command,
        )
    }

    pub fn render(&self) -> String {
        render_entry(self)
    }

    pub fn render_ansi(&self) -> String {
        render_entry_ansi(self)
    }

    pub fn has_ansi(&self) -> bool {
        self.prompt_ansi.is_some() || self.output_ansi.is_some()
    }

    fn from_raw(prompt: String, command: String, output: String) -> Self {
        let prompt = normalize_newlines(&prompt);
        let command = normalize_newlines(&command);
        let output = normalize_newlines(&output);
        let prompt_plain = sanitize_prompt(&prompt);
        let output_plain = sanitize_output(&output);

        Self {
            prompt: prompt_plain.clone(),
            command: sanitize_command(&command),
            output: output_plain.clone(),
            prompt_ansi: preserve_ansi(prompt, &prompt_plain),
            output_ansi: preserve_ansi(output, &output_plain),
            cwd: None,
            ended_at: None,
            duration_ms: None,
            exit_code: None,
        }
    }

    fn normalized(self) -> Self {
        let raw_prompt = normalize_newlines(&self.prompt);
        let raw_output = normalize_newlines(&self.output);
        let prompt_plain = sanitize_prompt(&raw_prompt);
        let output_plain = sanitize_output(&raw_output);

        Self {
            prompt: prompt_plain.clone(),
            command: sanitize_command(&self.command),
            output: output_plain.clone(),
            prompt_ansi: self
                .prompt_ansi
                .and_then(|prompt| preserve_ansi(prompt, &prompt_plain))
                .or_else(|| preserve_ansi(raw_prompt, &prompt_plain)),
            output_ansi: self
                .output_ansi
                .and_then(|output| preserve_ansi(output, &output_plain))
                .or_else(|| preserve_ansi(raw_output, &output_plain)),
            cwd: non_empty(self.cwd),
            ended_at: normalize_timestamp(self.ended_at),
            duration_ms: self.duration_ms,
            exit_code: self.exit_code,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionState {
    pub last_command_id: Option<String>,
    pub last_command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedEntry {
    /// 1-based position among non-blank lines; corrupt lines keep their slot.
    pub ordinal: usize,
    pub entry: SessionEntry,
}

pub fn load_entries(path: &Path) -> Result<Vec<LoadedEntry>> {
    if !path.exists() {
        return Ok(Vec::new());
    }

    let file = fs::File::open(path)
        .with_context(|| format!("Failed to read session log: {}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut entries = Vec::new();
    let mut bytes = Vec::new();
    let mut ordinal = 0usize;

    loop {
        bytes.clear();
        let read = reader
            .read_until(b'\n', &mut bytes)
            .with_context(|| format!("Failed to read session log: {}", path.display()))?;
        if read == 0 {
            break;
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        ordinal += 1;
        match serde_json::from_slice::<SessionEntry>(&bytes) {
            Ok(entry) => entries.push(LoadedEntry {
                ordinal,
                entry: entry.normalized(),
            }),
            Err(error) => crate::diagnostics::warn(format!(
                "skipping invalid session log line {ordinal} in {}: {error}",
                path.display()
            )),
        }
    }

    Ok(entries)
}

pub fn append_entry(path: &Path, entry: &SessionEntry) -> Result<()> {
    ensure_append_boundary(path)?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let entry = SessionEntry::from_raw(
        entry
            .prompt_ansi
            .clone()
            .unwrap_or_else(|| entry.prompt.clone()),
        entry.command.clone(),
        entry
            .output_ansi
            .clone()
            .unwrap_or_else(|| entry.output.clone()),
    )
    .with_metadata(
        entry.cwd.clone(),
        entry.ended_at.clone(),
        entry.duration_ms,
        entry.exit_code,
    );
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("Failed to open session log for append: {}", path.display()))?;
    writeln!(
        file,
        "{}",
        serde_json::to_string(&entry).context("Failed to encode session entry")?
    )?;
    Ok(())
}

pub fn load_state(path: &Path) -> Result<SessionState> {
    if !path.exists() {
        return Ok(SessionState::default());
    }

    let content = fs::read_to_string(path)
        .with_context(|| format!("Failed to read session state: {}", path.display()))?;
    serde_json::from_str(&content)
        .with_context(|| format!("Failed to parse session state: {}", path.display()))
}

pub fn save_state(path: &Path, state: &SessionState) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let content = serde_json::to_string(state).context("Failed to encode session state")?;
    fs::write(path, content)
        .with_context(|| format!("Failed to write session state: {}", path.display()))
}

pub fn render_input(prompt: &str, command: &str) -> String {
    if prompt.is_empty() {
        return command.to_string();
    }
    if command.is_empty() {
        return prompt.to_string();
    }

    let mut lines: Vec<String> = prompt.lines().map(str::to_string).collect();
    if lines.is_empty() {
        return command.to_string();
    }

    if prompt.ends_with('\n') {
        lines.push(command.to_string());
    } else if let Some(last) = lines.last_mut() {
        last.push_str(command);
    }

    lines.join("\n")
}

pub fn render_entry(entry: &SessionEntry) -> String {
    render_entry_parts(&entry.render_input(), &entry.output)
}

pub fn render_entry_ansi(entry: &SessionEntry) -> String {
    render_entry_parts(
        &entry.render_input_ansi(),
        entry.output_ansi.as_deref().unwrap_or(&entry.output),
    )
}

pub fn render_entries(entries: &[SessionEntry]) -> String {
    entries
        .iter()
        .map(SessionEntry::render)
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn render_entries_ansi(entries: &[SessionEntry]) -> String {
    entries
        .iter()
        .map(SessionEntry::render_ansi)
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_entry_parts(input: &str, output: &str) -> String {
    match (input.is_empty(), output.is_empty()) {
        (false, false) => format!("{input}\n{output}"),
        (false, true) => input.to_string(),
        (true, false) => output.to_string(),
        (true, true) => String::new(),
    }
}

pub(super) fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
        .trim_end_matches('\n')
        .to_string()
}

pub(super) fn sanitize_prompt(prompt: &str) -> String {
    normalize_newlines(&strip_ansi_escapes::strip_str(prompt))
}

pub(super) fn sanitize_command(command: &str) -> String {
    normalize_newlines(command)
}

pub(super) fn sanitize_output(output: &str) -> String {
    normalize_newlines(&strip_ansi_escapes::strip_str(output))
}

fn preserve_ansi(raw: String, plain: &str) -> Option<String> {
    let normalized = normalize_newlines(&raw);
    if normalized.is_empty() || normalized == plain {
        None
    } else {
        Some(normalized)
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let normalized = normalize_newlines(&value);
        (!normalized.trim().is_empty()).then_some(normalized)
    })
}

fn normalize_timestamp(value: Option<String>) -> Option<String> {
    time::normalize_timestamp(&non_empty(value)?)
}

/// A crash can leave a partial JSON line at the tail. Drop only that partial
/// tail; never delete the valid prefix or the session state.
fn ensure_append_boundary(path: &Path) -> Result<()> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("Failed to stat {}", path.display()));
        }
    };
    if metadata.len() == 0 {
        return Ok(());
    }

    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .with_context(|| format!("Failed to open {}", path.display()))?;
    let len = metadata.len();
    file.seek(SeekFrom::Start(len - 1))
        .with_context(|| format!("Failed to seek {}", path.display()))?;
    let mut last = [0_u8; 1];
    file.read_exact(&mut last)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    if last[0] == b'\n' {
        return Ok(());
    }

    let keep = last_newline_offset(&mut file, len)?;
    file.seek(SeekFrom::Start(keep))
        .with_context(|| format!("Failed to seek {}", path.display()))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)
        .with_context(|| format!("Failed to read tail of {}", path.display()))?;
    if serde_json::from_slice::<SessionEntry>(&tail).is_ok() {
        file.seek(SeekFrom::End(0))
            .with_context(|| format!("Failed to seek {}", path.display()))?;
        file.write_all(b"\n")
            .with_context(|| format!("Failed to complete {}", path.display()))?;
        file.sync_data()
            .with_context(|| format!("Failed to sync {}", path.display()))?;
        return Ok(());
    }
    file.set_len(keep)
        .with_context(|| format!("Failed to truncate {}", path.display()))?;
    file.sync_data()
        .with_context(|| format!("Failed to sync {}", path.display()))?;
    Ok(())
}

/// Byte offset just after the last newline before `len`, or 0 when the file
/// has no newline. Reads backwards in bounded chunks instead of the whole log.
fn last_newline_offset(file: &mut fs::File, len: u64) -> Result<u64> {
    const CHUNK: u64 = 8 * 1024;
    let mut buffer = [0_u8; CHUNK as usize];
    let mut end = len;
    while end > 0 {
        let start = end.saturating_sub(CHUNK);
        let size = usize::try_from(end - start).context("session tail is too large")?;
        file.seek(SeekFrom::Start(start))
            .context("Failed to seek session tail")?;
        file.read_exact(&mut buffer[..size])
            .context("Failed to read session tail")?;
        if let Some(index) = buffer[..size].iter().rposition(|byte| *byte == b'\n') {
            return Ok(start + index as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::{
        append_entry, load_entries, render_entries_ansi, render_entry, render_entry_ansi,
        render_input, SessionEntry,
    };
    use std::io::Write as _;

    #[test]
    fn append_drops_only_a_partial_tail() {
        let directory = tempfile::tempdir().expect("create temporary directory");
        let path = directory.path().join("terminal.jsonl");
        append_entry(
            &path,
            &SessionEntry::new("first prompt", "cargo test", "first output"),
        )
        .expect("append first entry");

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open partial tail");
        file.write_all(b"{\"prompt\":\"partial")
            .expect("write partial tail");
        drop(file);

        append_entry(
            &path,
            &SessionEntry::new("second prompt", "cargo check", "second output"),
        )
        .expect("append second entry");

        let entries = load_entries(&path).expect("recover valid entries");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].entry.command, "cargo test");
        assert_eq!(entries[1].entry.command, "cargo check");
    }

    #[test]
    fn append_preserves_an_invalid_prefix_instead_of_deleting_it() {
        let directory = tempfile::tempdir().expect("create temporary directory");
        let path = directory.path().join("terminal.jsonl");
        std::fs::write(&path, "not-json\n").expect("seed invalid prefix");

        append_entry(&path, &SessionEntry::new("prompt", "cargo test", "ok"))
            .expect("append entry");

        let text = std::fs::read_to_string(&path).expect("read log");
        assert!(text.starts_with("not-json\n"), "invalid bytes were kept");
        assert!(text.contains("cargo test"), "new entry was appended");
        let entries = load_entries(&path).expect("load skips the invalid line");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].entry.command, "cargo test");
        assert_eq!(entries[0].ordinal, 2, "the corrupt row keeps its slot");
    }

    #[test]
    fn invalid_utf8_rows_do_not_hide_later_entries() {
        let directory = tempfile::tempdir().expect("create temporary directory");
        let path = directory.path().join("terminal.jsonl");
        let first = SessionEntry::new("first prompt", "cargo test", "first output");
        let third = SessionEntry::new("third prompt", "cargo check", "third output");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(
            serde_json::to_string(&first)
                .expect("serialize first")
                .as_bytes(),
        );
        bytes.push(b'\n');
        bytes.extend_from_slice(&[0xff, b'\n']);
        bytes.extend_from_slice(
            serde_json::to_string(&third)
                .expect("serialize third")
                .as_bytes(),
        );
        bytes.push(b'\n');
        std::fs::write(&path, bytes).expect("write mixed log");

        let entries = load_entries(&path).expect("load valid rows");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].ordinal, 1);
        assert_eq!(entries[0].entry.command, "cargo test");
        assert_eq!(entries[1].ordinal, 3);
        assert_eq!(entries[1].entry.command, "cargo check");
    }

    #[test]
    fn append_completes_a_valid_record_missing_its_final_newline() {
        let directory = tempfile::tempdir().expect("create temporary directory");
        let path = directory.path().join("terminal.jsonl");
        let first = SessionEntry::new("first prompt", "cargo test", "first output");
        std::fs::write(
            &path,
            serde_json::to_string(&first).expect("serialize first entry"),
        )
        .expect("write unterminated entry");

        append_entry(
            &path,
            &SessionEntry::new("second prompt", "cargo check", "second output"),
        )
        .expect("append second entry");

        let entries = load_entries(&path).expect("load completed log");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].entry.command, "cargo test");
        assert_eq!(entries[1].entry.command, "cargo check");
    }

    #[test]
    fn renders_multiline_prompt_input() {
        let prompt = "repo on main\n❯  ";
        assert_eq!(
            render_input(prompt, "cargo test"),
            "repo on main\n❯  cargo test"
        );
    }

    #[test]
    fn renders_structured_entry() {
        let entry = SessionEntry::new("PS C:\\repo> ", "cargo test", "ok");
        assert_eq!(render_entry(&entry), "PS C:\\repo> cargo test\nok");
    }

    #[test]
    fn strips_ansi_from_entry_at_construction_boundary() {
        let entry = SessionEntry::new(
            "\x1b[1;32msivtr\x1b[0m\n\x1b[1;36m❯ \x1b[0m ",
            "sivtr c 1",
            "\x1b[92mok\x1b[0m",
        );

        assert_eq!(entry.prompt, "sivtr\n❯  ");
        assert_eq!(entry.output, "ok");
        assert_eq!(
            entry.prompt_ansi.as_deref(),
            Some("\x1b[1;32msivtr\x1b[0m\n\x1b[1;36m❯ \x1b[0m ")
        );
        assert_eq!(entry.output_ansi.as_deref(), Some("\x1b[92mok\x1b[0m"));
        assert_eq!(render_entry(&entry), "sivtr\n❯  sivtr c 1\nok");
        assert_eq!(
            render_entry_ansi(&entry),
            "\x1b[1;32msivtr\x1b[0m\n\x1b[1;36m❯ \x1b[0m sivtr c 1\n\x1b[92mok\x1b[0m"
        );
    }

    #[test]
    fn renders_ansi_entries_with_fallback() {
        let entries = vec![
            SessionEntry::new(
                "\x1b[36mPS C:\\repo>\x1b[0m ",
                "cargo test",
                "\x1b[31mfailed\x1b[0m",
            ),
            SessionEntry::new("PS C:\\repo> ", "cargo check", "ok"),
        ];

        assert_eq!(
            render_entries_ansi(&entries),
            "\x1b[36mPS C:\\repo>\x1b[0m cargo test\n\x1b[31mfailed\x1b[0m\nPS C:\\repo> cargo check\nok"
        );
    }
}
