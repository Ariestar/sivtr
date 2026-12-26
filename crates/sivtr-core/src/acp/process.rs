//! Process-backed ACP transport.

use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::io::{BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use super::interaction::cancel_flag;
use super::mcp::McpServerStdio;
use super::runtime::AcpClient;

/// Owned agent child plus whether it has already been terminated and reaped.
struct ChildProcess {
    child: Child,
    reaped: bool,
}

impl ChildProcess {
    fn kill_and_reap(&mut self) {
        if self.reaped {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.reaped = true;
    }
}

/// One ACP agent child process and its JSON-RPC connection.
pub struct AcpProcess {
    child: Arc<Mutex<ChildProcess>>,
    client: AcpClient<BufReader<ChildStdout>, ChildStdin>,
}

fn kill_and_reap(child: &Arc<Mutex<ChildProcess>>) {
    if let Ok(mut child) = child.lock() {
        child.kill_and_reap();
    }
}

fn timeout_secs(env: &str, default_secs: u64) -> Duration {
    let secs = std::env::var(env)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(default_secs);
    Duration::from_secs(secs)
}

impl AcpProcess {
    /// Spawn an ACP agent command.
    ///
    /// # Errors
    ///
    /// Returns an error when the process cannot be started or its stdio is not
    /// available.
    pub fn spawn(argv: &[String], cwd: Option<&Path>) -> Result<Self> {
        let Some(program) = argv.first() else {
            bail!("ACP agent command is empty");
        };
        let mut command = Command::new(program);
        command
            .args(&argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if let Some(cwd) = cwd {
            command.current_dir(cwd);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("failed to start ACP agent `{program}`"))?;
        let stdin = child
            .stdin
            .take()
            .context("ACP agent stdin is unavailable")?;
        let stdout = child
            .stdout
            .take()
            .context("ACP agent stdout is unavailable")?;
        Ok(Self {
            child: Arc::new(Mutex::new(ChildProcess {
                child,
                reaped: false,
            })),
            client: AcpClient::new(BufReader::new(stdout), stdin),
        })
    }

    fn with_timeout<T>(
        &mut self,
        timeout: Duration,
        operation: impl FnOnce(&mut AcpClient<BufReader<ChildStdout>, ChildStdin>) -> Result<T>,
    ) -> Result<T> {
        let cancel = cancel_flag();
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            kill_and_reap(&self.child);
            bail!("ACP request cancelled");
        }
        let child = Arc::clone(&self.child);
        let timed_out = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));
        let timeout_flag = Arc::clone(&timed_out);
        let cancel_flag_result = Arc::clone(&cancelled);
        let cancel_watch = cancel.clone();
        let ended = super::interaction::end_flag();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let watchdog = std::thread::spawn(move || {
            let deadline = Instant::now() + timeout;
            loop {
                let now = Instant::now();
                if now >= deadline {
                    if let Some(flag) = &ended {
                        flag.store(true, Ordering::Release);
                    }
                    kill_and_reap(&child);
                    timeout_flag.store(true, Ordering::SeqCst);
                    return;
                }
                let wait = if cancel_watch.is_some() {
                    (deadline - now).min(Duration::from_millis(20))
                } else {
                    deadline - now
                };
                match done_rx.recv_timeout(wait) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if let Some(flag) = &ended {
                    let exited = match child.lock() {
                        Ok(mut process) => match process.child.try_wait() {
                            Ok(Some(_)) => {
                                process.reaped = true;
                                true
                            }
                            Ok(None) => false,
                            Err(_) => {
                                process.kill_and_reap();
                                true
                            }
                        },
                        Err(_) => true,
                    };
                    if exited {
                        flag.store(true, Ordering::Release);
                        return;
                    }
                }
                if cancel_watch
                    .as_ref()
                    .is_some_and(|flag| flag.load(Ordering::SeqCst))
                {
                    kill_and_reap(&child);
                    cancel_flag_result.store(true, Ordering::SeqCst);
                    return;
                }
            }
        });
        let result = operation(&mut self.client);
        let _ = done_tx.send(());
        let _ = watchdog.join();
        let watchdog_cancelled = cancelled.load(Ordering::SeqCst);
        let watchdog_timed_out = timed_out.load(Ordering::SeqCst);
        if watchdog_cancelled
            || cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            if !watchdog_cancelled && !watchdog_timed_out {
                kill_and_reap(&self.child);
            }
            bail!("ACP request cancelled");
        }
        if watchdog_timed_out {
            bail!("ACP request timed out after {}s", timeout.as_secs());
        }
        result
    }

    pub fn initialize(&mut self) -> Result<Value> {
        let timeout = timeout_secs("SIVTR_ACP_INIT_TIMEOUT_SECS", 60);
        self.with_timeout(timeout, |client| client.initialize())
    }

    pub fn new_session(&mut self, cwd: &str) -> Result<String> {
        self.new_session_with_mcp(cwd, &[])
    }

    pub fn new_session_with_mcp(
        &mut self,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<String> {
        let timeout = timeout_secs("SIVTR_ACP_INIT_TIMEOUT_SECS", 60);
        self.with_timeout(timeout, |client| {
            client.new_session_with_mcp(cwd, mcp_servers)
        })
    }

    pub fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()> {
        self.load_session_with_mcp(session_id, cwd, &[])
    }

    pub fn load_session_with_mcp(
        &mut self,
        session_id: &str,
        cwd: &str,
        mcp_servers: &[McpServerStdio],
    ) -> Result<()> {
        let timeout = timeout_secs("SIVTR_ACP_INIT_TIMEOUT_SECS", 60);
        self.with_timeout(timeout, |client| {
            client.load_session_with_mcp(session_id, cwd, mcp_servers)
        })
    }

    pub fn prompt(&mut self, session_id: &str, text: &str) -> Result<Vec<Value>> {
        self.prompt_streaming(session_id, text, &mut |_| Ok(()))
    }

    pub fn prompt_streaming(
        &mut self,
        session_id: &str,
        text: &str,
        on_update: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<Vec<Value>> {
        let timeout = timeout_secs("SIVTR_ACP_PROMPT_TIMEOUT_SECS", 30 * 60);
        self.with_timeout(timeout, |client| {
            client.prompt_streaming(session_id, text, on_update)
        })
    }
}

impl Drop for AcpProcess {
    fn drop(&mut self) {
        kill_and_reap(&self.child);
        let _ = self.client.writer().flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::with_interaction;

    #[cfg(unix)]
    fn blocking_agent_argv() -> Vec<String> {
        vec!["sleep".to_string(), "30".to_string()]
    }

    #[cfg(windows)]
    fn blocking_agent_argv() -> Vec<String> {
        vec![
            "powershell.exe".to_string(),
            "-NoLogo".to_string(),
            "-NoProfile".to_string(),
            "-NonInteractive".to_string(),
            "-Command".to_string(),
            "Start-Sleep -Seconds 30".to_string(),
        ]
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn timeout_releases_an_unanswered_permission_without_user_cancellation() {
        let mut process = AcpProcess::spawn(&blocking_agent_argv(), None).expect("spawn agent");
        let cancel = Arc::new(AtomicBool::new(false));
        let result = with_interaction(
            cancel.clone(),
            |_| {
                let limit = Instant::now() + Duration::from_secs(3);
                while !crate::acp::interaction_ended() {
                    assert!(Instant::now() < limit, "permission outlived agent timeout");
                    std::thread::park_timeout(Duration::from_millis(10));
                }
                Ok(None)
            },
            || {
                process.with_timeout(Duration::from_millis(80), |_| {
                    crate::acp::interaction::permission_result(&serde_json::json!({"options":[]}))
                })
            },
        );
        assert!(result
            .expect_err("timed out")
            .to_string()
            .contains("timed out"));
        assert!(!cancel.load(Ordering::Acquire));
    }

    #[test]
    fn empty_command_is_rejected() {
        let error = match AcpProcess::spawn(&[], None) {
            Ok(_) => panic!("empty command must not spawn"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("empty"));
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn cancel_interrupts_blocked_read_and_reaps_child() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut process =
            AcpProcess::spawn(&blocking_agent_argv(), None).expect("spawn blocking agent");
        let cancel_worker = Arc::clone(&cancel);
        let worker = std::thread::spawn(move || {
            with_interaction(
                cancel_worker,
                |_| Ok(None),
                || {
                    let result = process.initialize();
                    (process, result)
                },
            )
        });
        std::thread::sleep(Duration::from_millis(250));
        let cancelled_at = Instant::now();
        cancel.store(true, Ordering::SeqCst);
        let (process, result) = worker.join().expect("worker thread joins");
        let error = result.expect_err("cancelled initialize must fail");
        assert!(error.to_string().contains("cancelled"), "{error:#}");
        assert!(
            cancelled_at.elapsed() < Duration::from_secs(5),
            "cancellation took {:?}",
            cancelled_at.elapsed()
        );
        assert!(
            process.child.lock().expect("child lock").reaped,
            "cancelled child must be killed and reaped"
        );
    }
}
