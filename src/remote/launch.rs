//! Daemon lifecycle: start, stop, status, and on-demand startup.
//!
//! This lives beside the daemon runtime, not in the CLI command surface, so
//! query sources and the local IPC client can ensure the daemon without
//! importing `commands::remote::serve`.

use std::fs::OpenOptions;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use crate::output;
use crate::remote::ipc;
use crate::remote::protocol::{env_fingerprint, LocalRequest, LocalResponse, PROTOCOL_VERSION};

/// Start the daemon if needed. Used by share/remote and remote query sources
/// so users do not run `serve start` first.
pub fn ensure_running() -> Result<()> {
    start(false)
}

/// Start a daemon only after confirming that no active daemon needs its control file.
pub fn start(verbose: bool) -> Result<()> {
    if let Ok(info) = ipc::read_daemon_info() {
        if info.env_fingerprint != env_fingerprint() && ipc::status().ok().flatten().is_some() {
            stop()?;
        }
    }
    match ipc::status() {
        Ok(Some(daemon)) => {
            // Restart an older protocol before sending requests it cannot deserialize.
            if daemon.protocol_version == PROTOCOL_VERSION {
                if verbose {
                    output::success("sivtr daemon is already running");
                    return status();
                }
                return Ok(());
            }
            stop()?;
        }
        Ok(None) => {}
        Err(error) => {
            let Some(info) = ipc::read_daemon_info().ok() else {
                return Err(error);
            };
            if info.protocol_version == PROTOCOL_VERSION {
                return Err(error);
            }
            let version = if info.protocol_version == 0 {
                2
            } else {
                info.protocol_version
            };
            ipc::shutdown_legacy(version)?;
            wait_for_stop()?;
        }
    }
    // The child writes daemon.json atomically; deleting it here races a concurrent start.
    let log_path = ipc::daemon_log_path();
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("Failed to open {}", log_path.display()))?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("serve-daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    detach(&mut command);
    {
        // A detached child on Windows inherits inheritable handles, including
        // the parent's piped stdout/stderr from Node/Bun. Clear inheritance on
        // our own std handles while spawning so those pipes close with us.
        #[cfg(windows)]
        let _inherit_guard = StdHandleInheritanceGuard::clear();
        command.spawn().context("Failed to start sivtr daemon")?;
    }

    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if ipc::running() {
            if verbose {
                output::success("sivtr daemon started");
                return status();
            }
            output::info("started sivtr daemon");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!(
        "sivtr daemon did not become ready; inspect {}",
        log_path.display()
    )
}

/// Request shutdown and wait for the daemon to release its lifetime lock.
pub fn stop() -> Result<()> {
    if ipc::status()?.is_none() {
        // Hold the lifetime lock across the recheck so a concurrent start
        // cannot publish fresh daemon state into the removal window.
        let Some(_lock) = ipc::DaemonLock::try_acquire()? else {
            bail!(
                "sivtr daemon is starting; inspect {}",
                ipc::daemon_log_path().display()
            );
        };
        match ipc::call(LocalRequest::Status) {
            Ok(LocalResponse::Status(_)) => {
                bail!("sivtr daemon started while stopping; run `sivtr serve stop` again")
            }
            Ok(response) => bail!("Unexpected daemon response: {response:?}"),
            Err(_) => {}
        }
        ipc::remove_daemon_info()?;
        output::warning("sivtr daemon is not running");
        return Ok(());
    }
    match ipc::call(LocalRequest::Shutdown)? {
        LocalResponse::Ok => {}
        response => bail!("Unexpected daemon response: {response:?}"),
    }
    wait_for_stop()
}

fn wait_for_stop() -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if !ipc::daemon_lock_held()? {
            output::success("sivtr daemon stopped");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("sivtr daemon did not stop cleanly")
}

/// Print daemon status, reporting control errors instead of claiming it stopped.
pub fn status() -> Result<()> {
    let startup = crate::remote::startup::status().ok().map(|startup| {
        if startup.enabled {
            format!("enabled ({})", startup.path.display())
        } else {
            "disabled".to_string()
        }
    });
    let Some(status) = ipc::status()? else {
        output::plain("stopped");
        if let Some(startup) = startup {
            output::detail("autostart", startup);
        }
        return Ok(());
    };
    output::plain("running");
    if let Some(startup) = startup {
        output::detail("autostart", startup);
    }
    output::detail("device", status.device_name);
    output::detail("node", status.node_id);
    output::detail("started", status.started_at);
    output::detail("mode", "default (n0 discovery + relay)");
    let relays: Vec<String> = status
        .endpoint
        .relay_urls()
        .map(|url| url.to_string())
        .collect();
    let direct = status.endpoint.ip_addrs().count();
    if relays.is_empty() {
        output::detail("relay", "none yet");
    } else {
        output::detail("relay", relays.join(", "));
    }
    output::detail("direct", format!("{direct} address(es)"));
    output::detail("shares", status.shares.to_string());
    output::detail("peers", status.peers.to_string());
    Ok(())
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

/// Temporarily clear inheritance on this process's standard handles so a
/// detached daemon does not keep a caller's pipes open after `serve start`
/// exits. Flags are restored when the guard drops.
#[cfg(windows)]
struct StdHandleInheritanceGuard(Vec<(winapi::um::winnt::HANDLE, u32)>);

#[cfg(windows)]
impl StdHandleInheritanceGuard {
    fn clear() -> Self {
        use winapi::um::handleapi::{GetHandleInformation, SetHandleInformation};
        use winapi::um::processenv::GetStdHandle;
        use winapi::um::winbase::{
            HANDLE_FLAG_INHERIT, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        let mut saved = Vec::new();
        for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: these calls only inspect or update inheritance flags on
            // this process's standard handles.
            unsafe {
                let handle = GetStdHandle(id);
                if handle.is_null() || handle as isize == -1 {
                    continue;
                }
                let mut flags = 0_u32;
                if GetHandleInformation(handle, &mut flags) == 0 {
                    continue;
                }
                if flags & HANDLE_FLAG_INHERIT != 0
                    && SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) != 0
                {
                    saved.push((handle, flags));
                }
            }
        }
        Self(saved)
    }
}

#[cfg(windows)]
impl Drop for StdHandleInheritanceGuard {
    fn drop(&mut self) {
        use winapi::um::handleapi::SetHandleInformation;
        use winapi::um::winbase::HANDLE_FLAG_INHERIT;
        for (handle, flags) in self.0.drain(..) {
            // SAFETY: the handle was valid when saved; restore its flag.
            unsafe {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, flags & HANDLE_FLAG_INHERIT);
            }
        }
    }
}

#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}
