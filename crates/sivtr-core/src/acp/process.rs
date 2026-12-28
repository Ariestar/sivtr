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

mod process_tree;

/// Owned agent child plus whether it has already been terminated and reaped.
struct ChildProcess {
    child: Child,
    tree: process_tree::ProcessTree,
    reaped: bool,
}

impl ChildProcess {
    /// Terminate every process in this run's isolated tree, then reap the
    /// launcher. Descendants that inherited stdout are killed before `wait`
    /// so blocked pipe reads observe EOF.
    fn kill_and_reap(&mut self) {
        if self.reaped {
            return;
        }
        self.tree.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.reaped = true;
    }

    /// The launcher was already reaped by `try_wait`; terminate descendants
    /// still attached to its process group or job object.
    fn terminate_remaining_tree(&mut self) {
        self.tree.terminate();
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
        process_tree::ProcessTree::configure(&mut command);
        let mut child = command
            .spawn()
            .with_context(|| format!("failed to start ACP agent `{program}`"))?;
        let tree = match process_tree::ProcessTree::attach(&child) {
            Ok(tree) => tree,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(anyhow::Error::new(error).context(format!(
                    "failed to isolate ACP agent `{program}` process tree"
                )));
            }
        };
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
                tree,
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
                                process.terminate_remaining_tree();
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

    /// Launcher that starts a descendant inheriting stdout, writes `ready`
    /// once that descendant runs, and keeps the launcher alive. The
    /// descendant polls for `release`; when it sees it, it writes `done`.
    #[cfg(unix)]
    fn descendant_launcher_argv() -> Vec<String> {
        vec![
            "sh".to_string(),
            "-c".to_string(),
            "(echo ready > ready; i=0; while [ ! -f release ] && [ \"$i\" -lt 600 ]; do sleep 0.05; i=$((i+1)); done; if [ -f release ]; then echo survived > done; fi) & wait".to_string(),
        ]
    }

    #[cfg(windows)]
    fn descendant_launcher_argv() -> Vec<String> {
        vec![
            "cmd.exe".to_string(),
            "/C".to_string(),
            "start /B powershell.exe -NoLogo -NoProfile -NonInteractive -File descendant.ps1 & ping -n 30 127.0.0.1 >nul".to_string(),
        ]
    }

    #[cfg(unix)]
    fn write_descendant_script(_dir: &Path) {}

    #[cfg(windows)]
    fn write_descendant_script(dir: &Path) {
        let script = "\
[System.IO.File]::WriteAllText('ready', 'ready')\n\
$deadline = (Get-Date).AddSeconds(30)\n\
while (-not (Test-Path -LiteralPath 'release') -and (Get-Date) -lt $deadline) {\n\
    Start-Sleep -Milliseconds 50\n\
}\n\
if (Test-Path -LiteralPath 'release') {\n\
    [System.IO.File]::WriteAllText('done', 'survived')\n\
}\n";
        std::fs::write(dir.join("descendant.ps1"), script).expect("write descendant script");
    }

    #[cfg(any(unix, windows))]
    fn wait_for_ready(path: &Path) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !path.exists() {
            assert!(
                Instant::now() < deadline,
                "descendant never wrote {}",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Release a possibly surviving descendant and fail if it writes `done`.
    #[cfg(any(unix, windows))]
    fn assert_descendant_terminated(release: &Path, done: &Path) {
        std::fs::write(release, b"release").expect("write release marker");
        let deadline = Instant::now() + Duration::from_millis(800);
        while Instant::now() < deadline {
            assert!(
                !done.exists(),
                "descendant survived cleanup and wrote {}",
                done.display()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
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

    #[cfg(any(unix, windows))]
    #[test]
    fn cancel_terminates_descendant_holding_stdout_pipe() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_descendant_script(dir.path());
        let ready = dir.path().join("ready");
        let release = dir.path().join("release");
        let done = dir.path().join("done");
        let cancel = Arc::new(AtomicBool::new(false));
        let mut process = AcpProcess::spawn(&descendant_launcher_argv(), Some(dir.path()))
            .expect("spawn launcher");
        wait_for_ready(&ready);
        let cancel_worker = Arc::clone(&cancel);
        let (outcome_tx, outcome_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let outcome = with_interaction(
                cancel_worker,
                |_| Ok(None),
                || {
                    let result = process.initialize();
                    (process, result)
                },
            );
            let _ = outcome_tx.send(outcome);
        });
        std::thread::sleep(Duration::from_millis(200));
        let cancelled_at = Instant::now();
        cancel.store(true, Ordering::SeqCst);
        let (process, result) = match outcome_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(outcome) => outcome,
            Err(_) => {
                let _ = std::fs::write(&release, b"release");
                panic!("descendant held stdout open past cancellation");
            }
        };
        worker.join().expect("worker thread joins");
        let error = result.expect_err("cancelled initialize must fail");
        assert!(error.to_string().contains("cancelled"), "{error:#}");
        assert!(
            cancelled_at.elapsed() < Duration::from_secs(5),
            "cancellation took {:?}",
            cancelled_at.elapsed()
        );
        assert!(
            process.child.lock().expect("child lock").reaped,
            "cancelled process tree must be killed and reaped"
        );
        drop(process);
        assert_descendant_terminated(&release, &done);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn timeout_terminates_descendant_holding_stdout_pipe() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_descendant_script(dir.path());
        let ready = dir.path().join("ready");
        let release = dir.path().join("release");
        let done = dir.path().join("done");
        let mut process = AcpProcess::spawn(&descendant_launcher_argv(), Some(dir.path()))
            .expect("spawn launcher");
        wait_for_ready(&ready);
        let (outcome_tx, outcome_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let cancel = Arc::new(AtomicBool::new(false));
            let outcome = with_interaction(
                cancel,
                |_| Ok(None),
                || {
                    let result = process
                        .with_timeout(Duration::from_millis(200), |client| client.initialize());
                    (process, result)
                },
            );
            let _ = outcome_tx.send(outcome);
        });
        let (process, result) = match outcome_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(outcome) => outcome,
            Err(_) => {
                let _ = std::fs::write(&release, b"release");
                panic!("descendant held stdout open past timeout");
            }
        };
        worker.join().expect("worker thread joins");
        let error = result.expect_err("timed out initialize must fail");
        assert!(error.to_string().contains("timed out"), "{error:#}");
        assert!(
            process.child.lock().expect("child lock").reaped,
            "timed out process tree must be killed and reaped"
        );
        drop(process);
        assert_descendant_terminated(&release, &done);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn drop_terminates_descendant_holding_stdout_pipe() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_descendant_script(dir.path());
        let ready = dir.path().join("ready");
        let release = dir.path().join("release");
        let done = dir.path().join("done");
        let process = AcpProcess::spawn(&descendant_launcher_argv(), Some(dir.path()))
            .expect("spawn launcher");
        let child = Arc::clone(&process.child);
        wait_for_ready(&ready);
        drop(process);
        assert!(
            child.lock().expect("child lock").reaped,
            "dropped process tree must be killed and reaped"
        );
        assert_descendant_terminated(&release, &done);
    }
}
