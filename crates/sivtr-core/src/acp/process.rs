//! Process-backed ACP transport.

use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::io::{BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use super::runtime::AcpClient;

/// One ACP agent child process and its JSON-RPC connection.
pub struct AcpProcess {
    child: Arc<Mutex<Child>>,
    client: AcpClient<BufReader<ChildStdout>, ChildStdin>,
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
            child: Arc::new(Mutex::new(child)),
            client: AcpClient::new(BufReader::new(stdout), stdin),
        })
    }

    fn with_timeout<T>(
        &mut self,
        timeout: Duration,
        operation: impl FnOnce(&mut AcpClient<BufReader<ChildStdout>, ChildStdin>) -> Result<T>,
    ) -> Result<T> {
        let child = Arc::clone(&self.child);
        let timed_out = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&timed_out);
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let watchdog = std::thread::spawn(move || {
            if done_rx.recv_timeout(timeout).is_err() {
                flag.store(true, Ordering::SeqCst);
                if let Ok(mut child) = child.lock() {
                    let _ = child.kill();
                }
            }
        });
        let result = operation(&mut self.client);
        let _ = done_tx.send(());
        let _ = watchdog.join();
        if timed_out.load(Ordering::SeqCst) {
            bail!("ACP request timed out after {}s", timeout.as_secs());
        }
        result
    }

    pub fn initialize(&mut self) -> Result<Value> {
        let timeout = timeout_secs("SIVTR_ACP_INIT_TIMEOUT_SECS", 60);
        self.with_timeout(timeout, |client| client.initialize())
    }

    pub fn new_session(&mut self, cwd: &str) -> Result<String> {
        let timeout = timeout_secs("SIVTR_ACP_INIT_TIMEOUT_SECS", 60);
        self.with_timeout(timeout, |client| client.new_session(cwd))
    }

    pub fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()> {
        let timeout = timeout_secs("SIVTR_ACP_INIT_TIMEOUT_SECS", 60);
        self.with_timeout(timeout, |client| client.load_session(session_id, cwd))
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
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = self.client.writer().flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_command_is_rejected() {
        let error = match AcpProcess::spawn(&[], None) {
            Ok(_) => panic!("empty command must not spawn"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("empty"));
    }
}
