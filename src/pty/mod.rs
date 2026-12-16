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
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, IsTerminal, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use sivtr_core::session::{self, SessionEntry, SessionState};
use sivtr_core::workspace;

use stream::{Event, Stream};

/// How often the outer terminal size is compared against the pty's.
///
/// Polling instead of SIGWINCH keeps one code path for Unix and Windows and
/// leaves the shell's terminal state alone.
/// ponytail: resize lags by up to 100 ms; wire up SIGWINCH if anyone notices.
const RESIZE_POLL: Duration = Duration::from_millis(100);

/// Set on the child whenever it runs under the proxy, so shell rc guards stop
/// re-execing. Capture itself is gated on [`PROXY_ENV`].
pub const PROXIED_ENV: &str = "SIVTR_PTY_PROXIED";

/// Set on the child only when capture is on; the shell integration keys off it,
/// so a shell without a proxy pays nothing per prompt.
pub const PROXY_ENV: &str = "SIVTR_PTY_PROXY";

/// Metadata the shell hands over before the block's `OSC 133;D`.
///
/// Written by `sivtr pty-proxy report`, read by the proxy. Each call appends
/// one JSON line to the terminal's pending journal; the proxy consumes one line
/// per `D` marker. The shell runs commands one at a time and appends metadata
/// before emitting `D`, so FIFO order pairs every block with its own metadata
/// even when the proxy is behind and several commands have backlogged.
#[derive(Debug, Serialize, Deserialize)]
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
    append_pending_at(&pending_path(terminal_id), pending)
}

fn append_pending_at(path: &Path, pending: &Pending) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    let mut line = serde_json::to_vec(pending)?;
    line.push(b'\n');
    let mut options = OpenOptions::new();
    options.create(true).read(true).append(true);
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
    file.lock()
        .with_context(|| format!("failed to lock {}", path.display()))?;
    let written = file
        .write_all(&line)
        .with_context(|| format!("failed to write {}", path.display()));
    let _ = file.unlock();
    written
}

/// How long a leftover journal may sit on disk before a new proxy removes it.
///
/// A live session removes its own journal on exit; only a proxy killed before
/// that leaves one behind, and it holds plaintext command metadata.
const STALE_PENDING_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn prune_stale_pending(dir: &Path, keep: &Path, now: SystemTime, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep || path.extension().and_then(|ext| ext.to_str()) != Some("pending") {
            continue;
        }
        let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
            continue;
        };
        if now.duration_since(modified).is_ok_and(|age| age > max_age) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Reads pending metadata one line at a time in the order the shell appended it.
///
/// Producers append under an exclusive lock and the proxy consumes under the
/// same lock, compacting each consumed line out of the file. The journal thus
/// stays bounded to the metadata the shell has not caught up with yet, and a
/// partial line left by an interrupted writer waits for its rest.
struct PendingQueue {
    path: PathBuf,
}

impl PendingQueue {
    fn new(path: PathBuf) -> Self {
        if let Some(dir) = path.parent() {
            prune_stale_pending(dir, &path, SystemTime::now(), STALE_PENDING_AGE);
        }
        Self { path }
    }

    fn next(&mut self) -> Result<Option<Pending>> {
        let mut file = match OpenOptions::new().read(true).write(true).open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to open {}", self.path.display()));
            }
        };
        file.lock()
            .with_context(|| format!("failed to lock {}", self.path.display()))?;
        let result = self.next_locked(&mut file);
        let _ = file.unlock();
        result
    }

    fn next_locked(&mut self, file: &mut File) -> Result<Option<Pending>> {
        let len = file
            .metadata()
            .with_context(|| format!("failed to stat {}", self.path.display()))?
            .len();
        let mut line = Vec::new();
        let read = BufReader::new(&mut *file)
            .read_until(b'\n', &mut line)
            .with_context(|| format!("failed to read {}", self.path.display()))?;
        if read == 0 {
            return Ok(None);
        }
        if line.last() != Some(&b'\n') {
            // A writer that is still mid-append cannot yet have followed its
            // metadata with `D`; leave the partial tail for a later read.
            return Ok(None);
        }

        // Drop the consumed line from the front. Usually nothing follows it,
        // but pre-typed commands can have queued more lines (or the start of a
        // partial one), which must survive for the next `D`.
        let rest_start = read as u64;
        let rest_len = len.saturating_sub(rest_start);
        if rest_len > 0 {
            let mut rest = vec![0u8; rest_len as usize];
            file.seek(SeekFrom::Start(rest_start))
                .with_context(|| format!("failed to seek {}", self.path.display()))?;
            file.read_exact(&mut rest)
                .with_context(|| format!("failed to read {}", self.path.display()))?;
            file.seek(SeekFrom::Start(0))
                .with_context(|| format!("failed to seek {}", self.path.display()))?;
            file.write_all(&rest)
                .with_context(|| format!("failed to rewrite {}", self.path.display()))?;
        }
        file.set_len(rest_len)
            .with_context(|| format!("failed to truncate {}", self.path.display()))?;

        serde_json::from_slice(&line[..line.len() - 1])
            .context("invalid pending metadata")
            .map(Some)
    }
}

impl Drop for PendingQueue {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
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
    let mut stream = Stream::default();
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
        for event in stream.push(&chunk[..read]) {
            match event {
                Event::CommandStart => recorder.started = Some(Instant::now()),
                Event::CommandEnd { exit_code, output } => {
                    recorder.record(&output, exit_code);
                }
            }
        }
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
    started: Option<Instant>,
    pending: PendingQueue,
    /// Capture failures must not take the terminal down, but they must not be
    /// swallowed either — surface the first one and point at `sivtr doctor`.
    reported: bool,
}

impl Recorder {
    fn new(terminal_id: String) -> Self {
        let pending = PendingQueue::new(pending_path(&terminal_id));
        Self {
            terminal_id,
            state: SessionState::default(),
            started: None,
            pending,
            reported: false,
        }
    }

    fn record(&mut self, output: &[u8], exit_code: Option<i32>) {
        let duration_ms = self
            .started
            .take()
            .map(|started| started.elapsed().as_millis() as u64);

        let metadata = match self.pending.next() {
            Ok(Some(metadata)) => metadata,
            Ok(None) => return,
            Err(error) => return self.report(error),
        };
        if !should_record(
            &self.state,
            metadata.command_id.as_deref(),
            &metadata.command,
        ) {
            return;
        }

        let output = String::from_utf8_lossy(output);
        let output = if metadata.echoed_input {
            drop_echo(&output, &metadata.command)
        } else {
            output.as_ref()
        };
        let output = trim_trailing_mark(output, &metadata.prompt);
        match self.append(output, exit_code, duration_ms, &metadata) {
            Ok(()) => {
                self.state.last_command_id = metadata.command_id;
                self.state.last_command = Some(metadata.command);
            }
            Err(error) => self.report(error),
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
        eprintln!("sivtr: pty-proxy could not record a command: {error}");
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
        append_pending_at, drop_echo, now_timestamp, pending_path, should_record,
        trim_trailing_mark, Event, Pending, PendingQueue, Stream,
    };
    use sivtr_core::session::SessionState;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime};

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
    fn pending_journal_drops_consumed_lines() {
        let (root, path) = temp_queue("compact");
        for command in ["one", "two", "three"] {
            append_pending_at(&path, &pending(command)).expect("append metadata");
        }
        let full = std::fs::read_to_string(&path).expect("read journal");
        let mut queue = PendingQueue::new(path.clone());
        assert_eq!(queue.next().expect("read").expect("first").command, "one");
        let after_one = std::fs::read_to_string(&path).expect("read journal");
        assert!(after_one.len() < full.len());
        assert!(!after_one.contains("\"one\""));
        assert_eq!(queue.next().expect("read").expect("second").command, "two");
        assert_eq!(queue.next().expect("read").expect("third").command, "three");
        assert_eq!(
            std::fs::metadata(&path).expect("stat journal").len(),
            0,
            "consumed metadata must not linger in plaintext"
        );
        assert!(queue.next().expect("read").is_none());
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
        assert!(keep.exists(), "the active journal must be kept");
        assert!(fresh.exists(), "a recent journal must be kept");
        assert!(unrelated.exists(), "non-journal files must be left alone");
        drop(queue);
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
        let mut queue = PendingQueue::new(path);
        let events = Stream::default().push(
            b"\x1b]133;C;cmdline_url=one\x07out-one\x1b]133;D;0\x07prompt\
              \x1b]133;C;cmdline_url=two\x07out-two\x1b]133;D;2\x07\
              \x1b]133;C;cmdline_url=three\x07out-three\x1b]133;D;3\x07prompt",
        );

        let mut paired = Vec::new();
        for event in events {
            if let Event::CommandEnd { exit_code, output } = event {
                let metadata = queue
                    .next()
                    .expect("read metadata")
                    .expect("metadata queued for each command");
                paired.push((
                    metadata.command,
                    String::from_utf8(output).expect("utf8 output"),
                    exit_code,
                ));
            }
        }
        assert_eq!(
            paired,
            vec![
                ("one".into(), "out-one".into(), Some(0)),
                ("two".into(), "out-two".into(), Some(2)),
                ("three".into(), "out-three".into(), Some(3)),
            ]
        );
        assert!(queue.next().expect("read end").is_none());
        drop(queue);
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
}
