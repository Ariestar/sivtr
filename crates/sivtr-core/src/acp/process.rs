//! Process-backed ACP transport.

use anyhow::{Context, Result};
use serde_json::Value;
use std::io::{BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use super::runtime::AcpClient;

/// One ACP agent child process and its JSON-RPC connection.
pub struct AcpProcess {
    child: Child,
    client: AcpClient<BufReader<ChildStdout>, ChildStdin>,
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
            anyhow::bail!("ACP agent command is empty");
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
            child,
            client: AcpClient::new(BufReader::new(stdout), stdin),
        })
    }

    pub fn initialize(&mut self) -> Result<Value> {
        self.client.initialize()
    }

    pub fn new_session(&mut self, cwd: &str) -> Result<String> {
        self.client.new_session(cwd)
    }

    pub fn load_session(&mut self, session_id: &str, cwd: &str) -> Result<()> {
        self.client.load_session(session_id, cwd)
    }

    pub fn prompt(&mut self, session_id: &str, text: &str) -> Result<Vec<Value>> {
        self.client.prompt(session_id, text)
    }

    pub fn prompt_streaming(
        &mut self,
        session_id: &str,
        text: &str,
        on_update: &mut dyn FnMut(&Value) -> Result<()>,
    ) -> Result<Vec<Value>> {
        self.client.prompt_streaming(session_id, text, on_update)
    }
}

impl Drop for AcpProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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
