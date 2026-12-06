use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use fs2::FileExt;
use sivtr_core::workspace;

use super::protocol::{
    DaemonInfo, DaemonStatus, LocalEnvelope, LocalRequest, LocalResponse, PROTOCOL_VERSION,
};

pub fn daemon_info_path() -> PathBuf {
    workspace::home_dir().join("daemon.json")
}

pub fn daemon_lock_path() -> PathBuf {
    workspace::home_dir().join("daemon.lock")
}

pub fn daemon_log_path() -> PathBuf {
    workspace::home_dir().join("daemon.log")
}

pub fn read_daemon_info() -> Result<DaemonInfo> {
    let path = daemon_info_path();
    let text = std::fs::read_to_string(&path)
        .with_context(|| "sivtr daemon is not running; run `sivtr serve start`")?;
    serde_json::from_str(&text)
        .with_context(|| format!("Invalid daemon state at {}", path.display()))
}

pub fn write_daemon_info(info: &DaemonInfo) -> Result<()> {
    let path = daemon_info_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec_pretty(info)?)?;
    restrict_file(&temporary)?;
    std::fs::rename(&temporary, &path)?;
    restrict_file(&path)?;
    Ok(())
}

/// Delete the daemon control file, tolerating a missing file. The one
/// removal path for `daemon.json`, shared by shutdown and clean starts.
pub fn remove_daemon_info() -> Result<()> {
    let path = daemon_info_path();
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("Failed to remove {}", path.display())),
    }
}

/// Default read timeout for daemon control calls.
const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);

pub fn call(request: LocalRequest) -> Result<LocalResponse> {
    call_with_read_timeout(request, DEFAULT_READ_TIMEOUT)
}

/// Call a state operation exposed by the local daemon.
pub fn web(request: LocalRequest) -> Result<serde_json::Value> {
    super::launch::ensure_running()?;
    match call_with_read_timeout(request, Duration::from_secs(1800))? {
        LocalResponse::WebJson(value) => Ok(value),
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

/// Like [`call`], but caps how long we wait for the daemon response.
///
/// Useful for interactive multi-source loads: a stuck peer should fail this
/// source without blocking the whole browser for the default 30s read timeout.
pub fn call_with_read_timeout(
    request: LocalRequest,
    read_timeout: Duration,
) -> Result<LocalResponse> {
    let info = read_daemon_info()?;
    exchange(&info, request, PROTOCOL_VERSION, read_timeout)
}

/// Ask an older daemon to stop using the protocol it still speaks.
pub fn shutdown_legacy(protocol_version: u32) -> Result<()> {
    let info = read_daemon_info()?;
    match exchange(
        &info,
        LocalRequest::Shutdown,
        protocol_version,
        DEFAULT_READ_TIMEOUT,
    )? {
        LocalResponse::Ok => Ok(()),
        LocalResponse::Error { message } => bail!(message),
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

fn exchange(
    info: &DaemonInfo,
    request: LocalRequest,
    protocol_version: u32,
    read_timeout: Duration,
) -> Result<LocalResponse> {
    trait ReadWrite: std::io::Read + std::io::Write {}
    impl<T: std::io::Read + std::io::Write> ReadWrite for T {}

    #[cfg(windows)]
    if info.transport == "pipe" {
        return exchange_pipe(info, request, protocol_version, read_timeout);
    }

    let mut stream: Box<dyn ReadWrite> = if info.transport == "pipe" {
        #[cfg(windows)]
        {
            let name = info
                .socket
                .as_deref()
                .context("daemon pipe name is missing")?;
            let stream = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(name)
                .with_context(|| "sivtr daemon is not responding; run `sivtr serve restart`")?;
            Box::new(stream)
        }
        #[cfg(not(windows))]
        {
            bail!("named pipe daemon transport is not supported on this platform");
        }
    } else if info.transport == "unix" {
        #[cfg(unix)]
        {
            use std::os::unix::net::UnixStream;
            let path = info
                .socket
                .as_deref()
                .context("daemon socket path is missing")?
                .to_string();
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(UnixStream::connect(path));
            });
            let stream = receiver
                .recv_timeout(Duration::from_secs(2))
                .context("sivtr daemon is not responding; run `sivtr serve restart`")?
                .with_context(|| "sivtr daemon is not responding; run `sivtr serve restart`")?;
            stream.set_read_timeout(Some(read_timeout))?;
            stream.set_write_timeout(Some(Duration::from_secs(5)))?;
            Box::new(stream)
        }
        #[cfg(not(unix))]
        {
            bail!("unix daemon transport is not supported on this platform");
        }
    } else {
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), info.port);
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
            .with_context(|| "sivtr daemon is not responding; run `sivtr serve restart`")?;
        stream.set_read_timeout(Some(read_timeout))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        Box::new(stream)
    };
    let envelope = LocalEnvelope {
        token: info.token.clone(),
        protocol_version,
        request,
    };
    serde_json::to_writer(&mut stream, &envelope)?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .context("Daemon closed the local control connection")?;
    let response: LocalResponse =
        serde_json::from_str(&line).context("Invalid response from sivtr daemon")?;
    match response {
        LocalResponse::Error { message } => Err(anyhow::anyhow!(message)),
        response => Ok(response),
    }
}

#[cfg(windows)]
fn exchange_pipe(
    info: &DaemonInfo,
    request: LocalRequest,
    protocol_version: u32,
    read_timeout: Duration,
) -> Result<LocalResponse> {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::mpsc;

    let name = info
        .socket
        .as_deref()
        .context("daemon pipe name is missing")?;
    let mut stream = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name)
        .with_context(|| "sivtr daemon is not responding; run `sivtr serve restart`")?;
    let envelope = LocalEnvelope {
        token: info.token.clone(),
        protocol_version,
        request,
    };
    serde_json::to_writer(&mut stream, &envelope)?;
    stream.write_all(
        b"
",
    )?;
    stream.flush()?;

    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stream)
            .read_line(&mut line)
            .context("Daemon closed the local control connection")
            .and_then(|_| {
                serde_json::from_str::<LocalResponse>(&line)
                    .context("Invalid response from sivtr daemon")
            });
        let _ = sender.send(result);
    });
    let response = receiver
        .recv_timeout(read_timeout)
        .context("sivtr daemon request timed out; run `sivtr serve restart`")??;
    match response {
        LocalResponse::Error { message } => Err(anyhow::anyhow!(message)),
        response => Ok(response),
    }
}

/// Preserve control errors while the daemon still holds its lifetime lock.
pub fn status() -> Result<Option<DaemonStatus>> {
    match call(LocalRequest::Status) {
        Ok(LocalResponse::Status(status)) => Ok(Some(status)),
        Ok(response) => bail!("Unexpected daemon response: {response:?}"),
        Err(error) if daemon_lock_held()? => Err(error).with_context(|| {
            format!(
                "Daemon is starting or unresponsive; inspect {}",
                daemon_log_path().display()
            )
        }),
        Err(_) => Ok(None),
    }
}

/// The daemon holds this lock from startup through shutdown.
pub fn daemon_lock_held() -> Result<bool> {
    let lock = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(daemon_lock_path())
    {
        Ok(lock) => lock,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error).context("Failed to open daemon lock"),
    };
    match lock.try_lock_exclusive() {
        Ok(()) => Ok(false),
        Err(error) if lock_contended(&error) => Ok(true),
        Err(error) => Err(error).context("Failed to check daemon lock"),
    }
}

fn lock_contended(error: &std::io::Error) -> bool {
    error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
}

/// Exclusive guard for the daemon's lifetime lock. Dropping it releases the lock.
pub struct DaemonLock(std::fs::File);

impl DaemonLock {
    /// Take the lifetime lock without waiting. `None` means another daemon owns it.
    pub fn try_acquire() -> Result<Option<Self>> {
        let path = daemon_lock_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create {}", parent.display()))?;
        }
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .with_context(|| format!("Failed to open {}", path.display()))?;
        match lock.try_lock_exclusive() {
            Ok(()) => Ok(Some(Self(lock))),
            Err(error) if lock_contended(&error) => Ok(None),
            Err(error) => Err(error).context("Failed to lock daemon lifetime state"),
        }
    }
}

impl Drop for DaemonLock {
    fn drop(&mut self) {
        // Closing the handle releases the lock too; this keeps the release
        // explicit at the guard boundary.
        let _ = self.0.unlock();
    }
}

pub fn running() -> bool {
    matches!(
        call_with_read_timeout(LocalRequest::Status, DEFAULT_READ_TIMEOUT),
        Ok(LocalResponse::Status(_))
    )
}

#[cfg(unix)]
fn restrict_file(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_file(_path: &std::path::Path) -> Result<()> {
    Ok(())
}
