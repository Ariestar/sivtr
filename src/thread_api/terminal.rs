//! Controlled terminal sessions owned by this process.
//!
//! Only sessions started through `terminal_start` are registered here; every
//! other id is rejected. Output is kept in a bounded tail buffer, input is
//! written to the pty writer, and completion is written back to the node-local
//! activity history from the waiter thread with a fresh archive connection.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use std::{fs, thread};

use anyhow::{bail, Context, Result};
use portable_pty::{native_pty_system, Child, CommandBuilder, ExitStatus, MasterPty, PtySize};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use sivtr_core::thread::store as thread_store;

use super::attention;

const MAX_ID_CHARS: usize = 128;
const MAX_THREAD_CHARS: usize = 256;
const MAX_CWD_CHARS: usize = 1024;
const MAX_COMMAND_ARGS: usize = 128;
const MAX_COMMAND_ARG_CHARS: usize = 512;
const MAX_COMMAND_TOTAL_CHARS: usize = 65_536;
const MAX_INPUT_CHARS: usize = 200_000;
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_DETAIL_CHARS: usize = 4096;
const MAX_TITLE_CHARS: usize = 200;
const MAX_ACTIVE_SESSIONS: usize = 32;
const MAX_RETAINED_DONE: usize = 64;
const DONE_TTL: Duration = Duration::from_secs(300);
const WAIT_POLL: Duration = Duration::from_millis(10);
const READER_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
const STOP_WAIT_TIMEOUT: Duration = Duration::from_secs(10);
const CHILD_REAP_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Registry {
    sessions: HashMap<String, Arc<Session>>,
    reserved: usize,
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(|| Mutex::new(Registry::default()));

#[derive(Default)]
struct OutputBuffer {
    bytes: VecDeque<u8>,
}

impl OutputBuffer {
    fn push(&mut self, chunk: &[u8]) {
        if chunk.len() >= MAX_OUTPUT_BYTES {
            self.bytes.clear();
            self.bytes
                .extend(chunk[chunk.len() - MAX_OUTPUT_BYTES..].iter().copied());
            return;
        }
        let overflow = self
            .bytes
            .len()
            .saturating_add(chunk.len())
            .saturating_sub(MAX_OUTPUT_BYTES);
        if overflow > 0 {
            self.bytes.drain(..overflow);
        }
        self.bytes.extend(chunk.iter().copied());
    }

    fn text(&self) -> String {
        let bytes: Vec<u8> = self.bytes.iter().copied().collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

#[derive(Default)]
struct OutputState {
    buffer: OutputBuffer,
    reader_done: bool,
}

#[derive(Default)]
struct CompletionState {
    done: bool,
}

struct Session {
    id: String,
    output: Mutex<OutputState>,
    output_cv: Condvar,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    stop_requested: AtomicBool,
    done: AtomicBool,
    finished_at: Mutex<Option<Instant>>,
    completion: Mutex<CompletionState>,
    completion_cv: Condvar,
}

impl Session {
    fn new(id: String, writer: Box<dyn Write + Send>) -> Self {
        Self {
            id,
            output: Mutex::new(OutputState::default()),
            output_cv: Condvar::new(),
            writer: Mutex::new(Some(writer)),
            stop_requested: AtomicBool::new(false),
            done: AtomicBool::new(false),
            finished_at: Mutex::new(None),
            completion: Mutex::new(CompletionState::default()),
            completion_cv: Condvar::new(),
        }
    }

    fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    fn snapshot(&self) -> (String, bool) {
        let output = self
            .output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (output.buffer.text(), self.is_done())
    }

    fn push_output(&self, chunk: &[u8]) {
        let mut output = self
            .output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        output.buffer.push(chunk);
    }

    fn mark_reader_done(&self) {
        let mut output = self
            .output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        output.reader_done = true;
        drop(output);
        self.output_cv.notify_all();
    }

    fn wait_reader_text(&self, timeout: Duration) -> String {
        let deadline = Instant::now() + timeout;
        let mut output = self
            .output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while !output.reader_done {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if remaining.is_zero() {
                break;
            }
            let (guard, result) = self
                .output_cv
                .wait_timeout(output, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            output = guard;
            if result.timed_out() && !output.reader_done {
                break;
            }
        }
        output.buffer.text()
    }

    fn write_input(&self, text: &str) -> Result<()> {
        let mut writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(writer) = writer.as_mut() else {
            bail!("terminal session `{}` is no longer running", self.id);
        };
        let bytes = terminal_input_bytes(text);
        writer
            .write_all(&bytes)
            .with_context(|| format!("failed to write input to terminal session `{}`", self.id))?;
        writer
            .flush()
            .with_context(|| format!("failed to flush input to terminal session `{}`", self.id))
    }

    fn drop_writer(&self) {
        let writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        drop(writer);
    }

    /// Windows ConPTY asks the host terminal for the cursor position when the
    /// pseudoconsole is created; answer so the child is not left waiting.
    fn respond_to_cursor_query(&self) {
        let mut writer = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(writer) = writer.as_mut() {
            let _ = writer.write_all(b"\x1b[1;1R").and_then(|()| writer.flush());
        }
    }

    fn finished_at(&self) -> Option<Instant> {
        *self
            .finished_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn expired(&self, now: Instant) -> bool {
        if !self.is_done() {
            return false;
        }
        self.finished_at()
            .is_some_and(|at| now.saturating_duration_since(at) >= DONE_TTL)
    }

    fn mark_done(&self) {
        {
            let mut finished = self
                .finished_at
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *finished = Some(Instant::now());
        }
        {
            let mut completion = self
                .completion
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            completion.done = true;
        }
        self.done.store(true, Ordering::Release);
        self.completion_cv.notify_all();
    }

    fn wait_done(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut completion = self
            .completion
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while !completion.done {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            if remaining.is_zero() {
                return false;
            }
            let (guard, result) = self
                .completion_cv
                .wait_timeout(completion, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            completion = guard;
            if result.timed_out() && !completion.done {
                return false;
            }
        }
        true
    }
}

struct Spawned {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    scope: ProcessScope,
    reader: Box<dyn Read + Send>,
}

struct OwnedProcess {
    child: Box<dyn Child + Send + Sync>,
    scope: ProcessScope,
}

/// Owned process-tree handle. On Unix the child is a session leader created by
/// `portable-pty` (`setsid`), so its pid is also its process-group id. On
/// Windows every spawned child is placed in a job object configured to kill
/// all members when terminated or when the handle closes.
#[cfg(unix)]
struct ProcessScope {
    pgid: libc::pid_t,
}

#[cfg(windows)]
struct ProcessScope {
    job: JobHandle,
}

#[cfg(windows)]
struct JobHandle(winapi::um::winnt::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobHandle {}

#[cfg(windows)]
impl Drop for JobHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { winapi::um::handleapi::CloseHandle(self.0) };
        }
    }
}

impl ProcessScope {
    fn attach(child: &(dyn Child + Send + Sync)) -> Result<Self> {
        #[cfg(unix)]
        {
            let pid = child
                .process_id()
                .context("terminal process did not report a process id")?;
            let pid = libc::pid_t::try_from(pid).context("terminal process id out of range")?;
            let own_pid = unsafe { libc::getpid() };
            let own_pgid = unsafe { libc::getpgrp() };
            if pid <= 0 || pid == own_pid || pid == own_pgid {
                bail!("refusing to own unsafe terminal process group {pid}");
            }
            Ok(Self { pgid: pid })
        }
        #[cfg(windows)]
        {
            let raw = child
                .as_raw_handle()
                .context("terminal process did not report a process handle")?;
            let job = create_kill_on_close_job()?;
            let assigned = unsafe { winapi::um::jobapi2::AssignProcessToJobObject(job.0, raw) };
            if assigned == 0 {
                let error = std::io::Error::last_os_error();
                return Err(error).context("failed to assign terminal process to job object");
            }
            Ok(Self { job })
        }
    }

    #[cfg(unix)]
    fn terminate(&self) -> Result<()> {
        let result = unsafe { libc::kill(-self.pgid, libc::SIGKILL) };
        if result == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        Err(error)
            .with_context(|| format!("failed to terminate terminal process group {}", self.pgid))
    }

    #[cfg(windows)]
    fn terminate(&self) -> Result<()> {
        let ok = unsafe { winapi::um::jobapi2::TerminateJobObject(self.job.0, 1) };
        if ok == 0 {
            let error = std::io::Error::last_os_error();
            return Err(error).context("failed to terminate terminal job object");
        }
        Ok(())
    }

    #[cfg(unix)]
    fn alive(&self) -> Result<bool> {
        let result = unsafe { libc::kill(-self.pgid, 0) };
        if result == 0 {
            return Ok(true);
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(false),
            Some(libc::EPERM) => Ok(true),
            _ => Err(error)
                .with_context(|| format!("failed to inspect terminal process group {}", self.pgid)),
        }
    }

    #[cfg(windows)]
    fn alive(&self) -> Result<bool> {
        use winapi::um::jobapi2::QueryInformationJobObject;
        use winapi::um::winnt::{
            JobObjectBasicAccountingInformation, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        };
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            QueryInformationJobObject(
                self.job.0,
                JobObjectBasicAccountingInformation,
                std::ptr::addr_of_mut!(info).cast::<std::os::raw::c_void>(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let error = std::io::Error::last_os_error();
            return Err(error).context("failed to query terminal job object");
        }
        Ok(info.ActiveProcesses > 0)
    }
}

#[cfg(windows)]
fn create_kill_on_close_job() -> Result<JobHandle> {
    use winapi::um::jobapi2::{CreateJobObjectW, SetInformationJobObject};
    use winapi::um::winnt::{
        JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    let handle = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
    if handle.is_null() {
        let error = std::io::Error::last_os_error();
        return Err(error).context("failed to create terminal job object");
    }
    let job = JobHandle(handle);
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let ok = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            std::ptr::addr_of_mut!(limits).cast::<std::os::raw::c_void>(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        let error = std::io::Error::last_os_error();
        return Err(error).context("failed to configure terminal job object");
    }
    Ok(job)
}

struct ChildGuard {
    owned: Option<OwnedProcess>,
}

impl ChildGuard {
    fn new(owned: OwnedProcess) -> Self {
        Self { owned: Some(owned) }
    }

    fn take(&mut self) -> Option<OwnedProcess> {
        self.owned.take()
    }

    fn terminate(&mut self) {
        if let Some(owned) = self.owned.take() {
            terminate_child(owned, CHILD_REAP_TIMEOUT);
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.terminate();
    }
}

fn terminate_child(owned: OwnedProcess, timeout: Duration) {
    let OwnedProcess { mut child, scope } = owned;
    let deadline = Instant::now() + timeout;
    if let Err(error) = scope.terminate() {
        eprintln!("sivtr: failed to terminate terminal process tree: {error:#}");
    }
    if let Err(error) = child.kill() {
        eprintln!("sivtr: failed to kill terminal process: {error}");
    }
    let mut reaped = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                reaped = true;
                break;
            }
            Err(error) => {
                eprintln!("sivtr: failed to wait for terminal process: {error}");
                reaped = true;
                break;
            }
            Ok(None) if Instant::now() >= deadline => break,
            Ok(None) => thread::sleep(WAIT_POLL),
        }
    }
    loop {
        match scope.alive() {
            Ok(false) => return,
            Ok(true) => {
                if !reaped {
                    match child.try_wait() {
                        Ok(Some(_)) | Err(_) => reaped = true,
                        Ok(None) => {}
                    }
                }
                if Instant::now() >= deadline {
                    eprintln!("sivtr: terminal process tree did not exit within cleanup timeout");
                    return;
                }
                if let Err(error) = scope.terminate() {
                    eprintln!("sivtr: failed to terminate terminal process tree: {error:#}");
                }
                thread::sleep(WAIT_POLL);
            }
            Err(error) => {
                eprintln!("sivtr: failed to confirm terminal process tree exit: {error:#}");
                return;
            }
        }
    }
}

fn terminate_unowned_child(mut child: Box<dyn Child + Send + Sync>, timeout: Duration) {
    if let Err(error) = child.kill() {
        eprintln!("sivtr: failed to kill terminal process: {error}");
    }
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Err(error) => {
                eprintln!("sivtr: failed to wait for terminal process: {error}");
                return;
            }
            Ok(None) if Instant::now() >= deadline => return,
            Ok(None) => thread::sleep(WAIT_POLL),
        }
    }
}

pub(super) fn execute(conn: &Connection, op: &str, fields: &Map<String, Value>) -> Result<Value> {
    match op {
        "terminal_start" => start(conn, fields),
        "terminal_input" => input(fields),
        "terminal_read" => read(fields),
        "terminal_stop" => stop(fields),
        _ => bail!("invalid_request: unknown terminal operation `{op}`"),
    }
}

fn retry_pending_logged() {
    if let Err(error) = retry_pending_completions() {
        eprintln!("sivtr: {error:#}");
    }
}

fn registry() -> Result<MutexGuard<'static, Registry>> {
    REGISTRY
        .lock()
        .map_err(|_| anyhow::anyhow!("terminal session registry lock poisoned"))
}

fn prune_sessions(sessions: &mut HashMap<String, Arc<Session>>, now: Instant) {
    sessions.retain(|_, session| !session.expired(now));
    let mut done: Vec<(Instant, String)> = sessions
        .values()
        .filter(|session| session.is_done())
        .filter_map(|session| session.finished_at().map(|at| (at, session.id.clone())))
        .collect();
    if done.len() <= MAX_RETAINED_DONE {
        return;
    }
    done.sort_by_key(|(at, _)| *at);
    let excess = done.len() - MAX_RETAINED_DONE;
    for (_, id) in done.into_iter().take(excess) {
        sessions.remove(&id);
    }
}

fn lookup(id: &str) -> Result<Arc<Session>> {
    let mut registry = registry()?;
    prune_sessions(&mut registry.sessions, Instant::now());
    registry
        .sessions
        .get(id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("not_found: unknown terminal session `{id}`"))
}

/// A slot counted against `MAX_ACTIVE_SESSIONS` from before spawning until the
/// session is registered or startup fails. Dropping it releases the slot.
struct CapacityReservation {
    held: bool,
}

impl CapacityReservation {
    fn acquire(now: Instant) -> Result<Self> {
        let mut registry = registry()?;
        prune_sessions(&mut registry.sessions, now);
        let active = registry
            .sessions
            .values()
            .filter(|session| !session.is_done())
            .count()
            + registry.reserved;
        if active >= MAX_ACTIVE_SESSIONS {
            bail!("too many running terminal sessions (limit {MAX_ACTIVE_SESSIONS})");
        }
        registry.reserved += 1;
        Ok(Self { held: true })
    }

    fn release(&mut self) {
        if !self.held {
            return;
        }
        self.held = false;
        let mut registry = match REGISTRY.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        registry.reserved = registry.reserved.saturating_sub(1);
    }

    fn register(mut self, id: String, session: Arc<Session>) -> Result<()> {
        let mut registry = registry()?;
        prune_sessions(&mut registry.sessions, Instant::now());
        registry.sessions.insert(id, session);
        registry.reserved = registry.reserved.saturating_sub(1);
        self.held = false;
        Ok(())
    }
}

impl Drop for CapacityReservation {
    fn drop(&mut self) {
        self.release();
    }
}

fn require_consent(fields: &Map<String, Value>, op: &str) -> Result<()> {
    if fields.get("consent").and_then(Value::as_bool) != Some(true) {
        bail!("{op} requires explicit `consent: true`");
    }
    Ok(())
}

fn session_id(fields: &Map<String, Value>) -> Result<String> {
    let id = fields
        .get("id")
        .and_then(Value::as_str)
        .context("terminal request requires string `id`")?;
    let id = id.trim();
    if id.is_empty() {
        bail!("`id` must not be empty");
    }
    if id.chars().count() > MAX_ID_CHARS {
        bail!("`id` is too long");
    }
    if id.chars().any(char::is_control) {
        bail!("`id` contains control characters");
    }
    Ok(id.to_string())
}

fn thread_field(fields: &Map<String, Value>) -> Result<String> {
    let thread = fields
        .get("thread")
        .and_then(Value::as_str)
        .context("terminal_start requires string `thread`")?;
    if thread.trim().is_empty() {
        bail!("`thread` must not be empty");
    }
    if thread.chars().count() > MAX_THREAD_CHARS {
        bail!("`thread` is too long");
    }
    if thread.chars().any(char::is_control) {
        bail!("`thread` contains control characters");
    }
    Ok(thread.to_string())
}

fn cwd_field(fields: &Map<String, Value>) -> Result<PathBuf> {
    let cwd = fields
        .get("cwd")
        .and_then(Value::as_str)
        .context("terminal_start requires string `cwd`")?;
    if cwd.trim().is_empty() {
        bail!("`cwd` must not be empty");
    }
    if cwd.chars().count() > MAX_CWD_CHARS {
        bail!("`cwd` is too long");
    }
    if cwd.chars().any(char::is_control) {
        bail!("`cwd` contains control characters");
    }
    let path = PathBuf::from(cwd);
    if !path.is_absolute() {
        bail!("`cwd` must be an absolute path, got `{cwd}`");
    }
    let metadata =
        fs::metadata(&path).with_context(|| format!("`cwd` is not accessible: {cwd}"))?;
    if !metadata.is_dir() {
        bail!("`cwd` must be a directory: {cwd}");
    }
    Ok(path)
}

fn command_field(fields: &Map<String, Value>) -> Result<Vec<String>> {
    let value = fields
        .get("command")
        .context("terminal_start requires `command`")?;
    let Value::Array(items) = value else {
        bail!("`command` must be an argv array of strings");
    };
    if items.is_empty() {
        bail!("`command` must not be empty");
    }
    if items.len() > MAX_COMMAND_ARGS {
        bail!("`command` has too many arguments (limit {MAX_COMMAND_ARGS})");
    }
    let mut argv = Vec::with_capacity(items.len());
    let mut total_chars = 0usize;
    for (index, item) in items.iter().enumerate() {
        let arg = item
            .as_str()
            .with_context(|| format!("`command[{index}]` must be a string"))?;
        if index == 0 && arg.trim().is_empty() {
            bail!("`command[{index}]` must not be empty");
        }
        let chars = arg.chars().count();
        if chars > MAX_COMMAND_ARG_CHARS {
            bail!("`command[{index}]` is too long");
        }
        if arg.chars().any(char::is_control) {
            bail!("`command[{index}]` contains control characters");
        }
        total_chars += chars;
        if total_chars > MAX_COMMAND_TOTAL_CHARS {
            bail!("`command` is too long");
        }
        argv.push(arg.to_string());
    }
    Ok(argv)
}

fn start(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    retry_pending_logged();
    require_consent(fields, "terminal_start")?;
    let thread_id = thread_field(fields)?;
    let cwd = cwd_field(fields)?;
    let argv = command_field(fields)?;

    sivtr_core::thread::init(conn).context("initialize thread store")?;
    let thread = thread_store::get_thread(conn, &thread_id)?;
    if thread.deleted {
        bail!("thread `{thread_id}` is deleted");
    }

    let reservation = CapacityReservation::acquire(Instant::now())?;

    let Spawned {
        master,
        writer,
        child,
        scope,
        reader,
    } = spawn_pty(&cwd, &argv)?;
    let mut child_guard = ChildGuard::new(OwnedProcess { child, scope });
    let title = command_title(&argv);
    let id = match attention::start_root(conn, &thread_id, "terminal", &title, "") {
        Ok(id) => id,
        Err(error) => {
            child_guard.terminate();
            return Err(error).context("failed to record terminal activity");
        }
    };

    let session = Arc::new(Session::new(id.clone(), writer));

    let reader_session = Arc::clone(&session);
    if let Err(error) = thread::Builder::new()
        .name(format!("sivtr-term-read-{id}"))
        .spawn(move || run_reader(reader, reader_session))
    {
        child_guard.terminate();
        session.drop_writer();
        drop(master);
        record_start_failure(conn, &id, "failed to start terminal reader");
        return Err(error).context("failed to start terminal reader thread");
    }

    let waiter_session = Arc::clone(&session);
    if let Err(error) = thread::Builder::new()
        .name(format!("sivtr-term-wait-{id}"))
        .spawn(move || run_waiter(master, child_guard, waiter_session))
    {
        session.drop_writer();
        record_start_failure(conn, &id, "failed to start terminal waiter");
        return Err(error).context("failed to start terminal waiter thread");
    }

    if let Err(error) = reservation.register(id.clone(), Arc::clone(&session)) {
        session.stop_requested.store(true, Ordering::SeqCst);
        if !session.wait_done(STOP_WAIT_TIMEOUT) {
            eprintln!("sivtr: terminal session `{id}` did not stop after registration failure");
        }
        return Err(error);
    }

    Ok(json!({"id": id}))
}

fn spawn_pty(cwd: &Path, argv: &[String]) -> Result<Spawned> {
    let executable = argv
        .first()
        .context("`command` must contain an executable")?;
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .context("failed to open a pty for terminal")?;
    let reader = pair
        .master
        .try_clone_reader()
        .context("failed to acquire pty reader")?;
    let writer = pair
        .master
        .take_writer()
        .context("failed to acquire pty writer")?;
    let mut command = CommandBuilder::new(executable);
    command.args(&argv[1..]);
    command.cwd(cwd);
    command.env("TERM", "xterm-256color");
    let child = pair
        .slave
        .spawn_command(command)
        .with_context(|| format!("failed to start `{executable}` in a pty"))?;
    // Closing our copy of the slave lets the reader reach EOF after the child
    // exits; the master stays alive in the waiter until the child is reaped.
    drop(pair.slave);
    let scope = match ProcessScope::attach(child.as_ref()) {
        Ok(scope) => scope,
        Err(error) => {
            terminate_unowned_child(child, CHILD_REAP_TIMEOUT);
            return Err(error.context("failed to own terminal process tree"));
        }
    };
    Ok(Spawned {
        master: pair.master,
        writer,
        child,
        scope,
        reader,
    })
}

const CURSOR_QUERY: &[u8] = b"\x1b[6n";

fn run_reader(mut reader: Box<dyn Read + Send>, session: Arc<Session>) {
    let mut chunk = [0u8; 8192];
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        pending.extend_from_slice(&chunk[..read]);
        feed_output(&session, &mut pending, false);
    }
    feed_output(&session, &mut pending, true);
    session.mark_reader_done();
}

/// Push terminal output into the bounded buffer, stripping cursor-position
/// queries and answering them like a terminal emulator would. A query split
/// across reads stays pending until the rest arrives or the stream ends.
fn feed_output(session: &Session, pending: &mut Vec<u8>, eof: bool) {
    let mut start = 0;
    while let Some(offset) = find_subslice(&pending[start..], CURSOR_QUERY) {
        let at = start + offset;
        if at > start {
            session.push_output(&pending[start..at]);
        }
        session.respond_to_cursor_query();
        start = at + CURSOR_QUERY.len();
    }
    let rest = &pending[start..];
    let keep = if eof {
        0
    } else {
        (1..CURSOR_QUERY.len().min(rest.len() + 1))
            .rev()
            .find(|&len| rest.ends_with(&CURSOR_QUERY[..len]))
            .unwrap_or(0)
    };
    let flush_end = rest.len() - keep;
    if flush_end > 0 {
        session.push_output(&rest[..flush_end]);
    }
    let remainder = rest[flush_end..].to_vec();
    *pending = remainder;
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn run_waiter(master: Box<dyn MasterPty + Send>, mut guard: ChildGuard, session: Arc<Session>) {
    let Some(OwnedProcess { mut child, scope }) = guard.take() else {
        drop(master);
        complete_session(&session, "failed", "terminal process unavailable");
        return;
    };
    let mut status: Option<ExitStatus> = None;
    let mut wait_error: Option<String> = None;
    let mut stop_signalled = false;
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => {
                status = Some(exit);
                break;
            }
            Ok(None) => {
                if session.stop_requested.load(Ordering::SeqCst) && !stop_signalled {
                    stop_signalled = true;
                    if let Err(error) = child.kill() {
                        wait_error.get_or_insert_with(|| {
                            format!("failed to stop terminal process: {error}")
                        });
                    }
                    if let Err(error) = scope.terminate() {
                        wait_error.get_or_insert_with(|| {
                            format!("failed to stop terminal process tree: {error:#}")
                        });
                    }
                }
                thread::sleep(WAIT_POLL);
            }
            Err(error) => {
                wait_error
                    .get_or_insert_with(|| format!("failed to wait for terminal process: {error}"));
                if let Err(error) = child.kill() {
                    wait_error
                        .get_or_insert_with(|| format!("failed to stop terminal process: {error}"));
                }
                if let Err(error) = scope.terminate() {
                    wait_error.get_or_insert_with(|| {
                        format!("failed to stop terminal process tree: {error:#}")
                    });
                }
                if let Err(error) = child.wait() {
                    eprintln!("sivtr: failed to reap terminal process: {error}");
                }
                break;
            }
        }
    }
    // Never report the session stopped until every owned process in the
    // process group / job has exited, including descendants left behind by
    // the direct child.
    drop(child);
    confirm_owned_processes_exit(&scope, &mut wait_error);
    #[cfg(windows)]
    drop(scope);
    let stop_at_exit = session.stop_requested.load(Ordering::SeqCst);
    session.drop_writer();
    drop(master);
    let text = session.wait_reader_text(READER_DRAIN_TIMEOUT);
    let state = if stop_at_exit {
        "cancelled"
    } else if wait_error.is_some() || !status.as_ref().is_some_and(ExitStatus::success) {
        "failed"
    } else {
        "completed"
    };
    let detail = completion_detail(&text, state, status.as_ref(), wait_error.as_deref());
    complete_session(&session, state, &detail);
}

fn confirm_owned_processes_exit(scope: &ProcessScope, wait_error: &mut Option<String>) {
    loop {
        match scope.alive() {
            Ok(false) => return,
            Ok(true) => {
                if let Err(error) = scope.terminate() {
                    wait_error.get_or_insert_with(|| {
                        format!("failed to stop terminal process tree: {error:#}")
                    });
                }
                thread::sleep(WAIT_POLL);
            }
            Err(error) => {
                wait_error.get_or_insert_with(|| {
                    format!("failed to confirm terminal process tree exit: {error:#}")
                });
                thread::sleep(WAIT_POLL);
            }
        }
    }
}

fn complete_session(session: &Session, state: &str, detail: &str) {
    if let Err(error) = persist_completion(None, &session.id, state, detail) {
        eprintln!(
            "sivtr: terminal session `{}` completion write-back failed (retained for retry): {error:#}",
            session.id
        );
    }
    session.mark_done();
}

fn persist_completion(
    conn: Option<&Connection>,
    id: &str,
    state: &str,
    detail: &str,
) -> Result<()> {
    let result = match conn {
        Some(conn) => attention::finish(conn, id, state, detail, None),
        None => record_completion(id, state, detail),
    };
    if result.is_ok() {
        clear_pending_completion(id);
    } else {
        enqueue_pending_completion(id, state, detail);
    }
    result
}

fn record_completion(id: &str, state: &str, detail: &str) -> Result<()> {
    let conn =
        sivtr_core::archive::open().context("failed to open archive for terminal completion")?;
    attention::finish(&conn, id, state, detail, None)
}

fn record_start_failure(conn: &Connection, id: &str, detail: &str) {
    if let Err(error) = persist_completion(Some(conn), id, "failed", detail) {
        eprintln!(
            "sivtr: terminal session `{id}` startup failure write-back failed (retained for retry): {error:#}"
        );
    }
}

#[derive(Clone)]
struct PendingCompletion {
    id: String,
    state: String,
    detail: String,
}

static PENDING_COMPLETIONS: LazyLock<Mutex<Vec<PendingCompletion>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn pending_completions() -> MutexGuard<'static, Vec<PendingCompletion>> {
    PENDING_COMPLETIONS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn enqueue_pending_completion(id: &str, state: &str, detail: &str) {
    let mut pending = pending_completions();
    if let Some(existing) = pending.iter_mut().find(|item| item.id == id) {
        existing.state = state.to_string();
        existing.detail = detail.to_string();
        return;
    }
    pending.push(PendingCompletion {
        id: id.to_string(),
        state: state.to_string(),
        detail: detail.to_string(),
    });
}

fn clear_pending_completion(id: &str) {
    pending_completions().retain(|item| item.id != id);
}

fn retry_pending_completions() -> Result<()> {
    let pending = {
        let pending = pending_completions();
        if pending.is_empty() {
            return Ok(());
        }
        pending.clone()
    };
    let conn = sivtr_core::archive::open()
        .context("failed to open archive for terminal completion retry")?;
    let mut failures = Vec::new();
    for item in pending {
        match attention::finish(&conn, &item.id, &item.state, &item.detail, None) {
            Ok(()) => clear_pending_completion(&item.id),
            Err(error) => failures.push(format!("terminal session `{}`: {error:#}", item.id)),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        bail!(
            "terminal completion write-back retry failed: {}",
            failures.join("; ")
        )
    }
}

fn completion_detail(
    output: &str,
    state: &str,
    status: Option<&ExitStatus>,
    error: Option<&str>,
) -> String {
    let trimmed = output.trim_end();
    if !trimmed.is_empty() {
        return truncate_tail(trimmed, MAX_DETAIL_CHARS);
    }
    if let Some(error) = error {
        return truncate_tail(error, MAX_DETAIL_CHARS);
    }
    match (state, status) {
        ("failed", Some(status)) => format!("exited with code {}", status.exit_code()),
        ("cancelled", _) => "cancelled".to_string(),
        ("completed", _) => "completed".to_string(),
        _ => String::new(),
    }
}

fn command_title(argv: &[String]) -> String {
    truncate_head(&argv.join(" "), MAX_TITLE_CHARS)
}

fn truncate_head(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

fn truncate_tail(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let skip = count - keep;
    let mut out = String::from("…");
    out.extend(text.chars().skip(skip));
    out
}

/// Send line breaks as carriage returns, the byte a terminal emits for Enter.
/// Windows ConPTY only submits a line on CR; Unix ptys map CR back to NL via
/// ICRNL, so LF, CR and CRLF input all behave like one Enter on both platforms.
fn terminal_input_bytes(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                bytes.push(b'\r');
            }
            '\n' => bytes.push(b'\r'),
            other => {
                let mut buffer = [0u8; 4];
                bytes.extend_from_slice(other.encode_utf8(&mut buffer).as_bytes());
            }
        }
    }
    bytes
}

fn input(fields: &Map<String, Value>) -> Result<Value> {
    retry_pending_logged();
    require_consent(fields, "terminal_input")?;
    let id = session_id(fields)?;
    let text = fields
        .get("text")
        .and_then(Value::as_str)
        .context("terminal_input requires string `text`")?;
    if text.is_empty() {
        bail!("terminal_input requires non-empty `text`");
    }
    if text.chars().count() > MAX_INPUT_CHARS {
        bail!("`text` is too long");
    }
    let session = lookup(&id)?;
    if session.is_done() {
        bail!("terminal session `{id}` has already ended");
    }
    session.write_input(text)?;
    Ok(json!({"id": id}))
}

fn read(fields: &Map<String, Value>) -> Result<Value> {
    retry_pending_logged();
    let id = session_id(fields)?;
    let session = lookup(&id)?;
    let (text, done) = session.snapshot();
    Ok(json!({"text": text, "done": done}))
}

fn stop(fields: &Map<String, Value>) -> Result<Value> {
    retry_pending_logged();
    let id = session_id(fields)?;
    let session = lookup(&id)?;
    if !session.is_done() {
        session.stop_requested.store(true, Ordering::SeqCst);
        if !session.wait_done(STOP_WAIT_TIMEOUT) {
            bail!("timed out stopping terminal session `{id}`");
        }
    }
    Ok(json!({"id": id, "done": true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::EnvGuard;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

    static FIXTURE_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TerminalFixture {
        root: tempfile::TempDir,
        home: PathBuf,
        cwd: PathBuf,
        thread_id: String,
        conn: Option<Connection>,
        started: Mutex<Vec<String>>,
        _env: EnvGuard,
    }

    impl TerminalFixture {
        fn new(name: &str) -> Self {
            let env = EnvGuard::capture(&["SIVTR_HOME", "SIVTR_TERMINAL_HELPER_MODE"]);
            let seq = FIXTURE_SEQ.fetch_add(1, AtomicOrdering::Relaxed);
            let root = tempfile::Builder::new()
                .prefix(&format!("sivtr-terminal-{name}-"))
                .tempdir()
                .expect("isolated fixture root");
            let home = root.path().join("sivtr");
            let cwd = root.path().join("work");
            fs::create_dir_all(&home).expect("create isolated home");
            fs::create_dir_all(&cwd).expect("create cwd");
            std::env::set_var("SIVTR_HOME", &home);
            let conn = sivtr_core::archive::open().expect("open archive");
            // Match daemon startup, including the attached activity schema.
            super::attention::recover(&conn).expect("initialize terminal and activity stores");
            let thread_id = format!("thread-{name}-{seq}");
            conn.execute(
                "INSERT INTO studio.threads(id,head_version,title,created_at,updated_at)
                 VALUES(?1,'v1','Terminal fixture','2026-01-01T00:00:00.000Z','2026-01-01T00:00:00.000Z')",
                [&thread_id],
            )
            .expect("insert fixture thread");
            Self {
                root,
                home,
                cwd,
                thread_id,
                conn: Some(conn),
                started: Mutex::new(Vec::new()),
                _env: env,
            }
        }

        fn conn(&self) -> &Connection {
            self.conn.as_ref().expect("fixture connection")
        }

        fn activity(&self, id: &str) -> (String, String, String, String) {
            self.conn()
                .query_row(
                    "SELECT state,detail,kind,participant FROM studio.activities WHERE id=?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .expect("activity row")
        }
    }

    impl Drop for TerminalFixture {
        fn drop(&mut self) {
            let started = std::mem::take(
                &mut *self
                    .started
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            );
            if let Some(conn) = &self.conn {
                for id in started {
                    let _ = super::execute(conn, "terminal_stop", &object(json!({"id": id})));
                }
            }
            drop(self.conn.take());
        }
    }

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("object fields")
    }

    fn helper_command() -> Vec<String> {
        vec![
            std::env::current_exe()
                .expect("current test exe")
                .to_string_lossy()
                .into_owned(),
            "--exact".to_string(),
            "thread_api::terminal::tests::helper_terminal_process".to_string(),
            "--nocapture".to_string(),
        ]
    }

    fn start_fields(thread: &str, cwd: &str, command: Value, consent: Value) -> Map<String, Value> {
        object(json!({
            "thread": thread,
            "cwd": cwd,
            "command": command,
            "consent": consent,
        }))
    }

    fn start_helper(fixture: &TerminalFixture, mode: &str) -> String {
        std::env::set_var("SIVTR_TERMINAL_HELPER_MODE", mode);
        let cwd = fixture.cwd.to_string_lossy().into_owned();
        let fields = start_fields(
            &fixture.thread_id,
            &cwd,
            json!(helper_command()),
            json!(true),
        );
        let value = super::execute(fixture.conn(), "terminal_start", &fields)
            .unwrap_or_else(|error| panic!("start helper {mode}: {error:#}"));
        let id = value["id"]
            .as_str()
            .expect("terminal session id")
            .to_string();
        fixture
            .started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(id.clone());
        id
    }

    fn read_value(fixture: &TerminalFixture, id: &str) -> Value {
        super::execute(fixture.conn(), "terminal_read", &object(json!({"id": id})))
            .expect("read terminal")
    }

    fn wait_text(fixture: &TerminalFixture, id: &str, needle: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let value = read_value(fixture, id);
            if value["text"].as_str().expect("read text").contains(needle) {
                return value;
            }
            assert!(
                Instant::now() < deadline,
                "terminal output never contained `{needle}`: {value}"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }

    fn wait_done(fixture: &TerminalFixture, id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let value = read_value(fixture, id);
            if value["done"] == json!(true) {
                return value;
            }
            assert!(
                Instant::now() < deadline,
                "terminal session did not finish: {value}"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }

    #[cfg(unix)]
    fn process_alive(pid: u32) -> bool {
        let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
        if result == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }

    #[cfg(windows)]
    fn process_alive(pid: u32) -> bool {
        use winapi::um::handleapi::CloseHandle;
        use winapi::um::minwinbase::STILL_ACTIVE;
        use winapi::um::processthreadsapi::{GetExitCodeProcess, OpenProcess};
        use winapi::um::winnt::PROCESS_QUERY_LIMITED_INFORMATION;
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return false;
        }
        let mut exit_code: u32 = 0;
        let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
        let _ = unsafe { CloseHandle(handle) };
        ok != 0 && exit_code == STILL_ACTIVE
    }

    fn parse_helper_pid(text: &str, marker: &str) -> u32 {
        let (_, rest) = text
            .split_once(marker)
            .unwrap_or_else(|| panic!("marker `{marker}` missing from `{text}`"));
        let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        digits
            .parse()
            .unwrap_or_else(|error| panic!("invalid pid after `{marker}` in `{text}`: {error}"))
    }

    struct ChildProcessGuard(std::process::Child);

    impl ChildProcessGuard {
        fn spawn_helper(mode: &str) -> Self {
            let mut command =
                std::process::Command::new(std::env::current_exe().expect("current test exe"));
            command
                .args([
                    "--exact",
                    "thread_api::terminal::tests::helper_terminal_process",
                    "--nocapture",
                ])
                .env("SIVTR_TERMINAL_HELPER_MODE", mode)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            Self(command.spawn().expect("spawn independent helper"))
        }

        fn pid(&self) -> u32 {
            self.0.id()
        }
    }

    impl Drop for ChildProcessGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct DummySessions {
        ids: Vec<String>,
    }

    impl DummySessions {
        fn fill(count: usize) -> Self {
            let seq = FIXTURE_SEQ.fetch_add(1, AtomicOrdering::Relaxed);
            let mut ids = Vec::with_capacity(count);
            let mut registry = super::registry().expect("registry lock");
            for index in 0..count {
                let id = format!("dummy-session-{}-{seq}-{index}", std::process::id());
                let session = Arc::new(Session::new(id.clone(), Box::new(std::io::sink())));
                registry.sessions.insert(id.clone(), session);
                ids.push(id);
            }
            Self { ids }
        }
    }

    impl Drop for DummySessions {
        fn drop(&mut self) {
            let mut registry = match super::REGISTRY.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            for id in &self.ids {
                registry.sessions.remove(id);
            }
        }
    }

    #[test]
    fn helper_terminal_process() {
        let Ok(mode) = std::env::var("SIVTR_TERMINAL_HELPER_MODE") else {
            return;
        };
        let mut stdout = std::io::stdout();
        match mode.as_str() {
            "echo" => {
                println!("helper-output");
                let _ = stdout.flush();
            }
            "fail" => {
                println!("helper-failure-output");
                let _ = stdout.flush();
                std::process::exit(3);
            }
            "input" => {
                println!("helper-ready");
                let _ = stdout.flush();
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                let trimmed = line.trim_end_matches(['\r', '\n']);
                print!("helper-got:{trimmed}");
                let _ = stdout.flush();
            }
            "sleep" => {
                println!("helper-sleeping");
                let _ = stdout.flush();
                loop {
                    thread::sleep(Duration::from_secs(1));
                }
            }
            "spawn" | "spawn-exit" => {
                let exe = std::env::current_exe().expect("current test exe");
                let mut child = std::process::Command::new(exe)
                    .args([
                        "--exact",
                        "thread_api::terminal::tests::helper_terminal_process",
                        "--nocapture",
                    ])
                    .env("SIVTR_TERMINAL_HELPER_MODE", "sleep")
                    .spawn()
                    .expect("spawn helper grandchild");
                println!("helper-grandchild:{}", child.id());
                let _ = stdout.flush();
                if mode == "spawn-exit" {
                    // Simulate a launcher exiting before its child; the PTY owner
                    // must still terminate the descendant holding the output pipe.
                    std::process::exit(0);
                }
                child.wait().expect("wait for terminal helper descendant");
            }
            "flood" => {
                for index in 0..3_000 {
                    println!("flood-{index:05}-0123456789abcdef");
                }
                let _ = stdout.flush();
            }
            _ => {}
        }
    }

    #[test]
    fn validates_start_and_session_boundaries() {
        let fixture = TerminalFixture::new("validate");
        let cwd = fixture.cwd.to_string_lossy().into_owned();
        let command = json!(helper_command());

        let missing_consent = object(json!({
            "thread": fixture.thread_id,
            "cwd": cwd,
            "command": command,
        }));
        let error = super::execute(fixture.conn(), "terminal_start", &missing_consent)
            .expect_err("missing consent");
        assert!(format!("{error:#}").contains("consent"), "{error:#}");

        for consent in [json!(false), json!("true")] {
            let fields = start_fields(&fixture.thread_id, &cwd, command.clone(), consent);
            super::execute(fixture.conn(), "terminal_start", &fields)
                .expect_err("non-true consent");
        }

        for (thread, needle) in [("missing-thread", "unknown thread"), ("   ", "thread")] {
            let fields = start_fields(thread, &cwd, command.clone(), json!(true));
            let error = super::execute(fixture.conn(), "terminal_start", &fields)
                .expect_err("invalid thread");
            assert!(
                format!("{error:#}").contains(needle),
                "expected `{needle}` in {error:#}"
            );
        }

        fixture
            .conn()
            .execute(
                "INSERT INTO studio.threads(id,head_version,title,deleted,created_at,updated_at)
                 VALUES('deleted-thread','v1','Deleted',1,'2026-01-01T00:00:00.000Z','2026-01-01T00:00:00.000Z')",
                [],
            )
            .expect("insert deleted thread");
        let fields = start_fields("deleted-thread", &cwd, command.clone(), json!(true));
        let error =
            super::execute(fixture.conn(), "terminal_start", &fields).expect_err("deleted thread");
        assert!(format!("{error:#}").contains("deleted"), "{error:#}");

        let mut relative_cwd = start_fields(
            &fixture.thread_id,
            "relative/cwd",
            command.clone(),
            json!(true),
        );
        let error = super::execute(fixture.conn(), "terminal_start", &relative_cwd)
            .expect_err("relative cwd");
        assert!(format!("{error:#}").contains("absolute"), "{error:#}");

        let missing_cwd = fixture
            .cwd
            .join("does-not-exist")
            .to_string_lossy()
            .into_owned();
        relative_cwd = start_fields(
            &fixture.thread_id,
            &missing_cwd,
            command.clone(),
            json!(true),
        );
        let error = super::execute(fixture.conn(), "terminal_start", &relative_cwd)
            .expect_err("missing cwd");
        assert!(format!("{error:#}").contains("cwd"), "{error:#}");

        let file_cwd = fixture.root.path().join("not-a-directory.txt");
        fs::write(&file_cwd, "x").expect("write file");
        let file_fields = start_fields(
            &fixture.thread_id,
            &file_cwd.to_string_lossy(),
            command.clone(),
            json!(true),
        );
        let error =
            super::execute(fixture.conn(), "terminal_start", &file_fields).expect_err("file cwd");
        assert!(format!("{error:#}").contains("directory"), "{error:#}");

        let long_cwd = format!("{}{}", fixture.cwd.display(), "a".repeat(MAX_CWD_CHARS));
        let long_cwd_fields =
            start_fields(&fixture.thread_id, &long_cwd, command.clone(), json!(true));
        super::execute(fixture.conn(), "terminal_start", &long_cwd_fields).expect_err("long cwd");

        for (bad_command, needle) in [
            (json!("echo hi"), "argv"),
            (json!([]), "empty"),
            (json!(["exe", 7]), "string"),
            (json!(["   ", "ok"]), "empty"),
            (json!(["exe", "bad\narg"]), "control"),
            (
                json!(["exe", "a".repeat(MAX_COMMAND_ARG_CHARS + 1)]),
                "long",
            ),
            (json!([["exe"]]), "string"),
        ] {
            let fields = start_fields(&fixture.thread_id, &cwd, bad_command, json!(true));
            let error = super::execute(fixture.conn(), "terminal_start", &fields)
                .expect_err("invalid command");
            assert!(
                format!("{error:#}").contains(needle),
                "expected `{needle}` in {error:#}"
            );
        }

        let exact = start_fields(
            &fixture.thread_id,
            &cwd,
            json!(["exe", "", "   ", " ready "]),
            json!(true),
        );
        assert_eq!(
            super::command_field(&exact).expect("valid arguments"),
            ["exe", "", "   ", " ready "]
        );
        let mut too_many = vec![helper_command()[0].clone()];
        for index in 0..MAX_COMMAND_ARGS {
            too_many.push(format!("arg{index}"));
        }
        let too_many_fields = start_fields(&fixture.thread_id, &cwd, json!(too_many), json!(true));
        let error = super::execute(fixture.conn(), "terminal_start", &too_many_fields)
            .expect_err("too many args");
        assert!(format!("{error:#}").contains("too many"), "{error:#}");

        let activities_tables: i64 = fixture
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM studio.sqlite_master WHERE type='table' AND name='activities'",
                [],
                |row| row.get(0),
            )
            .expect("count activities table");
        assert_eq!(
            activities_tables, 1,
            "studio.activities table must exist before counting"
        );
        let count: i64 = fixture
            .conn()
            .query_row("SELECT COUNT(*) FROM studio.activities", [], |row| {
                row.get(0)
            })
            .expect("count activities");
        assert_eq!(count, 0);

        let long_id = "x".repeat(MAX_ID_CHARS + 1);
        let error = super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": "a", "text": "x"})),
        )
        .expect_err("missing input consent");
        assert!(format!("{error:#}").contains("consent"), "{error:#}");
        super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": "", "text": "x", "consent": true})),
        )
        .expect_err("empty id");
        super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": long_id, "text": "x", "consent": true})),
        )
        .expect_err("long id");
        super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": "a", "text": "", "consent": true})),
        )
        .expect_err("empty text");
        super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": "a", "text": "x".repeat(MAX_INPUT_CHARS + 1), "consent": true})),
        )
        .expect_err("oversized text");
        let error = super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": "not-ours", "text": "x", "consent": true})),
        )
        .expect_err("foreign input id");
        assert!(format!("{error:#}").contains("not_found"), "{error:#}");
        for op in ["terminal_read", "terminal_stop"] {
            super::execute(fixture.conn(), op, &object(json!({}))).expect_err("missing id");
            let error = super::execute(fixture.conn(), op, &object(json!({"id": "not-ours"})))
                .expect_err("foreign id");
            assert!(format!("{error:#}").contains("not_found"), "{error:#}");
        }
        let error = super::execute(fixture.conn(), "terminal_bogus", &object(json!({})))
            .expect_err("unknown op");
        assert!(format!("{error:#}").contains("unknown"), "{error:#}");
    }

    #[test]
    fn runs_command_and_records_completed_activity() {
        let fixture = TerminalFixture::new("completed");
        let id = start_helper(&fixture, "echo");
        assert!(!id.is_empty());
        let read = wait_done(&fixture, &id);
        let text = read["text"].as_str().expect("read text");
        assert!(text.contains("helper-output"), "output: {text}");
        let (state, detail, kind, participant) = fixture.activity(&id);
        assert_eq!(state, "completed");
        assert_eq!(kind, "terminal");
        assert_eq!(participant, "");
        assert!(detail.contains("helper-output"), "detail: {detail}");

        let again = read_value(&fixture, &id);
        assert_eq!(again["done"], json!(true));
        assert!(again["text"]
            .as_str()
            .expect("read text")
            .contains("helper-output"));
    }

    #[test]
    fn failing_command_marks_activity_failed() {
        let fixture = TerminalFixture::new("failed");
        let id = start_helper(&fixture, "fail");
        let read = wait_done(&fixture, &id);
        let text = read["text"].as_str().expect("read text");
        assert!(text.contains("helper-failure-output"), "output: {text}");
        let (state, detail, _, _) = fixture.activity(&id);
        assert_eq!(state, "failed");
        assert!(detail.contains("helper-failure-output"), "detail: {detail}");
    }

    #[test]
    fn sends_input_and_stops_only_owned_sessions() {
        let fixture = TerminalFixture::new("interactive");
        let id = start_helper(&fixture, "input");
        wait_text(&fixture, &id, "helper-ready");

        let error = super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": id, "text": "hello\r"})),
        )
        .expect_err("input consent required");
        assert!(format!("{error:#}").contains("consent"), "{error:#}");

        let sent = super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": id, "text": "hello\n", "consent": true})),
        )
        .expect("send terminal input");
        assert_eq!(sent["id"], json!(id));
        let read = wait_done(&fixture, &id);
        let text = read["text"].as_str().expect("read text");
        assert!(text.contains("helper-got:hello"), "output: {text}");
        assert_eq!(fixture.activity(&id).0, "completed");

        let error = super::execute(
            fixture.conn(),
            "terminal_input",
            &object(json!({"id": id, "text": "late", "consent": true})),
        )
        .expect_err("input after completion");
        assert!(
            format!("{error:#}").contains("ended")
                || format!("{error:#}").contains("no longer running"),
            "{error:#}"
        );

        let stopped_id = start_helper(&fixture, "sleep");
        wait_text(&fixture, &stopped_id, "helper-sleeping");
        let stopped = super::execute(
            fixture.conn(),
            "terminal_stop",
            &object(json!({"id": stopped_id})),
        )
        .expect("stop terminal");
        assert_eq!(stopped["id"], json!(stopped_id));
        let read = read_value(&fixture, &stopped_id);
        assert_eq!(read["done"], json!(true));
        let (state, detail, _, _) = fixture.activity(&stopped_id);
        assert_eq!(state, "cancelled");
        assert!(detail.contains("helper-sleeping"), "detail: {detail}");
    }

    #[test]
    fn bounds_output_buffer_and_completion_detail() {
        let fixture = TerminalFixture::new("flood");
        let id = start_helper(&fixture, "flood");
        let read = wait_done(&fixture, &id);
        let text = read["text"].as_str().expect("read text");
        assert!(
            text.len() <= MAX_OUTPUT_BYTES,
            "output buffer exceeded bound: {}",
            text.len()
        );
        assert!(
            !text.contains("flood-00000"),
            "oldest output was not dropped"
        );
        assert!(text.contains("flood-02999"), "newest output missing");
        let (state, detail, _, _) = fixture.activity(&id);
        assert_eq!(state, "completed");
        assert!(
            detail.chars().count() <= MAX_DETAIL_CHARS,
            "detail too long: {}",
            detail.chars().count()
        );
        assert!(
            detail.starts_with('…'),
            "detail was not truncated: {detail}"
        );
        assert!(detail.contains("flood-02999"), "detail missing tail output");
    }

    #[test]
    fn reserves_capacity_before_spawning_concurrent_sessions() {
        let fixture = TerminalFixture::new("capacity");
        let _dummies = DummySessions::fill(MAX_ACTIVE_SESSIONS - 1);
        let cwd = fixture.cwd.to_string_lossy().into_owned();
        std::env::set_var("SIVTR_TERMINAL_HELPER_MODE", "sleep");
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let barrier = Arc::clone(&barrier);
            let cwd = cwd.clone();
            let thread_id = fixture.thread_id.clone();
            let command = helper_command();
            let conn = sivtr_core::archive::open().expect("open worker archive");
            handles.push(thread::spawn(move || {
                let fields = start_fields(&thread_id, &cwd, json!(command), json!(true));
                barrier.wait();
                super::execute(&conn, "terminal_start", &fields)
                    .map(|value| {
                        value["id"]
                            .as_str()
                            .expect("terminal session id")
                            .to_string()
                    })
                    .map_err(|error| format!("{error:#}"))
            }));
        }
        let results: Vec<std::result::Result<String, String>> = handles
            .into_iter()
            .map(|handle| handle.join().expect("join terminal starter"))
            .collect();
        let started: Vec<&String> = results
            .iter()
            .filter_map(|result| result.as_ref().ok())
            .collect();
        let rejected: Vec<&String> = results
            .iter()
            .filter_map(|result| result.as_ref().err())
            .collect();
        assert_eq!(started.len(), 1, "results: {results:?}");
        assert_eq!(rejected.len(), 1, "results: {results:?}");
        assert!(
            rejected[0].contains("too many running terminal sessions"),
            "unexpected rejection: {}",
            rejected[0]
        );
        let started_id = started[0].clone();
        fixture
            .started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(started_id.clone());
        {
            let registry = super::registry().expect("registry lock");
            assert_eq!(registry.reserved, 0);
            let active = registry
                .sessions
                .values()
                .filter(|session| !session.is_done())
                .count();
            assert_eq!(active, MAX_ACTIVE_SESSIONS);
        }

        super::execute(
            fixture.conn(),
            "terminal_stop",
            &object(json!({"id": started_id})),
        )
        .expect("stop capacity session");

        let missing = start_fields(
            &fixture.thread_id,
            &cwd,
            json!(["sivtr-missing-terminal-binary-xyz"]),
            json!(true),
        );
        super::execute(fixture.conn(), "terminal_start", &missing)
            .expect_err("missing executable must release reservation");
        {
            let registry = super::registry().expect("registry lock");
            assert_eq!(registry.reserved, 0);
            let active = registry
                .sessions
                .values()
                .filter(|session| !session.is_done())
                .count();
            assert_eq!(active, MAX_ACTIVE_SESSIONS - 1);
        }

        let replacement = start_helper(&fixture, "sleep");
        wait_text(&fixture, &replacement, "helper-sleeping");
        super::execute(
            fixture.conn(),
            "terminal_stop",
            &object(json!({"id": replacement})),
        )
        .expect("stop replacement session");
    }

    #[test]
    fn stops_owned_process_tree_without_touching_other_processes() {
        let fixture = TerminalFixture::new("tree");
        let outsider = ChildProcessGuard::spawn_helper("sleep");
        let outsider_pid = outsider.pid();
        assert!(process_alive(outsider_pid), "outsider should start alive");
        let id = start_helper(&fixture, "spawn");
        let value = wait_text(&fixture, &id, "helper-grandchild:");
        let grandchild_pid = parse_helper_pid(
            value["text"].as_str().expect("read text"),
            "helper-grandchild:",
        );
        wait_text(&fixture, &id, "helper-sleeping");
        assert!(
            process_alive(grandchild_pid),
            "grandchild should be running before stop"
        );

        let stopped = super::execute(fixture.conn(), "terminal_stop", &object(json!({"id": id})))
            .expect("stop terminal tree");
        assert_eq!(stopped["id"], json!(id));
        assert_eq!(stopped["done"], json!(true));
        assert!(
            !process_alive(grandchild_pid),
            "grandchild survived terminal_stop"
        );
        assert!(
            process_alive(outsider_pid),
            "terminal_stop touched a process it did not own"
        );
        let read = read_value(&fixture, &id);
        assert_eq!(read["done"], json!(true));
        let (state, _, _, _) = fixture.activity(&id);
        assert_eq!(state, "cancelled");
    }

    #[test]
    fn stops_descendants_left_by_an_exited_child() {
        let fixture = TerminalFixture::new("leftover");
        let id = start_helper(&fixture, "spawn-exit");
        let value = wait_text(&fixture, &id, "helper-grandchild:");
        let grandchild_pid = parse_helper_pid(
            value["text"].as_str().expect("read text"),
            "helper-grandchild:",
        );
        let read = wait_done(&fixture, &id);
        assert_eq!(read["done"], json!(true));
        assert!(
            !process_alive(grandchild_pid),
            "descendant left by exited child survived completion"
        );
        let (state, _, _, _) = fixture.activity(&id);
        assert_eq!(state, "completed");
    }

    #[test]
    fn retains_failed_completion_write_back_for_retry() {
        let fixture = TerminalFixture::new("retry");
        let id = start_helper(&fixture, "sleep");
        wait_text(&fixture, &id, "helper-sleeping");
        let blocker = fixture.root.path().join("blocked-home");
        fs::write(&blocker, "not a directory").expect("write blocker");
        std::env::set_var("SIVTR_HOME", &blocker);
        let stop_result =
            super::execute(fixture.conn(), "terminal_stop", &object(json!({"id": id})));
        std::env::set_var("SIVTR_HOME", &fixture.home);
        let stopped = stop_result.expect("stop terminal despite completion write failure");
        assert_eq!(stopped["done"], json!(true));
        let (state, _, _, _) = fixture.activity(&id);
        assert_eq!(state, "running");
        assert!(
            pending_completions().iter().any(|item| item.id == id),
            "failed completion outcome was not retained"
        );

        let _ = read_value(&fixture, &id);
        let (state, detail, _, _) = fixture.activity(&id);
        assert_eq!(state, "cancelled");
        assert!(detail.contains("helper-sleeping"), "detail: {detail}");
        assert!(
            pending_completions().iter().all(|item| item.id != id),
            "pending completion was not cleared after retry"
        );
    }

    #[test]
    fn retains_failed_startup_completion_for_retry() {
        let fixture = TerminalFixture::new("startup-retry");
        let id = super::attention::start_root(
            fixture.conn(),
            &fixture.thread_id,
            "terminal",
            "startup failure",
            "",
        )
        .expect("start activity");
        fixture
            .conn()
            .pragma_update(None, "query_only", true)
            .expect("enable query_only");
        record_start_failure(fixture.conn(), &id, "failed to start terminal reader");
        fixture
            .conn()
            .pragma_update(None, "query_only", false)
            .expect("disable query_only");
        let (state, _, _, _) = fixture.activity(&id);
        assert_eq!(state, "running");
        assert!(
            pending_completions().iter().any(|item| item.id == id),
            "failed startup completion was not retained"
        );

        retry_pending_completions().expect("retry startup completion");
        let (state, detail, _, _) = fixture.activity(&id);
        assert_eq!(state, "failed");
        assert!(
            detail.contains("failed to start terminal reader"),
            "detail: {detail}"
        );
        assert!(
            pending_completions().iter().all(|item| item.id != id),
            "pending startup completion was not cleared after retry"
        );
    }
}
