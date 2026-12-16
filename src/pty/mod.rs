//! PTY proxy: owns the terminal, runs the shell inside a pty, and records one
//! session entry per command.
//!
//! Both sides speak VT. Unix uses a kernel pty. Windows opens a pseudoconsole
//! with no extra flags, so it is the same kind of byte pipe. The proxy copies
//! those bytes and slices commands on the OSC 133 markers the shell emits.

pub mod stream;

#[cfg(windows)]
mod conpty;

use anyhow::{Context, Result};
#[cfg(unix)]
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, IsTerminal, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use sivtr_core::session::{self, SessionEntry, SessionState};
use sivtr_core::workspace;

use stream::{CommandHint, Event, Stream};

/// How often the outer terminal size is compared against the pty's.
///
/// Polling instead of SIGWINCH keeps one code path for Unix and Windows and
/// leaves the shell's terminal state alone.
/// ponytail: resize lags by up to 100 ms; wire up SIGWINCH if anyone notices.
const RESIZE_POLL: Duration = Duration::from_millis(100);

/// Cap on captured output across all open nested blocks. A command that prints
/// without bound (`yes`) would otherwise grow the proxy heap until the OOM
/// killer steps in.
/// ponytail: keep the first 8 MiB; spill to a file per command if that bites.
const MAX_BLOCK_BYTES: usize = 8 * 1024 * 1024;

/// Cap on open blocks so a stream of unmatched `C` markers cannot grow the
/// stack without bound. Real shells nest a handful of levels at most.
const MAX_OPEN_BLOCKS: usize = 64;

/// Bound on journal metadata held in memory at once. Anything beyond this stays
/// in the journal on disk and is read on demand; entries are never evicted.
const MAX_BUFFERED_ENTRIES: usize = 256;

/// Compact consumed journal prefix only after this much has been read and it
/// makes up at least half the file, so compaction is amortized linear.
const COMPACT_THRESHOLD_BYTES: u64 = 16 * 1024;

/// Set on the child whenever it runs under the proxy, so shell rc guards stop
/// re-execing. Capture itself is gated on [`PROXY_ENV`].
pub const PROXIED_ENV: &str = "SIVTR_PTY_PROXIED";

/// Set on the child only when capture is on; the shell integration keys off it,
/// so a shell without a proxy pays nothing per prompt.
pub const PROXY_ENV: &str = "SIVTR_PTY_PROXY";

/// Metadata the shell hands over for one block.
///
/// Written by `sivtr pty-proxy report`, read by the proxy. Each call appends
/// one JSON line to the terminal's pending journal. Most shells append their
/// metadata immediately before their own `D` marker; fish 4's native markers
/// queue it at command start (`C`), so the journal records that timing too and
/// the proxy pairs nested starts and ends without relying on completion order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pending {
    pub command_id: Option<String>,
    pub prompt: String,
    pub command: String,
    pub cwd: Option<String>,
    /// The shell's block opens with the echoed input, because it can only emit
    /// `C` at the end of its prompt. Declared by PowerShell; the proxy then drops
    /// exactly that echo — continuation lines included — instead of guessing
    /// where the output starts.
    pub echoed_input: bool,
}

/// Where `report` leaves metadata for `terminal_id`.
pub fn pending_path(terminal_id: &str) -> PathBuf {
    workspace::home_dir()
        .join("pty")
        .join(format!("{terminal_id}.pending"))
}

/// Append one command's metadata to the terminal's pending journal.
pub fn append_pending(terminal_id: &str, pending: &Pending) -> Result<()> {
    append_pending_at_with_token(&pending_path(terminal_id), pending, false, None)
}

/// Append metadata tagged with the unique token its closing `D` marker carries.
///
/// The token is random and carries no command data. A `D` marker matches only
/// the entry with the same token, so a report whose closing marker was lost
/// cannot shift the next command's metadata.
pub fn append_pending_with_token(terminal_id: &str, pending: &Pending, token: &str) -> Result<()> {
    append_pending_at_with_token(&pending_path(terminal_id), pending, false, Some(token))
}

/// Append metadata that was queued at command start, before the shell emits
/// its own closing marker (fish 4 native OSC 133 markers).
pub fn append_pending_queued_at_start(terminal_id: &str, pending: &Pending) -> Result<()> {
    append_pending_at_with_token(&pending_path(terminal_id), pending, true, None)
}

#[derive(Debug, Serialize, Deserialize)]
struct JournalRecord {
    #[serde(flatten)]
    pending: Pending,
    #[serde(default, skip_serializing_if = "is_false")]
    queued_at_start: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    report_token: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug)]
struct QueuedPending {
    pending: Pending,
    queued_at_start: bool,
    report_token: Option<String>,
}

#[cfg(test)]
fn append_pending_at(path: &Path, pending: &Pending) -> Result<()> {
    append_pending_at_with(path, pending, false)
}

#[cfg(test)]
fn append_pending_at_with(path: &Path, pending: &Pending, queued_at_start: bool) -> Result<()> {
    append_pending_at_with_token(path, pending, queued_at_start, None)
}

fn append_pending_at_with_token(
    path: &Path,
    pending: &Pending,
    queued_at_start: bool,
    report_token: Option<&str>,
) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    let record = JournalRecord {
        pending: pending.clone(),
        queued_at_start,
        report_token: report_token.map(str::to_string),
    };
    let mut line = serde_json::to_vec(&record)?;
    line.push(b'\n');

    // Hold the owner lock shared while the journal is updated: pruning takes
    // it exclusive before removing another session's journal, so cleanup and
    // an in-flight append cannot race. The short-lived io lock serializes
    // appends and transactional compaction of the journal itself.
    let lock_path = owner_lock_path(path);
    let owner_guard = open_owner_lock(&lock_path)?;
    fs2::FileExt::lock_shared(&owner_guard)
        .with_context(|| format!("failed to lock {}", lock_path.display()))?;
    let result = with_io_lock(path, || append_locked(path, &line));
    let _ = fs2::FileExt::unlock(&owner_guard);
    result
}

fn with_io_lock<T>(path: &Path, action: impl FnOnce() -> Result<T>) -> Result<T> {
    let io_path = io_lock_path(path);
    let io_guard = open_owner_lock(&io_path)?;
    fs2::FileExt::lock_exclusive(&io_guard)
        .with_context(|| format!("failed to lock {}", io_path.display()))?;
    let result = action();
    let _ = fs2::FileExt::unlock(&io_guard);
    result
}

fn append_locked(path: &Path, line: &[u8]) -> Result<()> {
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("failed to open {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    append_locked_file(&mut file, path, line)
}

fn append_locked_file(file: &mut File, path: &Path, line: &[u8]) -> Result<()> {
    let len = file
        .metadata()
        .with_context(|| format!("failed to stat {}", path.display()))?
        .len();
    let complete_len = complete_prefix_len(file, path, len)?;
    if complete_len < len {
        // A writer killed or failed mid-line left a partial JSON tail. Drop
        // only that tail; every complete queued record before it survives.
        file.set_len(complete_len)
            .with_context(|| format!("failed to truncate {}", path.display()))?;
    }
    file.seek(SeekFrom::Start(complete_len))
        .with_context(|| format!("failed to seek {}", path.display()))?;
    write_pending_line(file, complete_len, path, |file| file.write_all(line))
}

/// Write one journal line, rolling back a partial write so the next append
/// starts from a complete record boundary.
fn write_pending_line(
    file: &mut File,
    complete_len: u64,
    path: &Path,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> Result<()> {
    match write(file) {
        Ok(()) => file
            .flush()
            .with_context(|| format!("failed to flush {}", path.display())),
        Err(error) => {
            if let Err(rollback) = file
                .set_len(complete_len)
                .and_then(|_| file.seek(SeekFrom::Start(complete_len)).map(|_| ()))
            {
                return Err(error).with_context(|| {
                    format!(
                        "failed to write {} (rollback failed: {rollback})",
                        path.display()
                    )
                });
            }
            Err(error).with_context(|| format!("failed to write {}", path.display()))
        }
    }
}

/// Byte offset just past the last newline, so everything before it is a
/// complete line. Scans backwards in bounded chunks so a large journal does
/// not have to be loaded into memory.
fn complete_prefix_len(file: &mut File, path: &Path, len: u64) -> Result<u64> {
    if len == 0 {
        return Ok(0);
    }
    let mut end = len;
    let mut chunk = [0u8; 8192];
    while end > 0 {
        let start = end.saturating_sub(chunk.len() as u64);
        let size = (end - start) as usize;
        file.seek(SeekFrom::Start(start))
            .with_context(|| format!("failed to seek {}", path.display()))?;
        file.read_exact(&mut chunk[..size])
            .with_context(|| format!("failed to read {}", path.display()))?;
        if let Some(position) = chunk[..size].iter().rposition(|&byte| byte == b'\n') {
            return Ok(start + position as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut sidecar = path.as_os_str().to_os_string();
    sidecar.push(suffix);
    PathBuf::from(sidecar)
}

fn owner_lock_path(path: &Path) -> PathBuf {
    sidecar_path(path, ".lock")
}

/// Short-lived lock serializing journal appends and transactional compaction.
/// It is not the journal itself, so compaction can swap the journal file while
/// every reader and writer opens the latest path under this lock.
fn io_lock_path(path: &Path) -> PathBuf {
    sidecar_path(path, ".io")
}

fn temp_journal_path(path: &Path) -> PathBuf {
    sidecar_path(path, ".tmp")
}

fn open_owner_lock(path: &Path) -> Result<File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(path)
        .with_context(|| format!("failed to open {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}

/// How long a leftover journal may sit on disk before a new proxy removes it.
///
/// A live session holds its owner lock and removes its own journal on exit;
/// only a proxy killed before that leaves one behind, and it holds plaintext
/// command metadata.
const STALE_PENDING_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn prune_stale_pending(dir: &Path, keep: &Path, now: SystemTime, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let expired = |modified: Option<SystemTime>| {
        modified.is_some_and(|modified| now.duration_since(modified).is_ok_and(|age| age > max_age))
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let is_journal = path.extension().and_then(|ext| ext.to_str()) == Some("pending");
        let is_sidecar_lock = name.ends_with(".pending.lock") || name.ends_with(".pending.io");
        let is_temp = name.ends_with(".pending.tmp");
        if !is_journal && !is_sidecar_lock && !is_temp {
            continue;
        }
        let modified = entry.metadata().and_then(|meta| meta.modified()).ok();
        if !expired(modified) {
            continue;
        }
        if is_sidecar_lock {
            // A lock whose journal is still present is handled with that
            // journal (and may belong to a live session); only prune orphan
            // lock files left behind by an interrupted cleanup.
            let journal = path.with_extension("");
            if journal == keep || journal.exists() {
                continue;
            }
            prune_stale_lock(&path, now, max_age);
            continue;
        }
        if is_temp {
            // Transactional compaction writes `<journal>.tmp`; a crashed
            // writer can leave it behind.
            let journal = path.with_extension("");
            if journal == keep {
                continue;
            }
            let _ = std::fs::remove_file(&path);
            continue;
        }

        // A live proxy holds the owner lock shared for its whole session, and
        // `append_pending_at_with` holds it shared while writing. Only take
        // the journal if we can acquire it exclusively (owner exited and no
        // writer is in flight), then re-check age under that lock.
        let lock_path = owner_lock_path(&path);
        let Ok(lock_file) = open_owner_lock(&lock_path) else {
            continue;
        };
        if fs2::FileExt::try_lock_exclusive(&lock_file).is_err() {
            continue;
        }
        let stale = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok()
            .is_some_and(|modified| now.duration_since(modified).is_ok_and(|age| age > max_age));
        let io_path = io_lock_path(&path);
        if stale {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(&lock_path);
            let _ = std::fs::remove_file(&io_path);
            let _ = std::fs::remove_file(temp_journal_path(&path));
        }
        let _ = fs2::FileExt::unlock(&lock_file);
        drop(lock_file);
        if stale {
            let _ = std::fs::remove_file(lock_path);
            let _ = std::fs::remove_file(io_path);
        }
    }
}

fn prune_stale_lock(path: &Path, now: SystemTime, max_age: Duration) {
    let Ok(lock_file) = OpenOptions::new().read(true).write(true).open(path) else {
        return;
    };
    let mut remove = false;
    if fs2::FileExt::try_lock_exclusive(&lock_file).is_ok() {
        let still_stale = std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .is_some_and(|modified| now.duration_since(modified).is_ok_and(|age| age > max_age));
        if still_stale {
            let _ = std::fs::remove_file(path);
            remove = true;
        }
        let _ = fs2::FileExt::unlock(&lock_file);
    }
    drop(lock_file);
    if remove {
        let _ = std::fs::remove_file(path);
    }
}

/// Reads pending metadata one line at a time in the order the shell appended it.
///
/// Producers append under an exclusive lock and the single consumer reads under
/// the same lock with a logical byte cursor. Consumed bytes are compacted out
/// in batches; a failed compaction keeps the cursor and unread bytes intact and
/// never blocks matching.
struct PendingQueue {
    path: PathBuf,
    /// Shared owner lock held for the proxy session's lifetime.
    owner: Option<File>,
    /// Logical read cursor: bytes before this offset have been consumed.
    cursor: u64,
    /// First deferred maintenance failure (compaction/clear), surfaced to the
    /// recorder for diagnostics without failing the read that hit it.
    error: Option<anyhow::Error>,
}

struct DiskTake {
    target: QueuedPending,
    /// Earlier tokenized entries skipped as stale (their `D` was lost).
    stale: usize,
    /// Skipped non-stale entries that must stay available for later matching.
    preserved: Vec<QueuedPending>,
}

impl PendingQueue {
    fn new(path: PathBuf) -> Self {
        let owner = open_owner_lock(&owner_lock_path(&path))
            .ok()
            .and_then(|file| match fs2::FileExt::lock_shared(&file) {
                Ok(()) => Some(file),
                Err(_) => None,
            });
        // Only prune when our own liveness is protected by the owner lock.
        if owner.is_some() {
            if let Some(dir) = path.parent() {
                prune_stale_pending(dir, &path, SystemTime::now(), STALE_PENDING_AGE);
            }
        }
        Self {
            path,
            owner,
            cursor: 0,
            error: None,
        }
    }

    #[cfg(test)]
    fn next(&mut self) -> Result<Option<Pending>> {
        Ok(self.next_queued()?.map(|entry| entry.pending))
    }

    fn next_queued(&mut self) -> Result<Option<QueuedPending>> {
        let path = self.path.clone();
        with_io_lock(&path, || self.next_locked())
    }

    fn next_locked(&mut self) -> Result<Option<QueuedPending>> {
        let mut file = match OpenOptions::new().read(true).write(true).open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to open {}", self.path.display()));
            }
        };
        let len = file
            .metadata()
            .with_context(|| format!("failed to stat {}", self.path.display()))?
            .len();
        if self.cursor >= len {
            if len > 0 || self.cursor > 0 {
                self.maintain_after_advance(file, len);
            }
            return Ok(None);
        }
        file.seek(SeekFrom::Start(self.cursor))
            .with_context(|| format!("failed to seek {}", self.path.display()))?;
        let mut line = Vec::new();
        let read = {
            let mut reader = BufReader::new(&mut file);
            reader
                .read_until(b'\n', &mut line)
                .with_context(|| format!("failed to read {}", self.path.display()))?
        };
        if read == 0 {
            return Ok(None);
        }
        if line.last() != Some(&b'\n') {
            // A writer that is still mid-append cannot yet have followed its
            // metadata with `D`; leave the partial tail for a later read.
            return Ok(None);
        }
        let line_end = self.cursor + read as u64;
        self.cursor = line_end;
        self.maintain_after_advance(file, len);
        let record: JournalRecord =
            serde_json::from_slice(&line[..line.len() - 1]).context("invalid pending metadata")?;
        Ok(Some(QueuedPending {
            pending: record.pending,
            queued_at_start: record.queued_at_start,
            report_token: record.report_token,
        }))
    }

    /// Scan unread journal lines in order for the first `is_target` entry.
    ///
    /// Earlier stale entries are counted and dropped; earlier preserved entries
    /// are returned so the caller can keep them in memory. While scanning, the
    /// cursor and file are untouched until a target is found, so an unknown
    /// token never discards or rewinds anything.
    fn take_matching<F, S>(&mut self, is_target: F, is_stale: S) -> Result<Option<DiskTake>>
    where
        F: Fn(&QueuedPending) -> bool,
        S: Fn(&QueuedPending) -> bool,
    {
        let path = self.path.clone();
        with_io_lock(&path, || self.take_matching_locked(&is_target, &is_stale))
    }

    fn take_matching_locked(
        &mut self,
        is_target: &dyn Fn(&QueuedPending) -> bool,
        is_stale: &dyn Fn(&QueuedPending) -> bool,
    ) -> Result<Option<DiskTake>> {
        let mut file = match OpenOptions::new().read(true).write(true).open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to open {}", self.path.display()));
            }
        };
        let len = file
            .metadata()
            .with_context(|| format!("failed to stat {}", self.path.display()))?
            .len();
        if self.cursor >= len {
            if len > 0 || self.cursor > 0 {
                self.maintain_after_advance(file, len);
            }
            return Ok(None);
        }
        file.seek(SeekFrom::Start(self.cursor))
            .with_context(|| format!("failed to seek {}", self.path.display()))?;
        let mut offset = self.cursor;
        let mut stale = 0usize;
        let mut preserved = Vec::new();
        let mut target: Option<(QueuedPending, u64)> = None;
        let mut line = Vec::new();
        {
            let mut reader = BufReader::new(&mut file);
            loop {
                line.clear();
                let read = reader
                    .read_until(b'\n', &mut line)
                    .with_context(|| format!("failed to read {}", self.path.display()))?;
                if read == 0 {
                    break;
                }
                if line.last() != Some(&b'\n') {
                    break;
                }
                offset += read as u64;
                let record: JournalRecord = serde_json::from_slice(&line[..line.len() - 1])
                    .context("invalid pending metadata")?;
                let entry = QueuedPending {
                    pending: record.pending,
                    queued_at_start: record.queued_at_start,
                    report_token: record.report_token,
                };
                if is_target(&entry) {
                    target = Some((entry, offset));
                    break;
                }
                if is_stale(&entry) {
                    stale += 1;
                } else {
                    preserved.push(entry);
                }
            }
        }
        let Some((target, new_cursor)) = target else {
            return Ok(None);
        };
        self.cursor = new_cursor;
        self.maintain_after_advance(file, len);
        Ok(Some(DiskTake {
            target,
            stale,
            preserved,
        }))
    }

    /// Compact or clear consumed bytes after the logical cursor moved.
    ///
    /// Maintenance is best-effort: failures are recorded for diagnostics and
    /// the cursor stays where it is, so matching never depends on it.
    fn maintain_after_advance(&mut self, mut file: File, len: u64) {
        if self.cursor >= len {
            if len == 0 {
                self.cursor = 0;
                return;
            }
            match file.set_len(0) {
                Ok(()) => self.cursor = 0,
                Err(error) => self.record_error(
                    anyhow::Error::new(error)
                        .context(format!("failed to clear {}", self.path.display())),
                ),
            }
            return;
        }
        if self.cursor < COMPACT_THRESHOLD_BYTES || self.cursor.saturating_mul(2) < len {
            return;
        }
        let temp_path = temp_journal_path(&self.path);
        let rest_len = len - self.cursor;
        let result = rewrite_journal_rest(
            &mut file,
            &temp_path,
            &self.path,
            self.cursor,
            rest_len,
            &mut |temp, chunk| temp.write_all(chunk),
        );
        drop(file);
        match result.and_then(|_| commit_journal_rewrite(&temp_path, &self.path)) {
            Ok(()) => self.cursor = 0,
            Err(error) => {
                self.record_error(error.context("failed to compact pending journal"));
            }
        }
    }

    fn record_error(&mut self, error: anyhow::Error) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    fn take_error(&mut self) -> Option<anyhow::Error> {
        self.error.take()
    }
}

/// Copy the unread journal tail into a temporary file. On any failure the
/// temporary file is removed and the original journal is left untouched.
fn rewrite_journal_rest(
    source: &mut File,
    temp_path: &Path,
    path: &Path,
    rest_start: u64,
    rest_len: u64,
    write: &mut dyn FnMut(&mut File, &[u8]) -> std::io::Result<()>,
) -> Result<()> {
    let result = (|| -> Result<()> {
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut temp = options
            .open(temp_path)
            .with_context(|| format!("failed to create {}", temp_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(temp_path, std::fs::Permissions::from_mode(0o600));
        }
        let mut chunk = [0u8; 8192];
        let mut copied = 0u64;
        while copied < rest_len {
            let size = (rest_len - copied).min(chunk.len() as u64) as usize;
            source
                .seek(SeekFrom::Start(rest_start + copied))
                .with_context(|| format!("failed to seek {}", path.display()))?;
            source
                .read_exact(&mut chunk[..size])
                .with_context(|| format!("failed to read {}", path.display()))?;
            write(&mut temp, &chunk[..size])
                .with_context(|| format!("failed to rewrite {}", path.display()))?;
            copied += size as u64;
        }
        temp.flush()
            .with_context(|| format!("failed to flush {}", temp_path.display()))?;
        temp.sync_all()
            .with_context(|| format!("failed to sync {}", temp_path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp_path);
    }
    result
}

fn commit_journal_rewrite(temp_path: &Path, path: &Path) -> Result<()> {
    match std::fs::rename(temp_path, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(temp_path);
            Err(error).with_context(|| format!("failed to replace {}", path.display()))
        }
    }
}

impl Drop for PendingQueue {
    fn drop(&mut self) {
        // Cleanup only when this queue owns its liveness lock; a queue that
        // failed to acquire it must not unlink another session's files.
        if self.owner.is_none() {
            return;
        }
        let lock_path = owner_lock_path(&self.path);
        let io_path = io_lock_path(&self.path);
        let io_guard = open_owner_lock(&io_path).ok();
        if let Some(guard) = &io_guard {
            let _ = fs2::FileExt::lock_exclusive(guard);
        }
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(temp_journal_path(&self.path));
        // Unlink while still locked, then retry after release for platforms
        // that refuse to delete an open file. The plaintext journal is gone
        // before any lock is released.
        let _ = std::fs::remove_file(&io_path);
        let _ = std::fs::remove_file(&lock_path);
        if let Some(guard) = &io_guard {
            let _ = fs2::FileExt::unlock(guard);
        }
        drop(io_guard);
        let _ = std::fs::remove_file(io_path);
        self.owner.take();
        let _ = std::fs::remove_file(lock_path);
    }
}

/// One open command block: its captured output and its paired metadata.
///
/// A single stack owns both so marker order, output slicing and metadata
/// pairing can never drift apart (for example when a lost `D` leaks a report
/// block and a later marker closes the wrong block).
struct OpenBlock {
    bytes: Vec<u8>,
    sealed: bool,
    started: Instant,
    hint: Option<CommandHint>,
    metadata: Option<Pending>,
}

/// A finished block that matched its metadata.
struct FinishedCommand {
    metadata: Pending,
    output: Vec<u8>,
    exit_code: Option<i32>,
    duration_ms: Option<u64>,
}

/// Parses terminal bytes into open blocks and pairs them with queued metadata.
struct Capture {
    stream: Stream,
    queue: PendingQueue,
    /// Metadata read from the journal but not consumed yet (bounded).
    buffered: VecDeque<QueuedPending>,
    blocks: Vec<OpenBlock>,
    /// Sum of captured output bytes across all open blocks, capped at
    /// [`MAX_BLOCK_BYTES`].
    output_bytes: usize,
    /// Start markers ignored because [`MAX_OPEN_BLOCKS`] was already reached.
    /// Their matching end markers must be ignored too.
    ignored_starts: usize,
    error: Option<anyhow::Error>,
}

impl Capture {
    fn new(path: PathBuf) -> Self {
        Self {
            stream: Stream::default(),
            queue: PendingQueue::new(path),
            buffered: VecDeque::new(),
            blocks: Vec::new(),
            output_bytes: 0,
            ignored_starts: 0,
            error: None,
        }
    }

    /// Feed one pty chunk; returns commands whose closing marker arrived.
    fn feed(&mut self, bytes: &[u8]) -> Vec<FinishedCommand> {
        let events = self.stream.push(bytes);
        let mut finished = Vec::new();
        for event in events {
            match event {
                Event::Output(output) => self.output(&output),
                Event::CommandStart { hint } => self.start(hint),
                Event::CommandEnd { exit_code, token } => {
                    if let Some(command) = self.finish(exit_code, token.as_deref()) {
                        finished.push(command);
                    }
                }
            }
        }
        finished
    }

    fn start(&mut self, hint: Option<CommandHint>) {
        if self.blocks.len() >= MAX_OPEN_BLOCKS {
            // No block was opened, so no event or hint may be emitted; its
            // matching end marker is ignored in `finish`.
            self.ignored_starts = self.ignored_starts.saturating_add(1);
            return;
        }
        self.blocks.push(OpenBlock {
            bytes: Vec::new(),
            sealed: false,
            started: Instant::now(),
            hint,
            metadata: None,
        });
        self.bind_native();
    }

    /// Copy output bytes into every open block within the shared budget.
    ///
    /// A block that cannot take a byte is sealed: later bytes never append to
    /// it even after a nested block closes and frees budget. Markers are not
    /// passed here, so an end marker can never seal a block that is merely at
    /// the budget limit; only lost output bytes do.
    fn output(&mut self, bytes: &[u8]) {
        if bytes.is_empty() || self.blocks.is_empty() {
            return;
        }
        let unsealed = self.blocks.iter().filter(|block| !block.sealed).count();
        if unsealed == 0 {
            return;
        }
        let needed = unsealed.saturating_mul(bytes.len());
        if self.output_bytes.saturating_add(needed) <= MAX_BLOCK_BYTES {
            for block in &mut self.blocks {
                if !block.sealed {
                    block.bytes.extend_from_slice(bytes);
                }
            }
            self.output_bytes += needed;
            return;
        }
        for &byte in bytes {
            let mut buffered = self.output_bytes;
            for block in &mut self.blocks {
                if block.sealed {
                    continue;
                }
                if buffered < MAX_BLOCK_BYTES {
                    block.bytes.push(byte);
                    buffered += 1;
                } else {
                    block.sealed = true;
                }
            }
            self.output_bytes = buffered;
        }
    }

    fn finish(&mut self, exit_code: Option<i32>, token: Option<&str>) -> Option<FinishedCommand> {
        if self.ignored_starts > 0 {
            self.ignored_starts -= 1;
            return None;
        }
        self.bind_native();
        let Some(mut block) = self.blocks.pop() else {
            // A `D` without an open block can still carry report metadata: a
            // report-based shell writes one line right before every `D`. With
            // a token, consume exactly that entry so a lost marker cannot
            // shift the next command. Legacy entries fall back to FIFO.
            match token {
                Some(token) => {
                    let _ = self.take_token_match(token);
                }
                None => {
                    let _ = self.take_legacy(false);
                }
            }
            return None;
        };
        self.output_bytes = self.output_bytes.saturating_sub(block.bytes.len());
        let duration_ms = Some(block.started.elapsed().as_millis() as u64);
        let metadata = match block.metadata.take() {
            Some(metadata) => metadata,
            // A native block matches its own queued metadata; if that line is
            // missing, leave the remaining entries for their own blocks.
            None if block.hint.is_some() => return None,
            None => match token {
                Some(token) => {
                    let (entry, stale) = self.take_token_match(token)?;
                    self.discard_leaked_blocks(stale);
                    entry.pending
                }
                None => self.take_legacy(true)?.pending,
            },
        };
        Some(FinishedCommand {
            metadata,
            output: block.bytes,
            exit_code,
            duration_ms,
        })
    }

    /// Drop report-style blocks whose metadata was orphaned by a lost `D`.
    /// Native blocks keep their command hint and are never discarded here.
    fn discard_leaked_blocks(&mut self, count: usize) {
        for _ in 0..count {
            match self.blocks.last() {
                Some(block) if block.hint.is_none() => {
                    if let Some(block) = self.blocks.pop() {
                        self.output_bytes = self.output_bytes.saturating_sub(block.bytes.len());
                    }
                }
                _ => break,
            }
        }
    }

    /// Consume the report entry with exactly `token`. Earlier tokenized entries
    /// belong to completed reports whose own `D` was lost (their `D` would have
    /// arrived before this one); drop them and report how many blocks they
    /// left open. If the token is not found, nothing is consumed or dropped.
    fn take_token_match(&mut self, token: &str) -> Option<(QueuedPending, usize)> {
        if let Some(mut index) = self.buffered.iter().position(|entry| {
            !entry.queued_at_start && entry.report_token.as_deref() == Some(token)
        }) {
            let mut stale = 0;
            let mut position = 0;
            while position < index {
                let stale_token = !self.buffered[position].queued_at_start
                    && self.buffered[position].report_token.is_some();
                if stale_token {
                    let _ = self.buffered.remove(position);
                    index -= 1;
                    stale += 1;
                } else {
                    position += 1;
                }
            }
            let entry = self.buffered.remove(index)?;
            return Some((entry, stale));
        }
        let result = self.queue.take_matching(
            |entry| !entry.queued_at_start && entry.report_token.as_deref() == Some(token),
            |entry| !entry.queued_at_start && entry.report_token.is_some(),
        );
        match result {
            Ok(Some(take)) => {
                // Buffered metadata precedes the disk cursor, so its tokenized
                // entries are stale too once a later token matched.
                let mut stale = take.stale;
                let mut position = 0;
                while position < self.buffered.len() {
                    let stale_token = !self.buffered[position].queued_at_start
                        && self.buffered[position].report_token.is_some();
                    if stale_token {
                        self.buffered.remove(position);
                        stale += 1;
                    } else {
                        position += 1;
                    }
                }
                for entry in take.preserved {
                    self.buffered.push_back(entry);
                }
                Some((take.target, stale))
            }
            Ok(None) => None,
            Err(error) => {
                self.set_error(error);
                None
            }
        }
    }

    /// Take the first legacy (untokenized) entry matching `predicate`, searching
    /// buffered entries first and then the unread journal on disk.
    fn take_legacy(&mut self, allow_fallback: bool) -> Option<QueuedPending> {
        if let Some(entry) = self
            .take_legacy_matching(|entry| !entry.queued_at_start && entry.report_token.is_none())
        {
            return Some(entry);
        }
        if allow_fallback {
            return self.take_legacy_matching(|entry| entry.report_token.is_none());
        }
        None
    }

    fn take_legacy_matching(
        &mut self,
        predicate: impl Fn(&QueuedPending) -> bool,
    ) -> Option<QueuedPending> {
        if let Some(index) = self.buffered.iter().position(&predicate) {
            return self.buffered.remove(index);
        }
        match self.queue.take_matching(&predicate, |_| false) {
            Ok(Some(take)) => {
                for entry in take.preserved {
                    self.buffered.push_back(entry);
                }
                Some(take.target)
            }
            Ok(None) => None,
            Err(error) => {
                self.set_error(error);
                None
            }
        }
    }

    #[cfg(test)]
    fn drain(&mut self) {
        self.refill();
    }

    /// Read new journal entries into the bounded in-memory buffer. Stops at the
    /// bound instead of evicting anything; the rest stays on disk.
    fn refill(&mut self) {
        while self.buffered.len() < MAX_BUFFERED_ENTRIES {
            match self.queue.next_queued() {
                Ok(Some(entry)) => self.buffered.push_back(entry),
                Ok(None) => break,
                Err(error) => {
                    self.set_error(error);
                    break;
                }
            }
        }
    }

    fn bind_native(&mut self) {
        self.bind_native_from_buffer();
        if self
            .blocks
            .iter()
            .any(|block| block.hint.is_some() && block.metadata.is_none())
        {
            self.refill();
            self.bind_native_from_buffer();
        }
    }

    fn bind_native_from_buffer(&mut self) {
        for index in 0..self.blocks.len() {
            let Some(hint) = self.blocks[index].hint.clone() else {
                continue;
            };
            if self.blocks[index].metadata.is_some() {
                continue;
            }
            let position = self
                .buffered
                .iter()
                .position(|entry| {
                    entry.report_token.is_none()
                        && entry.queued_at_start
                        && hint.matches(&entry.pending.command)
                })
                // Older journal lines (and tests seeding the public journal API)
                // may not carry the timing flag; the command hint still binds.
                .or_else(|| {
                    self.buffered.iter().position(|entry| {
                        entry.report_token.is_none() && hint.matches(&entry.pending.command)
                    })
                });
            let Some(position) = position else {
                continue;
            };
            if let Some(entry) = self.buffered.remove(position) {
                self.blocks[index].metadata = Some(entry.pending);
            }
        }
    }

    fn take_error(&mut self) -> Option<anyhow::Error> {
        self.error.take().or_else(|| self.queue.take_error())
    }

    fn set_error(&mut self, error: anyhow::Error) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }
}

struct Opened {
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    resize: Box<dyn FnMut(u16, u16) + Send>,
    wait: Box<dyn FnOnce() -> Result<i32> + Send>,
    /// Last owner of the Windows pseudoconsole. Dropped after the child has
    /// exited so the output pipe reaches EOF. Unix closes the pty by dropping
    /// the master inside `resize`.
    close: Option<Box<dyn Send>>,
}

/// Run `program` inside a pty until it exits, returning its exit code.
pub fn run(program: &str, args: &[String]) -> Result<i32> {
    // Inherited by the child, so everything in the session agrees on one log.
    let id = workspace::new_terminal_id();
    let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
    // Take the terminal before spawning anything: failing here must not leave a
    // shell running in a pty that nobody drains.
    let restore = RawMode::enable().context("failed to put the terminal in raw mode")?;
    let opened = open_pty(program, args, cols, rows, &id)?;
    let writer = Arc::new(Mutex::new(opened.writer));
    let stop = Arc::new(AtomicBool::new(false));
    let resizer = spawn_resizer(Arc::clone(&stop), opened.resize);
    let output = std::thread::spawn(move || pump(opened.reader, id));
    spawn_input(writer);

    let exit_code = (opened.wait)();
    // Stop resizing, then close the pty, then drain the last output. Closing
    // is what makes the reader see EOF.
    stop.store(true, Ordering::Relaxed);
    let _ = resizer.join();
    drop(opened.close);
    let outcome = output.join().unwrap_or_else(|_| Ok(()));
    let exit_code = exit_code.context("failed to wait for the shell")?;
    drop(restore);

    if let Err(error) = outcome {
        eprintln!("sivtr: pty-proxy capture stopped: {error:#}");
    }
    Ok(exit_code)
}

#[cfg(unix)]
fn open_pty(program: &str, args: &[String], cols: u16, rows: u16, id: &str) -> Result<Opened> {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .context("failed to open a pty")?;
    let mut command = CommandBuilder::new(program);
    command.args(args);
    // portable-pty falls back to `$HOME` when no cwd is given, which would drop
    // the shell into the wrong directory and resolve the wrong workspace.
    command.cwd(std::env::current_dir().context("failed to resolve the current directory")?);
    command.env(PROXIED_ENV, "1");
    command.env(PROXY_ENV, "1");
    command.env("SIVTR_TERMINAL_ID", id);
    let mut child = pair
        .slave
        .spawn_command(command)
        .with_context(|| format!("failed to start {program} in a pty"))?;
    let reader = pair.master.try_clone_reader().context("pty reader")?;
    let writer = pair.master.take_writer().context("pty writer")?;
    // Closing our copy of the slave is what lets the reader see EOF once the
    // child exits; holding it open would hang the reader thread forever.
    drop(pair.slave);
    let master = pair.master;
    Ok(Opened {
        reader,
        writer,
        resize: Box::new(move |cols, rows| {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }),
        wait: Box::new(move || Ok(child.wait()?.exit_code() as i32)),
        close: None,
    })
}

#[cfg(windows)]
fn open_pty(program: &str, args: &[String], cols: u16, rows: u16, id: &str) -> Result<Opened> {
    let pty = conpty::ConPty::spawn(program, args, cols, rows, id)?;
    let waited = std::sync::Arc::clone(&pty.session);
    let resized = std::sync::Arc::clone(&pty.session);
    let closed = std::sync::Arc::clone(&pty.session);
    Ok(Opened {
        reader: Box::new(pty.output),
        writer: Box::new(pty.input),
        resize: Box::new(move |cols, rows| resized.resize(cols, rows)),
        wait: Box::new(move || waited.wait()),
        close: Some(Box::new(closed)),
    })
}

/// Forward everything the shell prints to the real terminal, recording blocks.
fn pump(mut reader: Box<dyn Read + Send>, terminal_id: String) -> Result<()> {
    let mut stdout = std::io::stdout();
    let mut recorder = Recorder::new(terminal_id);
    let mut chunk = [0u8; 8192];
    // A failed terminal write must not stop this read. Before Windows 11
    // 24H2, ClosePseudoConsole waits until the output pipe is drained.
    let mut forward_error = None;

    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if is_hangup(&error) => break,
            Err(error) => return Err(error).context("failed to read from the pty"),
        };
        if forward_error.is_none() {
            if let Err(error) = stdout
                .write_all(&chunk[..read])
                .and_then(|_| stdout.flush())
                .context("failed to write pty output")
            {
                forward_error = Some(error);
            }
        }
        recorder.feed(&chunk[..read]);
    }
    match forward_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Copy keystrokes to the pty unchanged.
///
/// The outer terminal already encoded the keys. Re-encoding them is what made
/// raw-mode programs (cmdc) see nothing. On Windows the console is put in VT
/// input mode first, so `ReadFile` yields the same byte stream Unix stdin has.
fn spawn_input(writer: Arc<Mutex<Box<dyn Write + Send>>>) {
    std::thread::spawn(move || {
        let _ = forward_input(&writer);
    });
}

fn forward_input(writer: &Mutex<Box<dyn Write + Send>>) -> std::io::Result<()> {
    let mut stdin = std::io::stdin();
    let mut chunk = [0u8; 8192];
    loop {
        let read = stdin.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        let mut input = writer.lock().unwrap_or_else(|poison| poison.into_inner());
        input.write_all(&chunk[..read])?;
        input.flush()?;
    }
}

/// Keep the pty sized to the real terminal.
fn spawn_resizer(
    stop: Arc<AtomicBool>,
    mut resize: Box<dyn FnMut(u16, u16) + Send>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut current = crossterm::terminal::size().unwrap_or((80, 24));
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(RESIZE_POLL);
            let Ok(size) = crossterm::terminal::size() else {
                continue;
            };
            if size == current {
                continue;
            }
            current = size;
            resize(size.0, size.1);
        }
    })
}

/// Turns finished blocks into session entries.
struct Recorder {
    terminal_id: String,
    state: SessionState,
    capture: Capture,
    /// Capture failures must not take the terminal down, but they must not be
    /// swallowed either — surface the first one and point at `sivtr doctor`.
    reported: bool,
}

impl Recorder {
    fn new(terminal_id: String) -> Self {
        let capture = Capture::new(pending_path(&terminal_id));
        Self {
            terminal_id,
            state: SessionState::default(),
            capture,
            reported: false,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for finished in self.capture.feed(bytes) {
            self.record(finished);
        }
        self.report_pending_error();
    }

    fn record(&mut self, finished: FinishedCommand) {
        let metadata = finished.metadata;
        if !should_record(
            &self.state,
            metadata.command_id.as_deref(),
            &metadata.command,
        ) {
            return;
        }

        let output = String::from_utf8_lossy(&finished.output);
        let output = if metadata.echoed_input {
            drop_echo(&output, &metadata.command)
        } else {
            output.as_ref()
        };
        let output = trim_trailing_mark(output, &metadata.prompt);
        match self.append(output, finished.exit_code, finished.duration_ms, &metadata) {
            Ok(()) => {
                self.state.last_command_id = metadata.command_id;
                self.state.last_command = Some(metadata.command);
            }
            Err(error) => self.report(error),
        }
    }

    fn report_pending_error(&mut self) {
        if let Some(error) = self.capture.take_error() {
            self.report(error);
        }
    }

    fn append(
        &self,
        output: &str,
        exit_code: Option<i32>,
        duration_ms: Option<u64>,
        metadata: &Pending,
    ) -> Result<()> {
        let cwd = metadata.cwd.as_deref().map(Path::new);
        let Some(path) = workspace::terminal_log_path_for(cwd, &self.terminal_id)? else {
            return Ok(());
        };
        let entry = SessionEntry::new(metadata.prompt.clone(), metadata.command.clone(), output)
            .with_metadata(
                metadata.cwd.clone(),
                Some(now_timestamp()),
                duration_ms,
                exit_code,
            );
        session::append_entry(&path, &entry)?;
        session::save_state(&path.with_extension("state"), &self.state)
    }

    fn report(&mut self, error: impl std::fmt::Display) {
        if self.reported {
            return;
        }
        self.reported = true;
        eprintln!("sivtr: pty-proxy could not record a command: {error:#}");
    }
}

/// Same rule the old flush path used: a command id already recorded came from
/// the shell re-running its prompt hook, not from new work.
fn should_record(state: &SessionState, command_id: Option<&str>, command: &str) -> bool {
    if command.trim().is_empty() {
        return false;
    }
    match command_id {
        Some(command_id) => state.last_command_id.as_deref() != Some(command_id),
        None => state.last_command.as_deref() != Some(command),
    }
}

/// Drop the echoed input that opens a PowerShell block.
///
/// The shell declares this (`echoed_input`), so nothing is guessed: the bytes
/// after `C` are exactly what the user typed, echoed back — as many lines as the
/// command has, continuation lines included — and the output starts after the
/// last of them.
fn drop_echo<'a>(output: &'a str, command: &str) -> &'a str {
    let mut rest = output;
    for _ in 0..command.lines().count().max(1) {
        match rest.find('\n') {
            Some(newline) => rest = &rest[newline + 1..],
            None => return "",
        }
    }
    rest
}

/// zsh draws its partial-line mark *before* it runs `precmd`, so the mark lands
/// inside the block, followed by the spaces and carriage returns zsh clears the
/// line with. Strip that tail only when it has exactly that shape: it carries
/// escape sequences, it ends with the clearing carriage return zsh always emits,
/// and what is left once the escapes are gone is the tail of the prompt.
///
/// The trailing carriage return is what separates the mark from a coloured
/// output line that happens to end in the prompt's last character.
fn trim_trailing_mark<'a>(output: &'a str, prompt: &str) -> &'a str {
    let head = output.rfind('\n').map_or(0, |at| at + 1);
    let fragment = &output[head..];
    if !fragment.contains('\x1b') || !fragment.ends_with('\r') {
        return output;
    }
    let marked = fragment.trim_end_matches([' ', '\r', '\t']);
    let plain = SessionEntry::new("", "", marked).output;
    if plain.is_empty() {
        return output;
    }
    if !SessionEntry::new(prompt, "", "")
        .prompt
        .trim_end()
        .ends_with(&plain)
    {
        return output;
    }
    match head {
        0 => "",
        head => &output[..head - 1],
    }
}

/// A pty reports "the child hung up" as `EIO` on Unix and a broken pipe on
/// Windows; neither is a capture failure.
fn is_hangup(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
    ) || error.raw_os_error() == Some(5) // EIO
}

fn now_timestamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Puts the terminal in raw mode and restores it on drop, panics included.
struct RawMode;

impl RawMode {
    fn enable() -> Result<Self> {
        if !std::io::stdin().is_terminal() {
            anyhow::bail!("stdin is not a terminal");
        }
        crossterm::terminal::enable_raw_mode()?;
        #[cfg(windows)]
        if let Err(error) = Self::enable_vt_input() {
            let _ = crossterm::terminal::disable_raw_mode();
            return Err(error);
        }
        Ok(Self)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

impl RawMode {
    #[cfg(windows)]
    fn enable_vt_input() -> Result<()> {
        use winapi::um::consoleapi::{GetConsoleMode, SetConsoleMode};
        use winapi::um::processenv::GetStdHandle;
        use winapi::um::winbase::STD_INPUT_HANDLE;
        use winapi::um::wincon::ENABLE_VIRTUAL_TERMINAL_INPUT;

        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        let mut mode = 0u32;
        if unsafe { GetConsoleMode(handle, &mut mode) } == 0 {
            anyhow::bail!("failed to read console input mode");
        }
        if unsafe { SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_INPUT) } == 0 {
            anyhow::bail!("failed to enable virtual terminal input");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        append_pending_at, append_pending_at_with, append_pending_at_with_token, drop_echo,
        io_lock_path, now_timestamp, owner_lock_path, pending_path, prune_stale_pending,
        rewrite_journal_rest, should_record, temp_journal_path, trim_trailing_mark,
        write_pending_line, Capture, CommandHint, Pending, PendingQueue, Recorder,
        COMPACT_THRESHOLD_BYTES, MAX_BLOCK_BYTES, MAX_BUFFERED_ENTRIES, MAX_OPEN_BLOCKS,
        STALE_PENDING_AGE,
    };
    use sivtr_core::session::{self, SessionEntry, SessionState};
    use sivtr_core::workspace;
    use std::fs::OpenOptions;
    use std::io::{Seek, SeekFrom, Write};
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime};

    fn hint(command: &str) -> CommandHint {
        CommandHint {
            command: command.as_bytes().to_vec(),
            truncated: false,
        }
    }

    fn temp_queue(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("sivtr-pty-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp queue dir");
        let path = root.join("pty_test.pending");
        (root, path)
    }

    fn pending(command: &str) -> Pending {
        Pending {
            command_id: Some(command.to_string()),
            prompt: String::new(),
            command: command.to_string(),
            cwd: None,
            echoed_input: false,
        }
    }

    /// Isolated SIVTR_HOME + tiny git repo marker for full-Recorder tests.
    struct RecorderFixture {
        root: PathBuf,
        repo: PathBuf,
        terminal_id: String,
        _env: crate::test_fixtures::EnvGuard,
    }

    impl RecorderFixture {
        fn new(name: &str) -> Self {
            let env = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
            let root =
                std::env::temp_dir().join(format!("sivtr-pty-rec-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let home = root.join("sivtr");
            let repo = root.join("repo");
            std::fs::create_dir_all(repo.join(".git")).expect("create repo marker");
            std::fs::create_dir_all(&home).expect("create home");
            std::env::set_var("SIVTR_HOME", &home);
            let terminal_id = format!("pty_test_{name}_{}", std::process::id());
            Self {
                root,
                repo,
                terminal_id,
                _env: env,
            }
        }

        fn pending_path(&self) -> PathBuf {
            pending_path(&self.terminal_id)
        }

        fn metadata(&self, command: &str, prompt: &str) -> Pending {
            Pending {
                command_id: Some(command.to_string()),
                prompt: prompt.to_string(),
                command: command.to_string(),
                cwd: Some(self.repo.to_string_lossy().to_string()),
                echoed_input: false,
            }
        }

        fn append(&self, metadata: &Pending, queued_at_start: bool, token: Option<&str>) {
            append_pending_at_with_token(&self.pending_path(), metadata, queued_at_start, token)
                .expect("append metadata");
        }

        fn recorder(&self) -> Recorder {
            Recorder::new(self.terminal_id.clone())
        }

        fn entries(&self) -> Vec<SessionEntry> {
            let path = workspace::terminal_log_path_for(Some(&self.repo), &self.terminal_id)
                .expect("log path")
                .expect("workspace log path");
            session::load_entries(&path)
                .expect("load session entries")
                .into_iter()
                .map(|loaded| loaded.entry)
                .collect()
        }
    }

    impl Drop for RecorderFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn collect_paired(capture: &mut Capture, bytes: &[u8]) -> Vec<(String, String, Option<i32>)> {
        collect_paired_chunks(capture, &[bytes])
    }

    fn collect_paired_chunks(
        capture: &mut Capture,
        chunks: &[&[u8]],
    ) -> Vec<(String, String, Option<i32>)> {
        let mut paired = Vec::new();
        for chunk in chunks {
            for finished in capture.feed(chunk) {
                paired.push((
                    finished.metadata.command,
                    String::from_utf8(finished.output).expect("utf8 output"),
                    finished.exit_code,
                ));
            }
        }
        paired
    }

    #[test]
    fn pending_journal_reads_backlogged_entries_in_order() {
        let (root, path) = temp_queue("backlog");
        for command in ["one", "two", "three"] {
            append_pending_at(&path, &pending(command)).expect("append metadata");
        }
        let mut queue = PendingQueue::new(path.clone());
        for command in ["one", "two", "three"] {
            let metadata = queue
                .next()
                .expect("read journal")
                .expect("queued metadata");
            assert_eq!(metadata.command, command);
        }
        assert!(queue.next().expect("read journal").is_none());
        drop(queue);
        assert!(
            !path.exists(),
            "the journal is removed with the proxy session"
        );
        assert!(
            !owner_lock_path(&path).exists(),
            "the owner lock is removed with the proxy session"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pending_journal_waits_for_a_complete_line() {
        let (root, path) = temp_queue("partial");
        append_pending_at(&path, &pending("one")).expect("append first");
        let second = serde_json::to_vec(&pending("two")).expect("encode second");
        let split = second.len() / 2;
        let mut partial = std::fs::read(&path).expect("read journal");
        partial.extend_from_slice(&second[..split]);
        std::fs::write(&path, partial).expect("write partial tail");

        let mut queue = PendingQueue::new(path.clone());
        let first = queue
            .next()
            .expect("read first")
            .expect("first is complete");
        assert_eq!(first.command, "one");
        assert!(
            queue.next().expect("read partial").is_none(),
            "a partial tail must not be consumed"
        );

        let mut file = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open tail");
        file.write_all(&second[split..]).expect("finish second");
        file.write_all(b"\n").expect("newline");
        let second = queue
            .next()
            .expect("read second")
            .expect("second is complete now");
        assert_eq!(second.command, "two");
        assert!(queue.next().expect("read end").is_none());
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pending_journal_handles_a_leading_partial_line() {
        let (root, path) = temp_queue("leading-partial");
        let encoded = serde_json::to_vec(&pending("first")).expect("encode");
        let split = encoded.len() / 2;
        std::fs::write(&path, &encoded[..split]).expect("write partial metadata");

        let mut queue = PendingQueue::new(path.clone());
        assert!(
            queue.next().expect("read partial").is_none(),
            "an incomplete line must not be consumed"
        );
        let mut file = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open journal");
        file.write_all(&encoded[split..]).expect("finish metadata");
        file.write_all(b"\n").expect("newline");

        let metadata = queue
            .next()
            .expect("read completed")
            .expect("metadata complete now");
        assert_eq!(metadata.command, "first");
        assert_eq!(std::fs::metadata(&path).expect("stat").len(), 0);
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn append_recovers_abandoned_partial_tail_and_keeps_complete_records() {
        let (root, path) = temp_queue("recover-tail");
        append_pending_at(&path, &pending("one")).expect("seed");
        let second = serde_json::to_vec(&pending("two")).expect("encode second");
        let mut raw = std::fs::read(&path).expect("read journal");
        raw.extend_from_slice(&second[..second.len() / 2]);
        std::fs::write(&path, raw).expect("simulate interrupted writer");

        append_pending_at(&path, &pending("three")).expect("append after partial tail");
        let mut queue = PendingQueue::new(path.clone());
        assert_eq!(queue.next().expect("read one").expect("one").command, "one");
        assert_eq!(
            queue.next().expect("read three").expect("three").command,
            "three"
        );
        assert!(queue.next().expect("read end").is_none());
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn failed_append_rolls_back_partial_line_without_breaking_later_commands() {
        let (root, path) = temp_queue("rollback");
        append_pending_at(&path, &pending("one")).expect("seed");
        let before = std::fs::read(&path).expect("read seed");

        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .expect("open journal");
        let start = file.metadata().expect("stat").len();
        file.seek(SeekFrom::Start(start)).expect("seek end");
        let result = write_pending_line(&mut file, start, &path, |file| {
            file.write_all(b"{\"command\":\"broken")?;
            Err(std::io::Error::other("simulated write failure"))
        });
        assert!(result.is_err(), "simulated failure must surface");
        drop(file);
        assert_eq!(
            std::fs::read(&path).expect("read journal"),
            before,
            "the partial write must be rolled back"
        );

        append_pending_at(&path, &pending("two")).expect("append after failure");
        let mut queue = PendingQueue::new(path.clone());
        assert_eq!(queue.next().expect("read one").expect("one").command, "one");
        assert_eq!(queue.next().expect("read two").expect("two").command, "two");
        assert!(queue.next().expect("read end").is_none());
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn failed_append_on_an_empty_journal_leaves_a_clean_file() {
        let (root, path) = temp_queue("rollback-empty");
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .expect("open journal");
        let result = write_pending_line(&mut file, 0, &path, |file| {
            file.write_all(b"{\"partial")?;
            Err(std::io::Error::other("simulated write failure"))
        });
        assert!(result.is_err());
        drop(file);
        assert_eq!(std::fs::metadata(&path).expect("stat").len(), 0);
        append_pending_at(&path, &pending("next")).expect("append after failure");
        let mut queue = PendingQueue::new(path.clone());
        assert_eq!(
            queue.next().expect("read").expect("metadata").command,
            "next"
        );
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pending_journal_compacts_consumed_lines_in_batches_and_clears_when_drained() {
        let (root, path) = temp_queue("compact");
        let commands: Vec<String> = (0..8)
            .map(|index| format!("cmd-{index} {}", "x".repeat(1500)))
            .collect();
        for command in &commands {
            append_pending_at(&path, &pending(command)).expect("append metadata");
        }
        let raw = std::fs::read(&path).expect("read journal");
        let initial_len = raw.len() as u64;
        let line_lens: Vec<u64> = raw
            .split_inclusive(|&byte| byte == b'\n')
            .map(|line| line.len() as u64)
            .collect();
        assert_eq!(line_lens.len(), commands.len());
        let mut queue = PendingQueue::new(path.clone());
        let mut compacted = false;
        let mut consumed = 0u64;
        for (index, expected) in commands.iter().enumerate() {
            let before = std::fs::metadata(&path).expect("stat").len();
            let metadata = queue.next().expect("read").expect("entry");
            assert_eq!(&metadata.command, expected);
            consumed += line_lens[index];
            let after = std::fs::metadata(&path).expect("stat").len();
            if index + 1 == commands.len() {
                assert_eq!(after, 0, "reading the last entry clears the journal");
                break;
            }
            if compacted {
                continue;
            }
            if consumed < COMPACT_THRESHOLD_BYTES || consumed.saturating_mul(2) < initial_len {
                assert_eq!(
                    after, before,
                    "reading below the batch threshold must not rewrite the journal"
                );
            } else {
                assert!(
                    after < before,
                    "consumed prefix must be compacted in one batch"
                );
                let text = std::fs::read_to_string(&path).expect("read compacted journal");
                assert!(!text.contains("cmd-0 "), "consumed records are removed");
                compacted = true;
            }
        }
        assert!(compacted, "large journal must compact in batches");
        assert_eq!(queue.cursor, 0);
        assert_eq!(
            std::fs::metadata(&path).expect("stat journal").len(),
            0,
            "consumed metadata must not linger in plaintext"
        );
        assert!(queue.next().expect("read end").is_none());
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pending_journal_survives_concurrent_appends_and_compaction() {
        let (root, path) = temp_queue("concurrent");
        append_pending_at(&path, &pending("seed")).expect("seed");
        let producer_path = path.clone();
        let producer = std::thread::spawn(move || {
            for index in 0..20 {
                append_pending_at(&producer_path, &pending(&format!("cmd-{index}")))
                    .expect("append metadata");
            }
        });
        let mut queue = PendingQueue::new(path);
        let mut seen = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while seen.len() < 21 && Instant::now() < deadline {
            if let Some(metadata) = queue.next().expect("read journal") {
                seen.push(metadata.command);
            } else {
                std::thread::yield_now();
            }
        }
        producer.join().expect("producer thread");
        assert_eq!(
            seen.len(),
            21,
            "all appended entries must survive: {seen:?}"
        );
        assert_eq!(seen[0], "seed");
        assert_eq!(seen[20], "cmd-19");
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_pending_journals_are_pruned() {
        let (root, keep) = temp_queue("stale");
        let old = root.join("old.pending");
        let fresh = root.join("fresh.pending");
        let unrelated = root.join("notes.txt");
        for path in [&keep, &old, &fresh, &unrelated] {
            append_pending_at(path, &pending("cmd")).expect("seed journal");
        }
        let now = SystemTime::now();
        let old_time = now
            .checked_sub(super::STALE_PENDING_AGE + Duration::from_secs(60))
            .expect("old timestamp");
        for path in [&old, &unrelated] {
            OpenOptions::new()
                .write(true)
                .open(path)
                .expect("open to age")
                .set_modified(old_time)
                .expect("age journal");
        }
        let queue = PendingQueue::new(keep.clone());
        assert!(!old.exists(), "stale journal must be removed");
        assert!(
            !owner_lock_path(&old).exists(),
            "a stale journal's owner lock must be removed with it"
        );
        assert!(keep.exists(), "the active journal must be kept");
        assert!(
            owner_lock_path(&keep).exists(),
            "the active journal's owner lock must be kept"
        );
        assert!(fresh.exists(), "a recent journal must be kept");
        assert!(unrelated.exists(), "non-journal files must be left alone");
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_orphan_owner_locks_are_pruned() {
        let (root, keep) = temp_queue("orphan-lock");
        append_pending_at(&keep, &pending("active")).expect("seed active journal");
        let orphan = root.join("gone.pending.lock");
        let fresh = root.join("fresh.pending.lock");
        for path in [&orphan, &fresh] {
            std::fs::write(path, b"").expect("seed lock file");
        }
        let old_time = SystemTime::now()
            .checked_sub(STALE_PENDING_AGE + Duration::from_secs(60))
            .expect("old timestamp");
        OpenOptions::new()
            .write(true)
            .open(&orphan)
            .expect("open orphan lock")
            .set_modified(old_time)
            .expect("age orphan lock");

        let queue = PendingQueue::new(keep.clone());
        assert!(
            !orphan.exists(),
            "an old owner lock with no journal must be removed"
        );
        assert!(fresh.exists(), "a recent lock must be kept");
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_pruning_keeps_journals_of_active_sessions() {
        let (root, active) = temp_queue("active-stale");
        append_pending_at(&active, &pending("long-running")).expect("queue metadata");
        let mut queue = PendingQueue::new(active.clone());
        let old_time = SystemTime::now()
            .checked_sub(STALE_PENDING_AGE + Duration::from_secs(60))
            .expect("old timestamp");
        OpenOptions::new()
            .write(true)
            .open(&active)
            .expect("open to age")
            .set_modified(old_time)
            .expect("age journal");

        // Starting another proxy triggers pruning, but this session is alive.
        let _other = PendingQueue::new(root.join("other.pending"));
        assert!(
            active.exists(),
            "an active session's old journal must not be pruned"
        );
        let metadata = queue
            .next()
            .expect("read active journal")
            .expect("metadata must still be queued");
        assert_eq!(metadata.command, "long-running");
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pruning_does_not_remove_a_journal_with_an_inflight_append() {
        let (root, path) = temp_queue("inflight");
        append_pending_at(&path, &pending("one")).expect("seed");
        let old_time = SystemTime::now()
            .checked_sub(STALE_PENDING_AGE + Duration::from_secs(60))
            .expect("old timestamp");
        OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open to age")
            .set_modified(old_time)
            .expect("age journal");

        // An append holds the owner lock shared while it writes.
        let lock_file = super::open_owner_lock(&owner_lock_path(&path)).expect("open owner lock");
        fs2::FileExt::lock_shared(&lock_file).expect("simulate in-flight append");
        let keep = root.join("keep.pending");
        prune_stale_pending(&root, &keep, SystemTime::now(), STALE_PENDING_AGE);
        assert!(
            path.exists(),
            "pruning must not remove a journal while a writer holds the lock"
        );

        fs2::FileExt::unlock(&lock_file).expect("release append lock");
        prune_stale_pending(&root, &keep, SystemTime::now(), STALE_PENDING_AGE);
        assert!(
            !path.exists(),
            "a stale journal with no live owner must still be pruned"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn pending_journal_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let (root, path) = temp_queue("private");
        append_pending_at(&path, &pending("secret")).expect("append metadata");
        let mode = std::fs::metadata(&path)
            .expect("stat journal")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn backlogged_blocks_pair_with_their_own_metadata() {
        let (root, path) = temp_queue("pairing");
        for command in ["one", "two", "three"] {
            append_pending_at(&path, &pending(command)).expect("queue metadata");
        }
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C;cmdline_url=one\x07out-one\x1b]133;D;0\x07prompt\
              \x1b]133;C;cmdline_url=two\x07out-two\x1b]133;D;2\x07\
              \x1b]133;C;cmdline_url=three\x07out-three\x1b]133;D;3\x07prompt",
        );
        assert_eq!(
            paired,
            vec![
                ("one".into(), "out-one".into(), Some(0)),
                ("two".into(), "out-two".into(), Some(2)),
                ("three".into(), "out-three".into(), Some(3)),
            ]
        );
        assert!(capture.blocks.is_empty());
        assert!(capture.buffered.is_empty());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nested_native_blocks_pair_with_their_own_metadata_and_exit_codes() {
        let (root, path) = temp_queue("matcher-nested");
        append_pending_at_with(&path, &pending("fish"), true).expect("queue outer");
        append_pending_at_with(&path, &pending("echo inner"), true).expect("queue inner");
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C;cmdline_url=fish\x07outer-\
              \x1b]133;C;cmdline_url=echo%20inner\x07inner-out\x1b]133;D;5\x07after-\
              \x1b]133;D;0\x07",
        );
        assert_eq!(
            paired,
            vec![
                ("echo inner".into(), "inner-out".into(), Some(5)),
                ("fish".into(), "outer-inner-outafter-".into(), Some(0)),
            ]
        );
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn native_hint_binds_metadata_even_without_the_timing_flag() {
        let (root, path) = temp_queue("matcher-legacy-flag");
        append_pending_at(&path, &pending("fish")).expect("queue outer");
        append_pending_at(&path, &pending("echo inner")).expect("queue inner");
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C;cmdline_url=fish\x07outer-\
              \x1b]133;C;cmdline_url=echo%20inner\x07inner-out\x1b]133;D;5\x07after-\
              \x1b]133;D;0\x07",
        );
        assert_eq!(
            paired,
            vec![
                ("echo inner".into(), "inner-out".into(), Some(5)),
                ("fish".into(), "outer-inner-outafter-".into(), Some(0)),
            ]
        );
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn native_metadata_written_after_start_still_binds_in_start_order() {
        let (root, path) = temp_queue("matcher-late");
        let mut capture = Capture::new(path.clone());
        // The native `C` can reach the proxy before the preexec report has
        // written its journal line.
        capture.start(Some(hint("fish")));
        append_pending_at_with(&path, &pending("fish"), true).expect("queue outer");
        append_pending_at_with(&path, &pending("echo inner"), true).expect("queue inner");
        capture.start(Some(hint("echo inner")));

        let inner = capture.finish(Some(0), None).expect("inner metadata");
        assert_eq!(inner.metadata.command, "echo inner");
        let outer = capture.finish(Some(0), None).expect("outer metadata");
        assert_eq!(outer.metadata.command, "fish");
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn mixed_native_outer_and_report_queued_inner_pair_by_timing() {
        let (root, path) = temp_queue("matcher-mixed");
        let mut capture = Capture::new(path.clone());
        append_pending_at_with(&path, &pending("fish"), true).expect("queue outer");
        capture.start(Some(hint("fish")));

        capture.start(None);
        // Report-based shells append their metadata immediately before `D`.
        append_pending_at_with(&path, &pending("echo inner"), false).expect("queue inner");
        let inner = capture.finish(Some(0), None).expect("inner metadata");
        assert_eq!(inner.metadata.command, "echo inner");
        let outer = capture.finish(Some(0), None).expect("outer metadata");
        assert_eq!(outer.metadata.command, "fish");
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn native_backlog_in_one_chunk_stays_fifo() {
        let (root, path) = temp_queue("matcher-native-fifo");
        for command in ["one", "two", "three"] {
            append_pending_at_with(&path, &pending(command), true).expect("queue metadata");
        }
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C;cmdline_url=one\x07out-one\x1b]133;D;0\x07prompt\
              \x1b]133;C;cmdline_url=two\x07out-two\x1b]133;D;2\x07\
              \x1b]133;C;cmdline_url=three\x07out-three\x1b]133;D;3\x07prompt",
        );
        assert_eq!(
            paired,
            vec![
                ("one".into(), "out-one".into(), Some(0)),
                ("two".into(), "out-two".into(), Some(2)),
                ("three".into(), "out-three".into(), Some(3)),
            ]
        );
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn report_queued_backlog_still_pairs_fifo() {
        let (root, path) = temp_queue("matcher-fifo");
        append_pending_at_with(&path, &pending("one"), false).expect("queue one");
        append_pending_at_with(&path, &pending("two"), false).expect("queue two");
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C\x07out-one\x1b]133;D;0\x07prompt\
              \x1b]133;C\x07out-two\x1b]133;D;2\x07",
        );
        assert_eq!(
            paired,
            vec![
                ("one".into(), "out-one".into(), Some(0)),
                ("two".into(), "out-two".into(), Some(2)),
            ]
        );
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn bare_native_markers_fall_back_to_start_ordered_fifo() {
        // Older fish native markers may omit cmdline_url; their queued entries
        // are still in start order and pair sequentially.
        let (root, path) = temp_queue("matcher-bare-native");
        append_pending_at_with(&path, &pending("one"), true).expect("queue one");
        let mut capture = Capture::new(path);
        let paired = collect_paired(&mut capture, b"\x1b]133;C\x07out\x1b]133;D;3\x07");
        assert_eq!(paired, vec![("one".into(), "out".into(), Some(3))]);
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn extra_and_missing_markers_do_not_steal_metadata() {
        let (root, path) = temp_queue("matcher-extra");
        append_pending_at_with(&path, &pending("fish"), true).expect("queue outer");
        append_pending_at_with(&path, &pending("exit"), true).expect("queue leftover");
        let mut capture = Capture::new(path);
        // Inner `C` has no metadata and a leftover `exit` entry sits behind the
        // outer one: the outer block must still get `fish`, not `exit`.
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C;cmdline_url=fish\x07outer\
              \x1b]133;C;cmdline_url=missing\x07inner\x1b]133;D;4\x07\
              \x1b]133;D;0\x07",
        );
        assert_eq!(paired, vec![("fish".into(), "outerinner".into(), Some(0))]);
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn extra_end_marker_is_ignored_without_consuming_metadata() {
        let (root, path) = temp_queue("matcher-extra-d");
        append_pending_at_with(&path, &pending("one"), true).expect("queue one");
        append_pending_at_with(&path, &pending("two"), true).expect("queue two");
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C;cmdline_url=one\x07out-one\x1b]133;D;0\x07\
              \x1b]133;D;7\x07\
              \x1b]133;C;cmdline_url=two\x07out-two\x1b]133;D;2\x07",
        );
        assert_eq!(
            paired,
            vec![
                ("one".into(), "out-one".into(), Some(0)),
                ("two".into(), "out-two".into(), Some(2)),
            ]
        );
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stray_report_end_does_not_swallow_the_next_command() {
        let (root, path) = temp_queue("matcher-stray-report");
        // A report-based shell queues metadata before every `D`, even the
        // first prompt's empty command or a command whose `C` was lost.
        append_pending_at_with(&path, &pending(""), false).expect("queue initial prompt");
        append_pending_at_with(&path, &pending("echo next"), false).expect("queue real command");
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;D;0\x07\x1b]133;C\x07hello\x1b]133;D;0\x07",
        );
        assert_eq!(paired, vec![("echo next".into(), "hello".into(), Some(0))]);
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn repeated_stray_report_ends_stay_bounded() {
        const ORPHANS: usize = 16;
        let (root, path) = temp_queue("matcher-stray-bounded");
        for index in 0..ORPHANS {
            append_pending_at_with(&path, &pending(&format!("orphan-{index}")), false)
                .expect("queue orphan");
        }
        append_pending_at_with(&path, &pending("after"), false).expect("queue real command");
        let mut capture = Capture::new(path);
        let mut bytes = Vec::new();
        for _ in 0..ORPHANS {
            bytes.extend_from_slice(b"\x1b]133;D;0\x07");
        }
        bytes.extend_from_slice(b"\x1b]133;C\x07ok\x1b]133;D;0\x07");
        assert_eq!(
            collect_paired(&mut capture, &bytes),
            vec![("after".into(), "ok".into(), Some(0))]
        );
        assert!(capture.buffered.is_empty());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn truncated_native_hint_matches_the_prefix_of_its_metadata() {
        let (root, path) = temp_queue("matcher-truncated");
        let command = format!("echo {}", "x".repeat(5000));
        append_pending_at_with(&path, &pending(&command), true).expect("queue long");
        let mut capture = Capture::new(path);
        capture.start(Some(CommandHint {
            command: b"echo xxx".to_vec(),
            truncated: true,
        }));
        let matched = capture
            .finish(Some(0), None)
            .expect("truncated hint must match");
        assert_eq!(matched.metadata.command, command);
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn skips_empty_commands_and_repeats() {
        let state = SessionState::default();
        assert!(!should_record(&state, None, ""));
        assert!(!should_record(&state, Some("7"), "   "));
        assert!(should_record(&state, Some("7"), "ls"));

        let repeated = SessionState {
            last_command_id: Some("7".into()),
            ..SessionState::default()
        };
        assert!(!should_record(&repeated, Some("7"), "ls"));
        assert!(should_record(&repeated, Some("8"), "ls"));

        // No command id (shells without a history number): compare the text.
        let text_only = SessionState {
            last_command: Some("ls".into()),
            ..SessionState::default()
        };
        assert!(!should_record(&text_only, None, "ls"));
        assert!(should_record(&text_only, None, "pwd"));
    }

    #[test]
    fn pending_round_trips_through_json() {
        let pending = Pending {
            command_id: Some("12".into()),
            prompt: "repo on main\n❯  ".into(),
            command: "echo '中文' && true".into(),
            cwd: Some("/home/user/repo".into()),
            echoed_input: true,
        };
        let text = serde_json::to_string(&pending).expect("encode");
        let decoded: Pending = serde_json::from_str(&text).expect("decode");
        assert_eq!(decoded.command, "echo '中文' && true");
        assert_eq!(decoded.cwd.as_deref(), Some("/home/user/repo"));
        assert!(decoded.echoed_input);
    }

    #[test]
    fn pending_path_is_scoped_per_terminal() {
        let path = pending_path("pty_123");
        assert!(path.to_string_lossy().ends_with("pty_123.pending"));
    }

    #[test]
    fn terminal_ids_do_not_repeat() {
        let first = sivtr_core::workspace::new_terminal_id();
        let second = sivtr_core::workspace::new_terminal_id();
        assert!(first.starts_with("pty_"), "{first}");
        assert_ne!(first, second);
    }

    #[test]
    fn timestamps_are_rfc3339() {
        let stamp = now_timestamp();
        assert!(stamp.ends_with('Z'), "{stamp}");
        assert!(stamp.contains('T'), "{stamp}");
    }

    #[test]
    fn drops_the_declared_echo() {
        assert_eq!(drop_echo("echo hi\r\nhi\r\n", "echo hi"), "hi\r\n");
        // A highlighted echo drops just the same.
        assert_eq!(
            drop_echo("\x1b[32mecho\x1b[0m hi\r\nhi\r\n", "echo hi"),
            "hi\r\n"
        );
        // Nothing follows the echo: no output, not a stray fragment.
        assert_eq!(drop_echo("echo hi\r\n", "echo hi"), "");
        assert_eq!(drop_echo("echo hi", "echo hi"), "");
    }

    #[test]
    fn drops_every_line_of_a_multiline_echo() {
        // PSReadLine echoes continuation lines too, so the whole input goes.
        let command = "foreach ($i in 1..2) {\n  $i\n}";
        let block = "foreach ($i in 1..2) {\r\n  $i\r\n}\r\n1\r\n2\r\n";
        assert_eq!(drop_echo(block, command), "1\r\n2\r\n");
    }

    #[test]
    fn keeps_output_when_the_echo_is_shorter_than_the_command() {
        // A shell that did not echo every line must not lose output.
        assert_eq!(drop_echo("one\r\n", "a\nb\nc"), "");
    }

    #[test]
    fn strips_the_zsh_prompt_end_mark() {
        // zsh draws its mark before precmd, so the block ends with the mark
        // (ANSI-wrapped) plus the padding it clears with.
        let prompt = "MS-Challenger-B760M-F-WIFI% ";
        let output = "from-zsh\n\u{1b}[1m\u{1b}[7m%\u{1b}[27m\u{1b}[1m\u{1b}[0m \r \r";
        assert_eq!(trim_trailing_mark(output, prompt), "from-zsh");
    }

    #[test]
    fn strips_a_block_that_is_only_the_mark() {
        let prompt = "repo% ";
        assert_eq!(trim_trailing_mark("\u{1b}[7m%\u{1b}[0m \r", prompt), "");
    }

    #[test]
    fn keeps_plain_output_that_looks_like_the_prompt() {
        // The reviewer's case: a real `%` line carries no escapes, so it is
        // output, not decoration.
        let prompt = "repo% ";
        assert_eq!(trim_trailing_mark("weird\n%", prompt), "weird\n%");
    }

    #[test]
    fn keeps_coloured_output_that_is_not_the_prompt() {
        let prompt = "repo% ";
        let output = "\u{1b}[31mfailed\u{1b}[0m";
        assert_eq!(trim_trailing_mark(output, prompt), output);
    }

    #[test]
    fn keeps_coloured_output_that_ends_in_the_prompt_character() {
        // No mark to clear the line means no carriage return, which is what
        // separates decoration from a coloured line ending in `%`.
        let prompt = "repo% ";
        let output = "\u{1b}[31m%\u{1b}[0m";
        assert_eq!(trim_trailing_mark(output, prompt), output);
    }

    #[test]
    fn keeps_everything_when_no_prompt_was_recorded() {
        let output = "one\n\u{1b}[7m%\u{1b}[0m";
        assert_eq!(trim_trailing_mark(output, ""), output);
    }

    #[test]
    fn failed_compaction_write_leaves_queue_unchanged_and_retry_reads_same_entry() {
        let (root, path) = temp_queue("compact-fail");
        append_pending_at(&path, &pending("one")).expect("seed one");
        append_pending_at(&path, &pending("two")).expect("seed two");
        let before = std::fs::read(&path).expect("read journal");
        let rest_start = before
            .iter()
            .position(|&byte| byte == b'\n')
            .expect("first line newline") as u64
            + 1;
        let rest_len = before.len() as u64 - rest_start;
        let temp = temp_journal_path(&path);
        let mut source = OpenOptions::new()
            .read(true)
            .open(&path)
            .expect("open source");
        let result = rewrite_journal_rest(
            &mut source,
            &temp,
            &path,
            rest_start,
            rest_len,
            &mut |dest, chunk| {
                dest.write_all(&chunk[..chunk.len() / 2])?;
                Err(std::io::Error::other("simulated partial write"))
            },
        );
        assert!(result.is_err(), "simulated partial write must fail");
        drop(source);
        assert_eq!(
            std::fs::read(&path).expect("read journal"),
            before,
            "unread records and the first line must stay untouched"
        );
        assert!(
            !temp.exists(),
            "failed compaction must remove its temp file"
        );

        let mut queue = PendingQueue::new(path.clone());
        assert_eq!(
            queue.next().expect("retry one").expect("one").command,
            "one"
        );
        assert_eq!(queue.next().expect("two").expect("two").command, "two");
        assert!(queue.next().expect("end").is_none());
        drop(queue);
        assert!(!io_lock_path(&path).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn compaction_temp_failure_records_diagnostic_and_keeps_cursor() {
        let (root, path) = temp_queue("compact-temp-fail");
        let commands: Vec<String> = (0..8)
            .map(|index| format!("cmd-{index} {}", "x".repeat(1500)))
            .collect();
        for command in &commands {
            append_pending_at(&path, &pending(command)).expect("append metadata");
        }
        let original_len = std::fs::metadata(&path).expect("stat").len();
        let temp = temp_journal_path(&path);
        std::fs::create_dir(&temp).expect("block temp path");

        let mut queue = PendingQueue::new(path.clone());
        let mut seen = Vec::new();
        let mut failed = false;
        while !failed {
            let metadata = queue.next().expect("read must succeed").expect("entry");
            seen.push(metadata.command);
            if let Some(error) = queue.take_error() {
                let text = format!("{error:#}");
                assert!(
                    text.contains("compact") || text.contains("tmp"),
                    "compaction error must be diagnostic: {text:?}"
                );
                failed = true;
            }
            assert!(
                seen.len() < commands.len(),
                "compaction must fail before the journal is exhausted"
            );
        }
        assert!(
            queue.cursor > 0,
            "logical cursor is kept after a failed compaction"
        );
        assert_eq!(
            std::fs::metadata(&path).expect("stat").len(),
            original_len,
            "failed compaction leaves unread bytes untouched"
        );
        std::fs::remove_dir(&temp).expect("unblock temp path");

        for expected in &commands[seen.len()..] {
            let metadata = queue.next().expect("read after unblock").expect("entry");
            seen.push(metadata.command);
            assert_eq!(seen.last().expect("last"), expected);
        }
        assert_eq!(seen, commands, "every entry read exactly once in order");
        assert!(queue.next().expect("end").is_none());
        assert_eq!(std::fs::metadata(&path).expect("stat").len(), 0);
        assert!(queue.take_error().is_none());
        drop(queue);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn report_tokens_bind_exact_end_markers_and_survive_a_lost_end() {
        let (root, path) = temp_queue("report-lost-d");
        append_pending_at_with_token(&path, &pending("first"), false, Some("token-a"))
            .expect("queue first");
        append_pending_at_with_token(&path, &pending("second"), false, Some("token-b"))
            .expect("queue second");
        let mut capture = Capture::new(path.clone());
        // The first command's D never arrives; the second D closes the inner
        // block and must match the second report, not the first FIFO entry.
        assert_eq!(
            collect_paired(
                &mut capture,
                b"\x1b]133;C\x07out-a\x1b]133;C\x07out-b\x1b]133;D;0;sivtr=token-b\x07",
            ),
            vec![("second".into(), "out-b".into(), Some(0))]
        );
        assert!(capture.buffered.is_empty(), "stale reports must be dropped");
        assert!(
            capture.blocks.is_empty(),
            "leaked report block must be dropped"
        );

        append_pending_at_with_token(&path, &pending("third"), false, Some("token-c"))
            .expect("queue third");
        assert_eq!(
            collect_paired(
                &mut capture,
                b"\x1b]133;C\x07out-c\x1b]133;D;0;sivtr=token-c\x07",
            ),
            vec![("third".into(), "out-c".into(), Some(0))]
        );
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unknown_or_legacy_end_markers_do_not_steal_tokenized_reports() {
        let (root, path) = temp_queue("report-token-exact");
        append_pending_at_with_token(&path, &pending("first"), false, Some("token-a"))
            .expect("queue first");
        let mut capture = Capture::new(path);
        assert!(collect_paired(
            &mut capture,
            b"\x1b]133;C\x07lost\x1b]133;D;0;sivtr=unknown\x07",
        )
        .is_empty());
        assert!(collect_paired(&mut capture, b"\x1b]133;C\x07legacy\x1b]133;D;0\x07",).is_empty());
        assert_eq!(
            collect_paired(
                &mut capture,
                b"\x1b]133;C\x07ok\x1b]133;D;3;sivtr=token-a\x07",
            ),
            vec![("first".into(), "ok".into(), Some(3))]
        );
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn orphan_report_tokens_stay_bounded_and_newest_still_matches() {
        let (root, path) = temp_queue("report-bounded");
        let total = MAX_BUFFERED_ENTRIES + 4;
        for index in 0..total {
            append_pending_at_with_token(
                &path,
                &pending(&format!("cmd-{index}")),
                false,
                Some(&format!("tok-{index}")),
            )
            .expect("queue report");
        }
        let mut capture = Capture::new(path);
        capture.drain();
        assert_eq!(
            capture.buffered.len(),
            MAX_BUFFERED_ENTRIES,
            "memory must stay bounded without evicting valid entries"
        );
        assert!(
            capture
                .buffered
                .iter()
                .any(|entry| entry.report_token.as_deref() == Some("tok-0")),
            "oldest valid report must not be evicted"
        );
        let last_index = total - 1;
        assert!(
            !capture
                .buffered
                .iter()
                .any(|entry| entry.report_token.as_deref() == Some(&format!("tok-{last_index}"))),
            "backlog beyond the bound stays in the journal on disk"
        );
        let bytes = format!("\x1b]133;C\x07ok\x1b]133;D;0;sivtr=tok-{last_index}\x07");
        assert_eq!(
            collect_paired(&mut capture, bytes.as_bytes()),
            vec![(format!("cmd-{last_index}"), "ok".into(), Some(0))]
        );
        assert!(
            capture
                .buffered
                .iter()
                .all(|entry| entry.report_token.is_none()),
            "earlier tokenized entries are stale once a later token arrives"
        );
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn backlogged_token_reports_beyond_old_cap_all_match_in_order() {
        let (root, path) = temp_queue("report-backlog-all");
        let total = MAX_BUFFERED_ENTRIES + 8;
        let commands: Vec<String> = (0..total)
            .map(|index| {
                if index % 3 == 0 {
                    "echo duplicate".to_string()
                } else {
                    format!("echo cmd-{index}")
                }
            })
            .collect();
        for (index, command) in commands.iter().enumerate() {
            append_pending_at_with_token(
                &path,
                &pending(command),
                false,
                Some(&format!("tok-{index}")),
            )
            .expect("queue report");
        }
        let mut capture = Capture::new(path.clone());
        // Simulate a backlog drained before any D arrives.
        capture.drain();
        assert_eq!(capture.buffered.len(), MAX_BUFFERED_ENTRIES);
        for (index, command) in commands.iter().enumerate() {
            let bytes =
                format!("\x1b]133;C\x07out-{index}\x1b]133;D;{index};sivtr=tok-{index}\x07");
            let paired = collect_paired(&mut capture, bytes.as_bytes());
            assert_eq!(
                paired,
                vec![(command.clone(), format!("out-{index}"), Some(index as i32))],
                "report {index} must match its exact token and command"
            );
        }
        assert!(capture.blocks.is_empty());
        assert!(capture.buffered.is_empty());
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
        assert!(!path.exists());
    }

    #[test]
    fn lost_d_token_discards_only_stale_report_and_leaked_report_block() {
        let (root, path) = temp_queue("lost-d-leak");
        for token in ["tok-0", "tok-1", "tok-2"] {
            append_pending_at_with_token(&path, &pending("same command"), false, Some(token))
                .expect("queue report");
        }
        let mut capture = Capture::new(path);
        // First command's D is lost; the second D matches tok-1 and must drop
        // the leaked first block rather than letting the next D close it.
        assert_eq!(
            collect_paired(
                &mut capture,
                b"\x1b]133;C\x07one\x1b]133;C\x07two\x1b]133;D;1;sivtr=tok-1\x07",
            ),
            vec![("same command".into(), "two".into(), Some(1))]
        );
        assert!(capture.blocks.is_empty());
        assert_eq!(
            collect_paired(
                &mut capture,
                b"\x1b]133;C\x07three\x1b]133;D;2;sivtr=tok-2\x07",
            ),
            vec![("same command".into(), "three".into(), Some(2))]
        );
        assert!(capture.blocks.is_empty());
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ignored_deep_native_start_keeps_exit_codes_and_metadata_aligned() {
        let (root, path) = temp_queue("matcher-deep");
        let depth = MAX_OPEN_BLOCKS;
        for level in 0..=depth {
            append_pending_at_with(&path, &pending(&format!("cmd-{level}")), true)
                .expect("queue native metadata");
        }
        let mut capture = Capture::new(path.clone());
        let mut bytes = Vec::new();
        for level in 0..=depth {
            bytes.extend_from_slice(format!("\x1b]133;C;cmdline_url=cmd-{level}\x07").as_bytes());
        }
        // The ignored level's end has a different exit code and must not close
        // the innermost real block or consume its metadata.
        bytes.extend_from_slice(b"\x1b]133;D;99\x07");
        for level in (0..depth).rev() {
            bytes.extend_from_slice(format!("\x1b]133;D;{level}\x07").as_bytes());
        }
        let paired = collect_paired(&mut capture, &bytes);
        assert_eq!(paired.len(), depth, "{paired:?}");
        for (index, (command, output, exit_code)) in paired.iter().enumerate() {
            let level = depth - 1 - index;
            assert_eq!(command, &format!("cmd-{level}"));
            assert_eq!(*exit_code, Some(level as i32));
            assert!(output.is_empty(), "{output:?}");
        }
        assert!(capture.blocks.is_empty());
        assert!(capture.ignored_starts == 0);

        append_pending_at_with(&path, &pending("after"), true).expect("queue after");
        assert_eq!(
            collect_paired(
                &mut capture,
                b"\x1b]133;C;cmdline_url=after\x07ok\x1b]133;D;7\x07",
            ),
            vec![("after".into(), "ok".into(), Some(7))]
        );
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nested_report_exit_cleanup_closes_its_own_block_before_the_outer_end() {
        let (root, path) = temp_queue("nested-exit-cleanup");
        append_pending_at_with(&path, &pending("bash"), true).expect("queue outer");
        append_pending_at_with_token(&path, &pending("echo nested"), false, Some("tok-echo"))
            .expect("queue echo");
        append_pending_at_with_token(&path, &pending(""), false, Some("tok-exit"))
            .expect("queue exit cleanup");
        let mut capture = Capture::new(path);
        let paired = collect_paired(
            &mut capture,
            b"\x1b]133;C;cmdline_url=bash\x07outer-\
              \x1b]133;C\x07prompt$ echo nested\r\nnested\r\n\
              \x1b]133;D;0;sivtr=tok-echo\x07\
              \x1b]133;C\x07\
              \x1b]133;D;0;sivtr=tok-exit\x07\
              after-nested\x1b]133;D;0\x07",
        );
        assert_eq!(
            paired,
            vec![
                (
                    "echo nested".into(),
                    "prompt$ echo nested\r\nnested\r\n".into(),
                    Some(0)
                ),
                (String::new(), String::new(), Some(0)),
                (
                    "bash".into(),
                    "outer-prompt$ echo nested\r\nnested\r\nafter-nested".into(),
                    Some(0)
                ),
            ]
        );
        assert!(capture.take_error().is_none());
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    // --- Block stack limits and shared output budget ---

    #[test]
    fn unmatched_start_depth_is_bounded() {
        let (root, path) = temp_queue("stream-depth-bounded");
        for index in 0..MAX_OPEN_BLOCKS {
            append_pending_at_with(&path, &pending(&format!("cmd-{index}")), false)
                .expect("queue metadata");
        }
        let mut capture = Capture::new(path);
        let mut marker = Vec::new();
        for _ in 0..MAX_OPEN_BLOCKS * 3 {
            marker.extend_from_slice(b"\x1b]133;C\x07");
        }
        marker.extend_from_slice(b"out");
        // Each ignored start has a matching end that must not close a real block.
        for _ in 0..MAX_OPEN_BLOCKS * 2 {
            marker.extend_from_slice(b"\x1b]133;D;9\x07");
        }
        for _ in 0..MAX_OPEN_BLOCKS {
            marker.extend_from_slice(b"\x1b]133;D;0\x07");
        }
        let paired = collect_paired(&mut capture, &marker);
        assert_eq!(paired.len(), MAX_OPEN_BLOCKS);
        assert!(paired
            .iter()
            .all(|(_, output, exit)| output == "out" && *exit == Some(0)));
        assert!(capture.blocks.is_empty());
        assert_eq!(capture.ignored_starts, 0);
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ignored_deep_start_and_end_leave_nested_exit_codes_untouched() {
        let (root, path) = temp_queue("stream-deep-ignored");
        for index in 0..MAX_OPEN_BLOCKS {
            append_pending_at_with(&path, &pending(&format!("cmd-{index}")), false)
                .expect("queue metadata");
        }
        let mut capture = Capture::new(path);
        let mut events = Vec::new();
        for _ in 0..MAX_OPEN_BLOCKS {
            events.extend(capture.feed(b"\x1b]133;C\x07"));
        }
        assert!(events.is_empty());

        assert!(
            capture
                .feed(b"\x1b]133;C\x07out\x1b]133;D;99\x07")
                .is_empty(),
            "ignored depth must not emit a command"
        );

        let first = capture.feed(b"\x1b]133;D;64\x07");
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].exit_code, Some(64));
        assert_eq!(String::from_utf8_lossy(&first[0].output), "out");

        let mut rest = Vec::new();
        for exit in (1..MAX_OPEN_BLOCKS).rev() {
            rest.extend_from_slice(format!("\x1b]133;D;{exit}\x07").as_bytes());
        }
        let rest = capture.feed(&rest);
        let codes: Vec<Option<i32>> = rest.iter().map(|command| command.exit_code).collect();
        let expected: Vec<Option<i32>> = (1..MAX_OPEN_BLOCKS)
            .rev()
            .map(|exit| Some(exit as i32))
            .collect();
        assert_eq!(codes, expected);
        assert!(rest
            .iter()
            .all(|command| String::from_utf8_lossy(&command.output) == "out"));
        assert!(capture.blocks.is_empty());
        assert_eq!(capture.ignored_starts, 0);
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nested_budget_seals_buffers_and_new_blocks_reuse_freed_space() {
        let (root, path) = temp_queue("stream-budget");
        for command in ["inner", "fresh", "outer"] {
            append_pending_at_with(&path, &pending(command), false).expect("queue metadata");
        }
        let mut capture = Capture::new(path);
        capture.feed(b"\x1b]133;C\x07");
        capture.feed(b"\x1b]133;C\x07");
        let chunk = vec![b'a'; MAX_BLOCK_BYTES / 2 / 32];
        for _ in 0..32 {
            assert!(capture.feed(&chunk).is_empty());
        }
        // The shared budget is exhausted; this byte is refused and seals both.
        capture.feed(b"b");

        let inner = capture.feed(b"\x1b]133;D;1\x07");
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].metadata.command, "inner");
        assert_eq!(inner[0].output.len(), MAX_BLOCK_BYTES / 2);
        assert!(inner[0].output.iter().all(|&byte| byte == b'a'));

        // A fresh nested block reuses the space the closed block freed.
        capture.feed(b"\x1b]133;C\x07");
        let fresh = capture.feed(b"fresh\x1b]133;D;2\x07");
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].metadata.command, "fresh");
        assert_eq!(fresh[0].output, b"fresh");
        assert_eq!(fresh[0].exit_code, Some(2));

        // The outer block stays sealed: later output cannot splice onto its prefix.
        capture.feed(b"tail");
        let outer = capture.feed(b"\x1b]133;D;0\x07");
        assert_eq!(outer.len(), 1);
        assert_eq!(outer[0].metadata.command, "outer");
        assert_eq!(outer[0].output.len(), MAX_BLOCK_BYTES / 2);
        assert!(outer[0].output.iter().all(|&byte| byte == b'a'));
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    fn exact_budget_capture(name: &str, split_marker: bool) -> (PathBuf, Capture) {
        let (root, path) = temp_queue(name);
        for command in ["inner", "outer"] {
            append_pending_at_with(&path, &pending(command), false).expect("queue metadata");
        }
        let mut capture = Capture::new(path);
        capture.feed(b"\x1b]133;C\x07\x1b]133;C\x07");
        let chunk = vec![b'a'; MAX_BLOCK_BYTES / 2 / 32];
        for _ in 0..31 {
            assert!(capture.feed(&chunk).is_empty());
        }
        let marker = b"\x1b]133;D;1\x07";
        let inner = if split_marker {
            assert!(capture.feed(&chunk).is_empty());
            let mut finished = Vec::new();
            for part in [&marker[..5], &marker[5..]] {
                finished.extend(capture.feed(part));
            }
            finished
        } else {
            let mut last = chunk.clone();
            last.extend_from_slice(marker);
            capture.feed(&last)
        };
        assert_eq!(inner.len(), 1, "inner command must complete");
        assert_eq!(inner[0].metadata.command, "inner");
        assert_eq!(inner[0].output.len(), MAX_BLOCK_BYTES / 2);
        assert!(inner[0].output.iter().all(|&byte| byte == b'a'));
        (root, capture)
    }

    #[test]
    fn end_marker_at_exact_shared_budget_does_not_seal_outer_block() {
        for (name, split_marker) in [("budget-exact-same", false), ("budget-exact-split", true)] {
            let (root, mut capture) = exact_budget_capture(name, split_marker);
            assert!(
                capture.blocks.iter().all(|block| !block.sealed),
                "the D marker itself must not seal blocks"
            );
            assert!(capture.feed(b"after").is_empty());
            let outer = capture.feed(b"\x1b]133;D;0\x07");
            assert_eq!(outer.len(), 1);
            assert_eq!(outer[0].metadata.command, "outer");
            assert_eq!(outer[0].output.len(), MAX_BLOCK_BYTES / 2 + 5);
            assert_eq!(
                &outer[0].output[..MAX_BLOCK_BYTES / 2],
                &vec![b'a'; MAX_BLOCK_BYTES / 2][..]
            );
            assert_eq!(&outer[0].output[MAX_BLOCK_BYTES / 2..], b"after");
            assert!(capture.blocks.is_empty());
            assert!(capture.take_error().is_none());
            drop(capture);
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn lost_output_at_shared_budget_seals_blocks_even_after_space_frees() {
        let (root, path) = temp_queue("budget-sealed");
        for command in ["inner", "outer"] {
            append_pending_at_with(&path, &pending(command), false).expect("queue metadata");
        }
        let mut capture = Capture::new(path);
        capture.feed(b"\x1b]133;C\x07\x1b]133;C\x07");
        let chunk = vec![b'a'; MAX_BLOCK_BYTES / 2 / 32];
        for _ in 0..32 {
            assert!(capture.feed(&chunk).is_empty());
        }
        // A real output byte before D is refused: actual output was lost, so
        // both blocks seal.
        assert!(capture.feed(b"b").is_empty());
        assert!(capture.blocks.iter().all(|block| block.sealed));
        let inner = capture.feed(b"\x1b]133;D;1\x07");
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].metadata.command, "inner");
        assert_eq!(inner[0].output.len(), MAX_BLOCK_BYTES / 2);
        assert!(inner[0].output.iter().all(|&byte| byte == b'a'));
        assert!(
            capture.blocks[0].sealed,
            "outer stays sealed after space frees"
        );
        assert!(capture.feed(b"after").is_empty());
        let outer = capture.feed(b"\x1b]133;D;0\x07");
        assert_eq!(outer.len(), 1);
        assert_eq!(outer[0].metadata.command, "outer");
        assert_eq!(outer[0].output.len(), MAX_BLOCK_BYTES / 2);
        assert!(outer[0].output.iter().all(|&byte| byte == b'a'));
        drop(capture);
        let _ = std::fs::remove_dir_all(root);
    }

    // --- Full Recorder tests (isolated home + real session log) ---

    #[test]
    fn recorder_native_outer_keeps_its_output_when_lost_report_d_is_discarded() {
        let fixture = RecorderFixture::new("ff9c-same-chunk");
        let outer = fixture.metadata("fish", "outer-prompt");
        let report_a = fixture.metadata("echo A", "prompt-a");
        let report_b = fixture.metadata("echo B", "prompt-b");
        fixture.append(&outer, true, None);
        fixture.append(&report_a, false, Some("tok-a"));
        fixture.append(&report_b, false, Some("tok-b"));
        let repo = fixture.repo.to_string_lossy().to_string();

        let mut recorder = fixture.recorder();
        recorder.feed(
            b"\x1b]133;C;cmdline_url=fish\x07outer-out\n\
              \x1b]133;C\x07a-out\n\
              \x1b]133;C\x07b-out\n\
              \x1b]133;D;5;sivtr=tok-b\x07tail-out\n\
              \x1b]133;D;0\x07",
        );
        assert!(!recorder.reported, "no capture error expected");
        drop(recorder);

        let entries = fixture.entries();
        assert_eq!(entries.len(), 2, "{entries:?}");
        assert_eq!(entries[0].command, "echo B");
        assert_eq!(entries[0].output, "b-out");
        assert_eq!(entries[0].exit_code, Some(5));
        assert_eq!(entries[0].prompt, "prompt-b");
        assert_eq!(entries[0].cwd.as_deref(), Some(repo.as_str()));
        assert_eq!(entries[1].command, "fish");
        assert_eq!(entries[1].output, "outer-out\na-out\nb-out\ntail-out");
        assert_eq!(entries[1].exit_code, Some(0));
        assert_eq!(entries[1].prompt, "outer-prompt");
        assert_eq!(entries[1].cwd.as_deref(), Some(repo.as_str()));
        assert!(!entries.iter().any(|entry| entry.command == "echo A"));
        for entry in &entries {
            assert!(!entry.output.contains("prompt-a"));
            assert!(!entry.output.contains("tok-a"));
        }
    }

    #[test]
    fn recorder_native_outer_handles_lost_report_d_across_chunks_with_late_metadata() {
        let fixture = RecorderFixture::new("ff9c-chunks");
        let outer = fixture.metadata("fish", "outer-prompt");
        let report_a = fixture.metadata("echo A", "prompt-a");
        let report_b = fixture.metadata("echo B", "prompt-b");
        let repo = fixture.repo.to_string_lossy().to_string();

        let mut recorder = fixture.recorder();
        recorder.feed(b"\x1b]133;C;cmdline_url=fish\x07outer-out\n");
        recorder.feed(b"\x1b]133;C\x07a-out\n\x1b]133;C\x07b-out\n");
        // Native preexec metadata and both report lines are written after the
        // corresponding C markers reached the proxy.
        fixture.append(&outer, true, None);
        fixture.append(&report_a, false, Some("tok-a"));
        fixture.append(&report_b, false, Some("tok-b"));
        recorder.feed(b"\x1b]133;D;5;sivtr=tok-");
        recorder.feed(b"b\x07tail-out\n\x1b]133;D;0\x07");
        drop(recorder);

        let entries = fixture.entries();
        assert_eq!(entries.len(), 2, "{entries:?}");
        assert_eq!(entries[0].command, "echo B");
        assert_eq!(entries[0].output, "b-out");
        assert_eq!(entries[0].exit_code, Some(5));
        assert_eq!(entries[0].prompt, "prompt-b");
        assert_eq!(entries[0].cwd.as_deref(), Some(repo.as_str()));
        assert_eq!(entries[1].command, "fish");
        assert_eq!(entries[1].output, "outer-out\na-out\nb-out\ntail-out");
        assert_eq!(entries[1].exit_code, Some(0));
        assert_eq!(entries[1].prompt, "outer-prompt");
    }

    #[test]
    fn recorder_records_metadata_and_end_while_journal_compaction_fails() {
        let fixture = RecorderFixture::new("ff8v-full-recorder");
        let first = fixture.metadata("first", &"p".repeat(20_000));
        let second = fixture.metadata("second", "prompt-second");
        fixture.append(&first, false, Some("tok-first"));
        fixture.append(&second, false, Some("tok-second"));
        let temp = temp_journal_path(&fixture.pending_path());
        std::fs::create_dir_all(&temp).expect("block compaction temp path");

        let mut recorder = fixture.recorder();
        recorder.feed(b"\x1b]133;C\x07one\x1b]133;D;3;sivtr=tok-first\x07");
        assert!(
            recorder.reported,
            "compaction failure must be diagnosed while the command is recorded"
        );
        let first_entries = fixture.entries();
        assert_eq!(first_entries.len(), 1);
        assert_eq!(first_entries[0].command, "first");
        assert_eq!(first_entries[0].output, "one");
        assert_eq!(first_entries[0].exit_code, Some(3));

        std::fs::remove_dir(&temp).expect("unblock compaction temp path");
        recorder.feed(b"\x1b]133;C\x07two\x1b]133;D;5;sivtr=tok-second\x07");
        let third = fixture.metadata("third", "prompt-third");
        fixture.append(&third, false, Some("tok-third"));
        recorder.feed(b"\x1b]133;C\x07three\x1b]133;D;6;sivtr=tok-third\x07");
        drop(recorder);

        let entries = fixture.entries();
        let commands: Vec<&str> = entries.iter().map(|entry| entry.command.as_str()).collect();
        assert_eq!(commands, vec!["first", "second", "third"], "{entries:?}");
        let exits: Vec<Option<i32>> = entries.iter().map(|entry| entry.exit_code).collect();
        assert_eq!(exits, vec![Some(3), Some(5), Some(6)]);
        let outputs: Vec<&str> = entries.iter().map(|entry| entry.output.as_str()).collect();
        assert_eq!(outputs, vec!["one", "two", "three"]);
    }

    #[test]
    fn compaction_temp_failure_does_not_hide_metadata_from_full_recorder() {
        // Same scenario with native queued-at-start metadata (no tokens): a
        // blocked compaction temp file must still let the full Recorder pair
        // metadata with its D and avoid duplicates afterwards.
        let fixture = RecorderFixture::new("ff8v-native");
        let first = fixture.metadata("fish", &"q".repeat(20_000));
        let second = fixture.metadata("echo next", "prompt-next");
        fixture.append(&first, true, None);
        fixture.append(&second, true, None);
        let temp = temp_journal_path(&fixture.pending_path());
        std::fs::create_dir_all(&temp).expect("block compaction temp path");

        let mut recorder = fixture.recorder();
        recorder.feed(
            b"\x1b]133;C;cmdline_url=fish\x07first-out\x1b]133;D;0\x07\
              \x1b]133;C;cmdline_url=echo%20next\x07second-out\x1b]133;D;4\x07",
        );
        assert!(recorder.reported, "compaction failure must be reported");
        std::fs::remove_dir(&temp).expect("unblock temp");
        let third = fixture.metadata("echo third", "prompt-third");
        fixture.append(&third, true, None);
        recorder.feed(b"\x1b]133;C;cmdline_url=echo%20third\x07third-out\x1b]133;D;2\x07");
        drop(recorder);

        let entries = fixture.entries();
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert_eq!(entries[0].command, "fish");
        assert_eq!(entries[0].output, "first-out");
        assert_eq!(entries[0].exit_code, Some(0));
        assert_eq!(entries[1].command, "echo next");
        assert_eq!(entries[1].output, "second-out");
        assert_eq!(entries[1].exit_code, Some(4));
        assert_eq!(entries[2].command, "echo third");
        assert_eq!(entries[2].output, "third-out");
        assert_eq!(entries[2].exit_code, Some(2));
    }
}
