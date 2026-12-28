//! Read-only local Git working surface for one Thread Run.
//!
//! The inspected directory is always the persisted Run cwd for the explicit
//! Thread; request fields never supply a path. Only bounded read-only Git
//! queries run, with external diff, textconv, fsmonitor and configured
//! clean/process filters disabled. Changes are reported as local working tree
//! state, never attributed to an Agent.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use sivtr_core::thread;

const MAX_ID_CHARS: usize = 256;
const MAX_CWD_CHARS: usize = 1024;
const MAX_PATH_CHARS: usize = 512;
const MAX_LIST_ENTRIES: usize = 100;
const MAX_STATUS_BYTES: usize = 256 * 1024;
const MAX_DIFF_BYTES: usize = 32 * 1024;
const MAX_GIT_STDERR_BYTES: usize = 16 * 1024;
const MAX_DETAIL_CHARS: usize = 600;
const GIT_TIMEOUT: Duration = Duration::from_secs(15);
const WAIT_POLL: Duration = Duration::from_millis(10);
const REAP_GRACE: Duration = Duration::from_millis(250);
const MAX_FILTER_DRIVERS: usize = 64;

const GIT_ENV_REMOVE: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_EXTERNAL_DIFF",
    "GIT_DIFF_OPTS",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_ATTR_SOURCE",
];

/// Inspect local Git changes for the persisted Run of the explicit Thread.
pub(super) fn execute(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let thread_id = required_field(fields, "thread")?;
    let run_id = required_field(fields, "run_id")?;
    thread::init(conn).context("initialize thread store")?;
    let thread = thread::store::get_thread(conn, &thread_id).context("load thread")?;
    ensure!(!thread.deleted, "not_found: thread is deleted");
    let cwd: String = conn
        .query_row(
            "SELECT cwd FROM studio.thread_runs WHERE id=?1 AND thread_id=?2",
            params![run_id.as_str(), thread_id.as_str()],
            |row| row.get(0),
        )
        .optional()
        .context("read run for local changes")?
        .context("not_found: run does not belong to this thread")?;
    let cwd = run_cwd(&cwd)?;
    inspect(&thread_id, &run_id, &cwd)
}

fn required_field(fields: &Map<String, Value>, key: &str) -> Result<String> {
    let value = fields
        .get(key)
        .and_then(Value::as_str)
        .with_context(|| format!("invalid_request: expected string `{key}`"))?;
    ensure!(
        !value.trim().is_empty(),
        "invalid_request: `{key}` must not be empty"
    );
    ensure!(
        value.chars().count() <= MAX_ID_CHARS,
        "invalid_request: `{key}` is too long"
    );
    ensure!(
        !value.chars().any(char::is_control),
        "invalid_request: `{key}` contains control characters"
    );
    Ok(value.to_owned())
}

fn run_cwd(raw: &str) -> Result<PathBuf> {
    ensure!(!raw.trim().is_empty(), "run has no working directory");
    ensure!(
        raw.chars().count() <= MAX_CWD_CHARS,
        "run working directory path is too long"
    );
    ensure!(
        !raw.chars().any(char::is_control),
        "run working directory contains control characters"
    );
    let path = PathBuf::from(raw);
    ensure!(
        path.is_absolute(),
        "run working directory must be absolute: {}",
        path.display()
    );
    let metadata = fs::metadata(&path).with_context(|| {
        format!(
            "run working directory is not accessible: {}",
            path.display()
        )
    })?;
    ensure!(
        metadata.is_dir(),
        "run working directory is not a directory: {}",
        path.display()
    );
    Ok(path)
}

fn inspect(thread_id: &str, run_id: &str, cwd: &Path) -> Result<Value> {
    let filter_keys = configured_filter_overrides(cwd)?;
    let status_output = git_checked(
        cwd,
        &filter_keys,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
            "--no-renames",
        ],
        MAX_STATUS_BYTES,
        "status",
    )?;
    let ParsedStatus {
        branch,
        staged,
        staged_total,
        staged_truncated,
        unstaged,
        unstaged_total,
        unstaged_truncated,
        untracked,
        untracked_total,
        untracked_truncated,
        read_truncated,
    } = parse_status(&status_output.stdout, status_output.truncated);

    let staged_diff = if !read_truncated && staged_total == 0 {
        DiffSection::empty()
    } else {
        diff_section(cwd, &filter_keys, &["--cached"], "staged diff")?
    };
    let unstaged_diff = if !read_truncated && unstaged_total == 0 {
        DiffSection::empty()
    } else {
        diff_section(cwd, &filter_keys, &[], "working tree diff")?
    };

    Ok(json!({
        "op": "attention_changes",
        "thread": thread_id,
        "run_id": run_id,
        "read_only": true,
        "branch": {
            "name": branch.name,
            "detached": branch.detached,
            "unborn": branch.unborn,
            "oid": branch.oid,
            "upstream": branch.upstream,
            "ahead": branch.ahead,
            "behind": branch.behind,
        },
        "staged": staged,
        "staged_total": staged_total,
        "unstaged": unstaged,
        "unstaged_total": unstaged_total,
        "untracked": untracked,
        "untracked_total": untracked_total,
        "truncated": {
            "status": read_truncated,
            "staged": read_truncated || staged_truncated,
            "unstaged": read_truncated || unstaged_truncated,
            "untracked": read_truncated || untracked_truncated,
            "diff_staged": staged_diff.truncated,
            "diff_unstaged": unstaged_diff.truncated,
        },
        "diff": {
            "staged": {"text": staged_diff.text, "truncated": staged_diff.truncated},
            "unstaged": {"text": unstaged_diff.text, "truncated": unstaged_diff.truncated},
        },
    }))
}

fn diff_section(
    cwd: &Path,
    filter_keys: &[String],
    extra: &[&str],
    action: &str,
) -> Result<DiffSection> {
    let mut args = vec!["diff"];
    args.extend_from_slice(extra);
    args.extend_from_slice(&[
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--submodule=short",
        "--unified=3",
        "--",
    ]);
    let output = git_checked(cwd, filter_keys, &args, MAX_DIFF_BYTES, action)?;
    let (text, clipped) = bounded_text(&output.stdout, MAX_DIFF_BYTES);
    Ok(DiffSection {
        text,
        truncated: output.truncated || clipped,
    })
}

struct DiffSection {
    text: String,
    truncated: bool,
}

impl DiffSection {
    fn empty() -> Self {
        Self {
            text: String::new(),
            truncated: false,
        }
    }
}

struct GitOutput {
    stdout: Vec<u8>,
    truncated: bool,
    timed_out: bool,
    success: bool,
    code: Option<i32>,
    stderr: String,
}

fn git_checked(
    cwd: &Path,
    filter_keys: &[String],
    args: &[&str],
    limit: usize,
    action: &str,
) -> Result<GitOutput> {
    let output = run_git(cwd, filter_keys, args, limit)?;
    if output.timed_out {
        bail!("git {action} timed out after {}s", GIT_TIMEOUT.as_secs());
    }
    if !output.success {
        let code = output
            .code
            .map_or_else(|| "terminated".to_owned(), |code| format!("exit {code}"));
        let detail = single_line(&output.stderr);
        if detail.is_empty() {
            bail!("git {action} failed ({code})");
        }
        bail!("git {action} failed ({code}): {detail}");
    }
    Ok(output)
}

fn configured_filter_overrides(cwd: &Path) -> Result<Vec<String>> {
    let mut command = git_command(cwd);
    command.args(["config", "--list", "--name-only", "-z"]);
    let output = run_command(command, MAX_STATUS_BYTES, GIT_TIMEOUT)?;
    if output.timed_out {
        bail!(
            "cannot inspect Git changes safely: reading Git configuration timed out after {}s",
            GIT_TIMEOUT.as_secs()
        );
    }
    if !output.success {
        let code = output
            .code
            .map_or_else(|| "terminated".to_owned(), |code| format!("exit {code}"));
        let detail = single_line(&output.stderr);
        if detail.is_empty() {
            bail!("cannot inspect Git changes safely: git config failed ({code})");
        }
        bail!("cannot inspect Git changes safely: git config failed ({code}): {detail}");
    }
    if output.truncated {
        bail!("cannot inspect Git changes safely: Git configuration is too large");
    }
    parse_filter_overrides(&output.stdout)
}

fn parse_filter_overrides(bytes: &[u8]) -> Result<Vec<String>> {
    let mut drivers = BTreeSet::new();
    for raw in bytes.split(|byte| *byte == 0).filter(|raw| !raw.is_empty()) {
        let key = std::str::from_utf8(raw)
            .context("cannot inspect Git changes safely: non-UTF-8 Git configuration key")?;
        let lower = key.to_ascii_lowercase();
        let Some(rest) = lower.strip_prefix("filter.") else {
            continue;
        };
        let suffix_len = if rest.ends_with(".clean") {
            ".clean".len()
        } else if rest.ends_with(".process") {
            ".process".len()
        } else {
            continue;
        };
        let driver = &key["filter.".len()..key.len() - suffix_len];
        ensure!(
            !driver.is_empty() && !driver.contains('=') && !driver.chars().any(char::is_control),
            "cannot inspect Git changes safely: invalid filter configuration key"
        );
        drivers.insert(driver.to_owned());
        ensure!(
            drivers.len() <= MAX_FILTER_DRIVERS,
            "cannot inspect Git changes safely: too many configured filter drivers"
        );
    }
    let mut keys = Vec::with_capacity(drivers.len() * 2);
    for driver in drivers {
        keys.push(format!("filter.{driver}.clean"));
        keys.push(format!("filter.{driver}.process"));
    }
    Ok(keys)
}

fn git_command(cwd: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("--no-pager")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(cwd)
        .arg("-c")
        .arg("core.fsmonitor=false")
        .arg("-c")
        .arg("diff.external=")
        .arg("-c")
        .arg("diff.renames=false")
        .arg("-c")
        .arg("status.renames=false")
        .arg("-c")
        .arg("status.submoduleSummary=false")
        .arg("-c")
        .arg("color.ui=false")
        .arg("-c")
        .arg("core.quotepath=false")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat");
    for name in GIT_ENV_REMOVE {
        command.env_remove(*name);
    }
    command
}

fn run_git(cwd: &Path, filter_keys: &[String], args: &[&str], limit: usize) -> Result<GitOutput> {
    let mut command = git_command(cwd);
    for key in filter_keys {
        command.arg("-c").arg(format!("{key}="));
        // These are per-process overrides. A required driver disabled above
        // must not make Git reject an otherwise inspectable working file.
        if let Some(prefix) = key.strip_suffix(".clean") {
            command.arg("-c").arg(format!("{prefix}.required=false"));
        }
    }
    command.args(args);
    run_command(command, limit, GIT_TIMEOUT)
}

fn run_command(mut command: Command, limit: usize, timeout: Duration) -> Result<GitOutput> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().context("launch read-only git")?;
    let pid = child.id();
    let stdout = child.stdout.take().context("capture git stdout")?;
    let stderr = child.stderr.take().context("capture git stderr")?;
    let (stdout_tx, stdout_rx) = mpsc::channel();
    let (stderr_tx, stderr_rx) = mpsc::channel();
    let _ = std::thread::spawn(move || {
        let _ = stdout_tx.send(read_bounded(stdout, limit));
    });
    let _ = std::thread::spawn(move || {
        let _ = stderr_tx.send(read_bounded(stderr, MAX_GIT_STDERR_BYTES));
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    terminate_process_tree(pid);
                    let _ = child.kill();
                    reap_bounded(&mut child);
                    break None;
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                std::thread::sleep(WAIT_POLL.min(remaining));
            }
            Err(error) => {
                terminate_process_tree(pid);
                let _ = child.kill();
                reap_bounded(&mut child);
                return Err(error).context("wait for read-only git");
            }
        }
    };
    let Some(status) = status else {
        return Ok(timed_out_output(Vec::new(), false));
    };
    let Some((stdout, truncated)) = receive_bounded(stdout_rx, deadline, "stdout")? else {
        terminate_process_tree(pid);
        return Ok(timed_out_output(Vec::new(), false));
    };
    let Some((stderr, _)) = receive_bounded(stderr_rx, deadline, "stderr")? else {
        terminate_process_tree(pid);
        return Ok(timed_out_output(stdout, truncated));
    };
    Ok(GitOutput {
        stdout,
        truncated,
        timed_out: false,
        success: status.success(),
        code: status.code(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

fn receive_bounded(
    receiver: Receiver<std::io::Result<(Vec<u8>, bool)>>,
    deadline: Instant,
    stream: &str,
) -> Result<Option<(Vec<u8>, bool)>> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    match receiver.recv_timeout(remaining) {
        Ok(result) => Ok(Some(result.with_context(|| format!("read git {stream}"))?)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => {
            bail!("git {stream} reader stopped before reporting output")
        }
    }
}

fn timed_out_output(stdout: Vec<u8>, truncated: bool) -> GitOutput {
    GitOutput {
        stdout,
        truncated,
        timed_out: true,
        success: false,
        code: None,
        stderr: String::new(),
    }
}

fn terminate_process_tree(pid: u32) {
    #[cfg(unix)]
    {
        if let Ok(pid) = i32::try_from(pid) {
            // SAFETY: negative pid targets the child's own process group,
            // created by `CommandExt::process_group`.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
    #[cfg(windows)]
    {
        let pid_arg = pid.to_string();
        let mut killer = Command::new("taskkill");
        killer
            .args(["/F", "/T", "/PID", pid_arg.as_str()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(mut killer) = killer.spawn() {
            let deadline = Instant::now() + REAP_GRACE;
            while matches!(killer.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(WAIT_POLL);
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

fn reap_bounded(child: &mut Child) {
    let deadline = Instant::now() + REAP_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(WAIT_POLL);
            }
        }
    }
}

fn read_bounded<R: Read>(mut reader: R, limit: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut kept = Vec::new();
    let mut overflow = false;
    let mut buffer = [0u8; 16 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                let room = limit.saturating_sub(kept.len());
                if room > 0 {
                    let take = room.min(count);
                    kept.extend_from_slice(&buffer[..take]);
                    if take < count {
                        overflow = true;
                    }
                } else {
                    overflow = true;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok((kept, overflow))
}

fn bounded_text(bytes: &[u8], max_bytes: usize) -> (String, bool) {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= max_bytes {
        return (text.into_owned(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_owned(), true)
}

fn single_line(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    clip_chars(&joined, MAX_DETAIL_CHARS)
}

#[derive(Default)]
struct BranchInfo {
    name: Option<String>,
    detached: bool,
    unborn: bool,
    oid: Option<String>,
    upstream: Option<String>,
    ahead: Option<u64>,
    behind: Option<u64>,
}

#[derive(Default)]
struct ParsedStatus {
    branch: BranchInfo,
    staged: Vec<Value>,
    staged_total: usize,
    staged_truncated: bool,
    unstaged: Vec<Value>,
    unstaged_total: usize,
    unstaged_truncated: bool,
    untracked: Vec<String>,
    untracked_total: usize,
    untracked_truncated: bool,
    read_truncated: bool,
}

fn parse_status(bytes: &[u8], read_truncated: bool) -> ParsedStatus {
    let mut status = ParsedStatus {
        read_truncated,
        ..Default::default()
    };
    let records = nul_records(bytes);
    let mut index = 0;
    while index < records.len() {
        let record = String::from_utf8_lossy(records[index]);
        index += 1;
        if let Some(header) = record.strip_prefix("# ") {
            parse_branch_header(&mut status.branch, header);
        } else if let Some(path) = record.strip_prefix("? ") {
            status.untracked_total += 1;
            if status.untracked.len() < MAX_LIST_ENTRIES {
                status.untracked.push(display_path(path));
            } else {
                status.untracked_truncated = true;
            }
        } else if let Some(rest) = record.strip_prefix("1 ") {
            let Some((xy, path)) = split_path(rest, 7) else {
                continue;
            };
            push_status_pair(&mut status, xy, path);
        } else if let Some(rest) = record.strip_prefix("2 ") {
            let Some((xy, path)) = split_path(rest, 8) else {
                index += 1;
                continue;
            };
            push_status_pair(&mut status, xy, path);
            // In -z output the original path follows in its own NUL record.
            index += 1;
        } else if let Some(rest) = record.strip_prefix("u ") {
            let Some((_, path)) = split_path(rest, 9) else {
                continue;
            };
            push_conflict(&mut status, path);
        }
    }
    status
}

fn nul_records(bytes: &[u8]) -> Vec<&[u8]> {
    let complete = if bytes.ends_with(&[0]) {
        bytes.len()
    } else {
        bytes
            .iter()
            .rposition(|byte| *byte == 0)
            .map_or(0, |index| index + 1)
    };
    bytes[..complete]
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .collect()
}

fn split_path(rest: &str, fields_before_path: usize) -> Option<(&str, &str)> {
    let mut parts = rest.splitn(fields_before_path + 1, ' ');
    let xy = parts.next()?;
    for _ in 1..fields_before_path {
        parts.next()?;
    }
    let path = parts.next()?;
    Some((xy, path))
}

fn parse_branch_header(branch: &mut BranchInfo, header: &str) {
    if let Some(value) = header.strip_prefix("branch.oid ") {
        let value = value.trim();
        if value == "(initial)" {
            branch.unborn = true;
        } else if !value.is_empty() {
            branch.oid = Some(clip_chars(value, 128));
        }
    } else if let Some(value) = header.strip_prefix("branch.head ") {
        let value = value.trim();
        if value == "(detached)" {
            branch.detached = true;
        } else if !value.is_empty() {
            branch.name = Some(display_path(value));
        }
    } else if let Some(value) = header.strip_prefix("branch.upstream ") {
        let value = value.trim();
        if !value.is_empty() {
            branch.upstream = Some(display_path(value));
        }
    } else if let Some(value) = header.strip_prefix("branch.ab ") {
        let mut parts = value.split_whitespace();
        let parsed = (
            parts
                .next()
                .and_then(|value| value.strip_prefix('+'))
                .and_then(|value| value.parse::<u64>().ok()),
            parts
                .next()
                .and_then(|value| value.strip_prefix('-'))
                .and_then(|value| value.parse::<u64>().ok()),
        );
        if let (Some(ahead), Some(behind)) = parsed {
            branch.ahead = Some(ahead);
            branch.behind = Some(behind);
        }
    }
}

fn push_status_pair(status: &mut ParsedStatus, xy: &str, path: &str) {
    let mut chars = xy.chars();
    let staged = chars.next().unwrap_or('.');
    let unstaged = chars.next().unwrap_or('.');
    if staged != '.' {
        push_entry(
            &mut status.staged,
            &mut status.staged_total,
            &mut status.staged_truncated,
            path,
            staged,
        );
    }
    if unstaged != '.' {
        push_entry(
            &mut status.unstaged,
            &mut status.unstaged_total,
            &mut status.unstaged_truncated,
            path,
            unstaged,
        );
    }
}

fn push_conflict(status: &mut ParsedStatus, path: &str) {
    push_entry(
        &mut status.staged,
        &mut status.staged_total,
        &mut status.staged_truncated,
        path,
        'U',
    );
    push_entry(
        &mut status.unstaged,
        &mut status.unstaged_total,
        &mut status.unstaged_truncated,
        path,
        'U',
    );
}

fn push_entry(
    entries: &mut Vec<Value>,
    total: &mut usize,
    truncated: &mut bool,
    path: &str,
    code: char,
) {
    *total += 1;
    if entries.len() >= MAX_LIST_ENTRIES {
        *truncated = true;
        return;
    }
    let code = code.to_string();
    entries.push(json!({
        "path": display_path(path),
        "code": code,
        "label": status_label(&code),
    }));
}

fn status_label(code: &str) -> &'static str {
    match code {
        "M" => "modified",
        "T" => "typechange",
        "A" => "added",
        "D" => "deleted",
        "R" => "renamed",
        "C" => "copied",
        "U" => "conflict",
        _ => "changed",
    }
}

fn display_path(path: &str) -> String {
    let mut cleaned = String::with_capacity(path.len());
    for ch in path.chars() {
        if ch.is_control() {
            cleaned.extend(ch.escape_default());
        } else {
            cleaned.push(ch);
        }
    }
    clip_chars(&cleaned, MAX_PATH_CHARS)
}

fn clip_chars(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(max.saturating_sub(1)).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

    static FIXTURE_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempRepo {
        root: tempfile::TempDir,
        cwd: PathBuf,
        seq: u64,
    }

    impl TempRepo {
        fn new(name: &str) -> Self {
            let seq = FIXTURE_SEQ.fetch_add(1, AtomicOrdering::Relaxed);
            let root = tempfile::Builder::new()
                .prefix(&format!("sivtr-changes-{name}-"))
                .tempdir()
                .expect("isolated fixture root");
            let cwd = root.path().join("repo");
            fs::create_dir_all(&cwd).expect("create repo dir");
            Self { root, cwd, seq }
        }

        fn cwd(&self) -> &Path {
            &self.cwd
        }
    }

    fn git(cwd: &Path, args: &[&str]) -> String {
        let mut command = Command::new("git");
        command.arg("-C").arg(cwd).args(args);
        for name in GIT_ENV_REMOVE {
            command.env_remove(*name);
        }
        let output = command.output().expect("run git");
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn init_repo(cwd: &Path) {
        git(cwd, &["init", "-q", "-b", "main"]);
        git(cwd, &["config", "core.autocrlf", "false"]);
        git(cwd, &["config", "commit.gpgsign", "false"]);
        git(cwd, &["config", "user.name", "Test"]);
        git(cwd, &["config", "user.email", "test@example.com"]);
        fs::create_dir_all(cwd.join(".git/empty-hooks")).expect("create empty hooks dir");
        git(cwd, &["config", "core.hooksPath", ".git/empty-hooks"]);
    }

    fn commit_all(cwd: &Path, message: &str) {
        git(cwd, &["add", "-A"]);
        git(cwd, &["commit", "-q", "-m", message]);
    }

    fn insert_thread(conn: &Connection, thread_id: &str) {
        conn.execute(
            "INSERT INTO studio.threads(id,head_version,title,created_at,updated_at)
             VALUES(?1,'v1','Changes fixture','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
            [thread_id],
        )
        .expect("insert thread");
    }

    fn setup_db(repo: &TempRepo) -> (Connection, String, String) {
        let conn = Connection::open_in_memory().expect("open memory db");
        sivtr_core::archive::schema::init_schema(&conn).expect("init archive schema");
        thread::init(&conn).expect("init thread schema");
        let thread_id = format!("thread-{}", repo.seq);
        let run_id = format!("run-{}", repo.seq);
        insert_thread(&conn, &thread_id);
        insert_run(&conn, &thread_id, &run_id, repo.cwd());
        (conn, thread_id, run_id)
    }

    fn insert_run(conn: &Connection, thread_id: &str, run_id: &str, cwd: &Path) {
        let cwd = cwd.to_string_lossy().into_owned();
        conn.execute(
            "INSERT INTO studio.thread_runs(
                id,thread_id,participant,base_version,last_version,provider,profile_fingerprint,
                command,node_id,cwd,status,created_at,updated_at
             ) VALUES (?1,?2,'main','v1','v1','codex','fp','[]','node',?3,'idle',
                '2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
            params![run_id, thread_id, cwd],
        )
        .expect("insert run");
    }

    fn fields(thread: &str, run_id: &str) -> Map<String, Value> {
        json!({"thread": thread, "run_id": run_id})
            .as_object()
            .cloned()
            .expect("fields object")
    }

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("fields object")
    }

    fn text<'a>(value: &'a Value, key: &str) -> &'a str {
        value.get(key).and_then(Value::as_str).expect(key)
    }

    #[test]
    fn reports_branch_status_lists_and_separate_diffs() {
        let repo = TempRepo::new("separate");
        init_repo(repo.cwd());
        fs::write(repo.cwd().join("tracked.txt"), "one\n").expect("write tracked");
        commit_all(repo.cwd(), "init");

        fs::write(repo.cwd().join("tracked.txt"), "two\n").expect("modify tracked");
        fs::write(repo.cwd().join("staged.txt"), "hello staged\n").expect("write staged");
        git(repo.cwd(), &["add", "staged.txt"]);
        fs::create_dir_all(repo.cwd().join("new-dir")).expect("create untracked dir");
        fs::write(repo.cwd().join("new-dir/a.txt"), "a\n").expect("write untracked dir file");
        fs::write(repo.cwd().join("untracked.txt"), "new\n").expect("write untracked");

        let (conn, thread_id, run_id) = setup_db(&repo);
        let result = super::execute(&conn, &fields(&thread_id, &run_id)).expect("inspect changes");

        assert_eq!(result["op"], "attention_changes");
        assert_eq!(result["thread"], thread_id);
        assert_eq!(result["run_id"], run_id);
        assert_eq!(result["read_only"], true);
        assert_eq!(result["branch"]["name"], "main");
        assert_eq!(result["branch"]["detached"], false);
        assert_eq!(result["branch"]["unborn"], false);
        assert!(text(&result["branch"], "oid").len() >= 7);

        let staged = result["staged"].as_array().expect("staged array");
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0]["path"], "staged.txt");
        assert_eq!(staged[0]["code"], "A");
        assert_eq!(staged[0]["label"], "added");

        let unstaged = result["unstaged"].as_array().expect("unstaged array");
        assert_eq!(unstaged.len(), 1);
        assert_eq!(unstaged[0]["path"], "tracked.txt");
        assert_eq!(unstaged[0]["code"], "M");
        assert_eq!(unstaged[0]["label"], "modified");

        let untracked = result["untracked"].as_array().expect("untracked array");
        assert!(untracked.contains(&json!("new-dir/a.txt")));
        assert!(untracked.contains(&json!("untracked.txt")));
        assert!(!staged.iter().any(|entry| entry["path"] == "untracked.txt"));
        assert!(!unstaged.iter().any(|entry| entry["path"] == "staged.txt"));
        assert_eq!(result["staged_total"], 1);
        assert_eq!(result["unstaged_total"], 1);
        assert_eq!(result["untracked_total"], 2);
        assert_eq!(result["truncated"]["staged"], false);
        assert_eq!(result["truncated"]["unstaged"], false);
        assert_eq!(result["truncated"]["untracked"], false);

        let staged_diff = &result["diff"]["staged"];
        assert_eq!(staged_diff["truncated"], false);
        let staged_text = text(staged_diff, "text");
        assert!(staged_text.contains("diff --git a/staged.txt b/staged.txt"));
        assert!(staged_text.contains("+hello staged"));
        assert!(!staged_text.contains("tracked.txt"));

        let unstaged_diff = &result["diff"]["unstaged"];
        assert_eq!(unstaged_diff["truncated"], false);
        let unstaged_text = text(unstaged_diff, "text");
        assert!(unstaged_text.contains("diff --git a/tracked.txt b/tracked.txt"));
        assert!(unstaged_text.contains("-one"));
        assert!(unstaged_text.contains("+two"));
        assert!(!unstaged_text.contains("staged.txt"));
    }

    #[test]
    fn unscoped_paths_and_foreign_runs_are_rejected() {
        let repo_a = TempRepo::new("path-a");
        init_repo(repo_a.cwd());
        fs::write(repo_a.cwd().join("a.txt"), "a\n").expect("write a");
        commit_all(repo_a.cwd(), "init a");
        let repo_b = TempRepo::new("path-b");
        init_repo(repo_b.cwd());
        fs::write(repo_b.cwd().join("from-b.txt"), "b\n").expect("write b untracked");

        let (conn, thread_a, run_a) = setup_db(&repo_a);
        let thread_b = format!("thread-b-{}", repo_b.seq);
        let run_b = format!("run-b-{}", repo_b.seq);
        insert_thread(&conn, &thread_b);
        insert_run(&conn, &thread_b, &run_b, repo_b.cwd());

        assert!(super::execute(&conn, &fields(&thread_a, &run_b)).is_err());
        assert!(super::execute(&conn, &fields(&thread_b, &run_a)).is_err());
        assert!(super::execute(&conn, &fields(&thread_a, "missing-run")).is_err());
        assert!(super::execute(&conn, &object(json!({"thread": thread_a}))).is_err());
        assert!(super::execute(&conn, &object(json!({"run_id": run_a}))).is_err());

        let mut redirected = fields(&thread_a, &run_a);
        redirected.insert("cwd".into(), json!(repo_b.cwd().to_string_lossy()));
        redirected.insert("path".into(), json!(repo_b.cwd().to_string_lossy()));
        let result = super::execute(&conn, &redirected).expect("run cwd wins");
        assert_eq!(result["branch"]["name"], "main");
        let untracked = result["untracked"].as_array().expect("untracked");
        assert!(!untracked.contains(&json!("from-b.txt")));

        let plain = repo_a.root.path().join("plain");
        fs::create_dir_all(&plain).expect("plain dir");
        insert_run(&conn, &thread_a, "plain-run", &plain);
        let error =
            super::execute(&conn, &fields(&thread_a, "plain-run")).expect_err("non-repo cwd");
        let message = format!("{error:#}");
        assert!(message.contains("git status"), "{message}");

        insert_run(&conn, &thread_a, "relative-run", Path::new("relative/path"));
        let error =
            super::execute(&conn, &fields(&thread_a, "relative-run")).expect_err("relative cwd");
        assert!(format!("{error:#}").contains("absolute"));

        let missing = repo_a.root.path().join("missing-dir");
        insert_run(&conn, &thread_a, "missing-run", &missing);
        let error =
            super::execute(&conn, &fields(&thread_a, "missing-run")).expect_err("missing cwd");
        assert!(format!("{error:#}").contains("not accessible"));

        conn.execute(
            "UPDATE studio.threads SET deleted=1 WHERE id=?1",
            [&thread_a],
        )
        .expect("mark deleted");
        assert!(super::execute(&conn, &fields(&thread_a, &run_a)).is_err());
    }

    #[test]
    fn disabled_external_diff_textconv_filters_and_fsmonitor_never_run() {
        let repo = TempRepo::new("disabled");
        init_repo(repo.cwd());
        let marker = repo.root.path().join("marker.txt");
        let marker_sh = marker.to_string_lossy().replace('\\', "/");
        let bait = format!("printf ran >> '{}'", marker_sh.replace('\'', "'\\''"));
        fs::write(
            repo.cwd().join(".gitattributes"),
            "*.special diff=evil\ncleanable.dat filter=cleaner\nprocessable.dat filter=processor\n",
        )
        .expect("write gitattributes");
        fs::write(repo.cwd().join("weird.special"), "base\n").expect("write special");
        fs::write(repo.cwd().join("cleanable.dat"), "clean base\n").expect("write cleanable");
        fs::write(repo.cwd().join("processable.dat"), "process base\n").expect("write processable");
        commit_all(repo.cwd(), "init bait");

        git(repo.cwd(), &["config", "diff.external", &bait]);
        git(repo.cwd(), &["config", "diff.evil.command", &bait]);
        git(repo.cwd(), &["config", "diff.evil.textconv", &bait]);
        git(repo.cwd(), &["config", "filter.cleaner.clean", &bait]);
        git(repo.cwd(), &["config", "filter.cleaner.required", "true"]);
        git(repo.cwd(), &["config", "filter.processor.process", &bait]);
        fs::write(repo.cwd().join("weird.special"), "changed\n").expect("modify special");
        fs::write(repo.cwd().join("cleanable.dat"), "clean changed\n").expect("modify cleanable");
        fs::write(repo.cwd().join("processable.dat"), "process changed\n")
            .expect("modify processable");

        let raw_diff = git(repo.cwd(), &["diff", "--", "weird.special"]);
        assert!(
            marker.exists(),
            "bait external diff should have run when invoked directly"
        );
        fs::remove_file(&marker).expect("clear marker");
        assert!(!raw_diff.contains("+changed"));
        git(
            repo.cwd(),
            &[
                "diff",
                "--no-ext-diff",
                "--",
                "cleanable.dat",
                "processable.dat",
            ],
        );
        assert!(
            marker.exists(),
            "bait clean/process filters should run when invoked directly"
        );
        fs::remove_file(&marker).expect("clear filter marker");
        // Make the stat cache stale again so status/diff must consult filters.
        fs::write(repo.cwd().join("cleanable.dat"), "clean changed again\n")
            .expect("modify cleanable again");
        fs::write(
            repo.cwd().join("processable.dat"),
            "process changed again\n",
        )
        .expect("modify processable again");
        git(repo.cwd(), &["config", "core.fsmonitor", &bait]);

        let filter_keys = configured_filter_overrides(repo.cwd()).expect("filter overrides");
        assert!(filter_keys.contains(&"filter.cleaner.clean".to_owned()));
        assert!(filter_keys.contains(&"filter.processor.process".to_owned()));

        let (conn, thread_id, run_id) = setup_db(&repo);
        let result = super::execute(&conn, &fields(&thread_id, &run_id)).expect("inspect changes");
        assert!(
            !marker.exists(),
            "external diff, textconv, fsmonitor or filters executed"
        );
        let diff_text = text(&result["diff"]["unstaged"], "text");
        assert!(diff_text.contains("-base"));
        assert!(diff_text.contains("+changed"));
        assert!(diff_text.contains("+clean changed again"));
        assert!(diff_text.contains("+process changed again"));
        assert!(!repo.cwd().join(".git/index.lock").exists());
    }

    #[test]
    fn filter_overrides_cover_configured_drivers_and_reject_unsafe_keys() {
        let keys = parse_filter_overrides(
            concat!(
                "core.autocrlf\0",
                "filter.Review.clean\0",
                "filter.Review.process\0",
                "filter.Review.clean\0",
                "filter.Mixed.Case.clean\0",
                "filter.only.smudge\0",
            )
            .as_bytes(),
        )
        .expect("parse filter keys");
        assert_eq!(
            keys,
            vec![
                "filter.Mixed.Case.clean".to_owned(),
                "filter.Mixed.Case.process".to_owned(),
                "filter.Review.clean".to_owned(),
                "filter.Review.process".to_owned(),
            ]
        );
        assert!(parse_filter_overrides(b"filter.\xff.clean\0").is_err());
        assert!(parse_filter_overrides(b"filter..clean\0").is_err());

        let mut many = Vec::new();
        for index in 0..=MAX_FILTER_DRIVERS {
            many.extend_from_slice(format!("filter.d{index}.clean\0").as_bytes());
        }
        assert!(parse_filter_overrides(&many).is_err());
    }

    #[test]
    fn deadline_bounds_output_reads_when_child_keeps_pipes_open() {
        let program;
        let args: &[&str];
        if cfg!(windows) {
            program = "cmd";
            args = &["/C", "start /B ping -n 4 127.0.0.1 1>NUL & exit 0"];
        } else {
            program = "sh";
            args = &["-c", "(sleep 4) & exit 0"];
        }
        let mut command = Command::new(program);
        command.args(args);
        let started = Instant::now();
        let output = run_command(command, 1024, Duration::from_millis(250))
            .expect("run lingering pipe child");
        let elapsed = started.elapsed();
        assert!(
            output.timed_out,
            "lingering child holding pipes must time out"
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "deadline did not bound pipe reads/reaping: {elapsed:?}"
        );
    }

    #[test]
    fn fixture_git_ignores_inherited_git_location_variables() {
        if std::env::var_os("SIVTR_CHANGES_ENV_CHILD").is_some() {
            let foreign = TempRepo::new("foreign-env");
            init_repo(foreign.cwd());
            let foreign_config = foreign.cwd().join(".git/config");
            let before = fs::read(&foreign_config).expect("read foreign config");
            fs::write(foreign.cwd().join("keep.txt"), "keep\n").expect("write foreign file");
            commit_all(foreign.cwd(), "foreign init");
            let head_before = git(foreign.cwd(), &["rev-parse", "HEAD"]);

            let target = TempRepo::new("target-env");
            init_repo(target.cwd());
            let after = fs::read(&foreign_config).expect("read foreign config after target init");
            assert_eq!(
                before, after,
                "fixture init wrote config into the foreign repository"
            );
            fs::write(target.cwd().join("target.txt"), "target\n").expect("write target file");
            commit_all(target.cwd(), "target init");
            let head_after = git(foreign.cwd(), &["rev-parse", "HEAD"]);
            assert_eq!(
                head_before, head_after,
                "fixture commit moved the foreign repository HEAD"
            );
            let target_head = git(target.cwd(), &["rev-parse", "HEAD"]);
            assert!(!target_head.trim().is_empty());
            return;
        }

        let foreign = TempRepo::new("env-foreign");
        init_repo(foreign.cwd());
        let foreign_config = foreign.cwd().join(".git/config");
        let before = fs::read(&foreign_config).expect("read parent foreign config");
        let exe = std::env::current_exe().expect("current test executable");
        let output = Command::new(exe)
            .args([
                "--test-threads=1",
                "fixture_git_ignores_inherited_git_location_variables",
            ])
            .env("SIVTR_CHANGES_ENV_CHILD", "1")
            .env("GIT_DIR", foreign.cwd().join(".git"))
            .env("GIT_WORK_TREE", foreign.cwd())
            .env("GIT_INDEX_FILE", foreign.cwd().join(".git/index"))
            .output()
            .expect("run child fixture test");
        assert!(
            output.status.success(),
            "child fixture test failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let after = fs::read(&foreign_config).expect("read parent foreign config after child");
        assert_eq!(
            before, after,
            "child fixture git wrote into the parent's foreign repository"
        );
    }

    #[test]
    fn unborn_branch_staged_changes_are_diffable() {
        let repo = TempRepo::new("unborn");
        init_repo(repo.cwd());
        fs::write(repo.cwd().join("first.txt"), "hello\n").expect("write first");
        git(repo.cwd(), &["add", "first.txt"]);
        let (conn, thread_id, run_id) = setup_db(&repo);
        let result = super::execute(&conn, &fields(&thread_id, &run_id)).expect("inspect unborn");
        assert_eq!(result["branch"]["unborn"], true);
        assert_eq!(result["branch"]["name"], "main");
        assert_eq!(result["branch"]["oid"], Value::Null);
        let staged = result["staged"].as_array().expect("staged");
        assert_eq!(staged[0]["path"], "first.txt");
        assert_eq!(staged[0]["code"], "A");
        let diff_text = text(&result["diff"]["staged"], "text");
        assert!(diff_text.contains("+hello"));
    }

    #[test]
    fn output_is_bounded_and_truncated_for_large_changes() {
        let repo = TempRepo::new("bounded");
        init_repo(repo.cwd());
        let old_lines: String = (0..1500)
            .map(|line| format!("old line {line:05}\n"))
            .collect();
        let new_lines: String = (0..1500)
            .map(|line| format!("new line {line:05}\n"))
            .collect();
        fs::write(repo.cwd().join("big-unstaged.txt"), &old_lines).expect("write old unstaged");
        fs::write(repo.cwd().join("big-staged.txt"), &old_lines).expect("write old staged");
        commit_all(repo.cwd(), "init big");

        fs::write(repo.cwd().join("big-unstaged.txt"), &new_lines).expect("write new unstaged");
        fs::write(repo.cwd().join("big-staged.txt"), &new_lines).expect("write new staged");
        git(repo.cwd(), &["add", "big-staged.txt"]);
        for index in 0..(MAX_LIST_ENTRIES + 5) {
            fs::write(repo.cwd().join(format!("untracked-{index:03}.txt")), "x\n")
                .expect("write untracked");
        }

        let (conn, thread_id, run_id) = setup_db(&repo);
        let result = super::execute(&conn, &fields(&thread_id, &run_id)).expect("inspect bounded");
        let staged_diff = &result["diff"]["staged"];
        let unstaged_diff = &result["diff"]["unstaged"];
        assert_eq!(staged_diff["truncated"], true);
        assert_eq!(unstaged_diff["truncated"], true);
        assert_eq!(result["truncated"]["diff_staged"], true);
        assert_eq!(result["truncated"]["diff_unstaged"], true);
        let staged_text = text(staged_diff, "text");
        let unstaged_text = text(unstaged_diff, "text");
        assert!(staged_text.len() <= MAX_DIFF_BYTES);
        assert!(unstaged_text.len() <= MAX_DIFF_BYTES);
        assert!(staged_text.starts_with("diff --git a/big-staged.txt"));
        assert!(unstaged_text.starts_with("diff --git a/big-unstaged.txt"));

        let untracked = result["untracked"].as_array().expect("untracked");
        assert_eq!(untracked.len(), MAX_LIST_ENTRIES);
        assert_eq!(result["untracked_total"], json!(MAX_LIST_ENTRIES + 5));
        assert_eq!(result["truncated"]["untracked"], true);

        let serialized = serde_json::to_vec(&result).expect("serialize result");
        assert!(
            serialized.len() <= 256 * 1024,
            "response grew to {} bytes",
            serialized.len()
        );
    }

    #[test]
    fn parser_handles_headers_types_conflicts_and_partial_records() {
        let input = concat!(
            "# branch.oid abc123\0",
            "# branch.head (detached)\0",
            "# branch.upstream origin/main\0",
            "# branch.ab +2 -3\0",
            "1 M. N... 100644 100644 100644 aaa bbb src/main.rs\0",
            "1 .D N... 100644 100644 100644 aaa bbb removed.rs\0",
            "1 MM N... 100644 100644 100644 aaa bbb both.rs\0",
            "2 R. N... 100644 100644 100644 aaa bbb R100 renamed.rs\0original.rs\0",
            "? untracked file.txt\0",
            "u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.rs\0",
            "! ignored.txt\0",
        );
        let parsed = parse_status(input.as_bytes(), false);
        assert_eq!(parsed.branch.oid.as_deref(), Some("abc123"));
        assert!(parsed.branch.detached);
        assert_eq!(parsed.branch.upstream.as_deref(), Some("origin/main"));
        assert_eq!(parsed.branch.ahead, Some(2));
        assert_eq!(parsed.branch.behind, Some(3));
        assert_eq!(parsed.staged_total, 4);
        assert_eq!(parsed.unstaged_total, 3);
        assert_eq!(parsed.untracked_total, 1);
        assert_eq!(parsed.untracked, vec!["untracked file.txt"]);
        assert!(parsed
            .staged
            .iter()
            .any(|entry| entry["path"] == "src/main.rs" && entry["code"] == "M"));
        assert!(parsed
            .unstaged
            .iter()
            .any(|entry| entry["path"] == "removed.rs" && entry["code"] == "D"));
        assert!(parsed
            .unstaged
            .iter()
            .any(|entry| entry["path"] == "both.rs" && entry["code"] == "M"));
        assert!(parsed
            .staged
            .iter()
            .any(|entry| entry["path"] == "renamed.rs" && entry["code"] == "R"));
        assert!(!parsed
            .staged
            .iter()
            .any(|entry| entry["path"] == "original.rs"));
        assert!(parsed
            .staged
            .iter()
            .any(|entry| entry["path"] == "conflict.rs" && entry["code"] == "U"));
        assert!(parsed
            .unstaged
            .iter()
            .any(|entry| entry["path"] == "conflict.rs" && entry["code"] == "U"));
        assert!(!parsed
            .staged
            .iter()
            .any(|entry| entry["path"] == "ignored.txt"));

        let unborn = parse_status(b"# branch.oid (initial)\0# branch.head main\0", false);
        assert!(unborn.branch.unborn);
        assert_eq!(unborn.branch.name.as_deref(), Some("main"));
        assert_eq!(unborn.branch.oid, None);

        assert_eq!(nul_records(b"a\0b"), vec![&b"a"[..]]);
        assert_eq!(nul_records(b"a\0b\0"), vec![&b"a"[..], &b"b"[..]]);
        assert_eq!(display_path("line\nbreak"), "line\\nbreak");
        assert_eq!(bounded_text(b"hello", 10), ("hello".to_owned(), false));
        assert_eq!(bounded_text(b"hello", 4), ("hell".to_owned(), true));
        assert_eq!(bounded_text("héllo".as_bytes(), 2), ("h".to_owned(), true));
    }

    #[test]
    fn truncated_read_marks_lists_and_drops_partial_tail() {
        let input = concat!(
            "# branch.head main\0",
            "1 A. N... 100644 100644 100644 aaa bbb one.txt\0",
            "? two",
        );
        let parsed = parse_status(input.as_bytes(), true);
        assert!(parsed.read_truncated);
        assert_eq!(parsed.staged_total, 1);
        assert_eq!(parsed.untracked_total, 0);
        assert_eq!(parsed.branch.name.as_deref(), Some("main"));
    }
}
