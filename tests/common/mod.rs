//! Shared isolated fixtures for cross-entry Studio integration tests.
//!
//! Every fixture creates its own temporary root, points `SIVTR_HOME`, `HOME`,
//! `USERPROFILE`, and every agent provider home at that root (including
//! `QODER_HOME` and `QODER_CN_HOME`), disables the daemon's background
//! capture, and starts only this repository's compiled binary. The daemon runs
//! with relay/discovery disabled so tests make no outbound network calls.

#![allow(dead_code)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use sivtr::remote::protocol::{DaemonInfo, LocalRequest, LocalResponse, PROTOCOL_VERSION};

/// Directory-valued provider roots and config homes. Each maps to a dedicated
/// directory under the isolated temp root. On Windows `dirs::home_dir()` and
/// friends use known folders that ignore `HOME`/`USERPROFILE`, so every
/// provider that supports an override must be listed here to keep discovery
/// inside the temp root.
pub const ISOLATED_HOME_DIR_VARS: &[&str] = &[
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "COMMANDCODE_HOME",
    "CURSOR_HOME",
    "DSH_HOME",
    "GEMINI_HOME",
    "GOOSE_PATH_ROOT",
    "GROK_HOME",
    "HERMES_HOME",
    "OPENCLAW_STATE_DIR",
    "OPENCLAW_HOME",
    "OPENCODE_HOME",
    "PI_CODING_AGENT_DIR",
    "PI_CODING_AGENT_SESSION_DIR",
    "QODER_HOME",
    "QODER_CN_HOME",
    "QWEN_HOME",
    "T3_HOME",
    "ZCODE_HOME",
    "AIDER_DIR",
    "KIMI_DIR",
    "KIMI_WORK_DIR",
    "KIRO_SESSIONS_DIR",
    "OPENHANDS_CONVERSATIONS_DIR",
    "POOLSIDE_DIR",
    "ROOCODE_DIR",
    "TRAE_DIR",
    "TRAEX_SESSIONS_DIR",
    "VSCODE_COPILOT_DIR",
    "WINDSURF_DIR",
    "ZED_DIR",
];

/// File-valued provider overrides: environment variable name and the relative
/// file path it receives under the isolated temp root.
pub const ISOLATED_HOME_FILE_VARS: &[(&str, &str)] = &[
    ("OPENCLAW_CONFIG_PATH", "openclaw_config/openclaw.json"),
    ("OPENCODE_DB", "opencode/opencode.db"),
    ("SIVTR_T3_DB", "t3/userdata/statev2.sqlite"),
];

const SENSITIVE_ENV_VARS: &[&str] = &[
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_REGION",
    "SIVTR_S3_REGION",
    "SIVTR_S3_ENDPOINT",
    "SIVTR_WEB_TENANTS",
    "CODEX_THREAD_ID",
];

/// Point every provider root at `root`: directory overrides at dedicated
/// subdirectories, file overrides at dedicated files.
pub fn apply_isolated_provider_env(command: &mut Command, root: &Path) {
    for name in ISOLATED_HOME_DIR_VARS {
        command.env(name, root.join(name.to_ascii_lowercase()));
    }
    for (name, relative) in ISOLATED_HOME_FILE_VARS {
        command.env(name, root.join(relative));
    }
}

/// A fully isolated temporary Studio environment backed by the compiled
/// repository binary.
pub struct StudioEnv {
    _temp: tempfile::TempDir,
    root: PathBuf,
    sivtr_home: PathBuf,
    binary: PathBuf,
}

impl StudioEnv {
    pub fn new() -> Result<Self> {
        let binary = PathBuf::from(env!("CARGO_BIN_EXE_sivtr"));
        if !binary.is_file() {
            bail!(
                "compiled repository binary is missing: {}",
                binary.display()
            );
        }
        let temp = tempfile::tempdir().context("create isolated studio temp root")?;
        let root = temp.path().to_path_buf();
        let root_canon = fs::canonicalize(&root).context("canonicalize isolated temp root")?;
        let temp_root =
            fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
        if !root_canon.starts_with(&temp_root) {
            bail!(
                "isolated studio root must stay under the temp directory: {}",
                root.display()
            );
        }
        if let Some(real_home) = dirs::home_dir() {
            let real_home = fs::canonicalize(&real_home).unwrap_or(real_home);
            if root_canon == real_home || root_canon.starts_with(real_home.join(".sivtr")) {
                bail!(
                    "isolated studio root overlaps the user profile: {}",
                    root.display()
                );
            }
        }
        let sivtr_home = root.join("sivtr");
        fs::create_dir_all(&sivtr_home).context("create isolated SIVTR_HOME")?;
        // Background capture would scan provider stores and run retention on a
        // timer; disable it so the isolated daemon is deterministic.
        fs::write(
            sivtr_home.join("config.toml"),
            "[capture]\nenabled = false\n",
        )
        .context("write isolated config")?;
        let env = Self {
            _temp: temp,
            root,
            sivtr_home,
            binary,
        };
        for name in ISOLATED_HOME_DIR_VARS {
            env.validate_isolated_path(name, &env.agent_home(name), false)?;
        }
        for (name, relative) in ISOLATED_HOME_FILE_VARS {
            env.validate_isolated_path(name, &env.agent_file(relative), true)?;
        }
        Ok(env)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn home(&self) -> &Path {
        &self.sivtr_home
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    fn agent_home(&self, name: &str) -> PathBuf {
        self.root.join(name.to_ascii_lowercase())
    }

    fn agent_file(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn validate_isolated_path(&self, label: &str, path: &Path, expect_file: bool) -> Result<()> {
        if !path.is_absolute() || !path.starts_with(&self.root) {
            bail!(
                "isolated path for {label} escaped the isolated root: {}",
                path.display()
            );
        }
        let relative = path
            .strip_prefix(&self.root)
            .with_context(|| format!("isolated path for {label} is outside the temp root"))?;
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
        {
            bail!(
                "isolated path for {label} must stay inside the temp root: {}",
                path.display()
            );
        }
        if expect_file && path.file_name().is_none() {
            bail!(
                "isolated file override for {label} has no file name: {}",
                path.display()
            );
        }
        Ok(())
    }

    pub fn apply_env(&self, command: &mut Command) {
        command
            .current_dir(&self.root)
            .env("SIVTR_HOME", &self.sivtr_home)
            .env("HOME", &self.root)
            .env("USERPROFILE", &self.root)
            .env("SIVTR_DAEMON_OFFLINE", "1")
            .env("SIVTR_DEVICE_NAME", "studio-test");
        apply_isolated_provider_env(command, &self.root);
        for name in SENSITIVE_ENV_VARS {
            command.env_remove(name);
        }
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.binary);
        command.args(args);
        self.apply_env(&mut command);
        command
    }

    pub fn cli_output(&self, args: &[&str], stdin: Option<&str>) -> Result<Output> {
        let mut command = self.command(args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        if stdin.is_some() {
            command.stdin(Stdio::piped());
        } else {
            command.stdin(Stdio::null());
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("spawn compiled sivtr {}", args.join(" ")))?;
        if let Some(input) = stdin {
            let mut handle = child.stdin.take().context("open child stdin")?;
            handle
                .write_all(input.as_bytes())
                .context("write child stdin")?;
        }
        child
            .wait_with_output()
            .context("wait for compiled sivtr process")
    }

    pub fn cli(&self, args: &[&str], stdin: Option<&str>) -> Result<Output> {
        let output = self.cli_output(args, stdin)?;
        if !output.status.success() {
            bail!(
                "sivtr {} failed with {}: {}",
                args.join(" "),
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(output)
    }

    pub fn cli_json(&self, args: &[&str], stdin: Option<&str>) -> Result<Value> {
        let output = self.cli(args, stdin)?;
        serde_json::from_slice(&output.stdout)
            .with_context(|| format!("parse JSON from sivtr {}", args.join(" ")))
    }

    pub fn studio(&self, request: &Value) -> Result<Value> {
        self.cli_json(&["studio"], Some(&request.to_string()))
    }

    pub fn seed_history(&self, shell: &str, name: &str, text: &str) -> Result<String> {
        let path = self.root.join(format!("{name}.history"));
        fs::write(&path, text)
            .with_context(|| format!("write history fixture {}", path.display()))?;
        let path = path.to_str().context("history fixture path is UTF-8")?;
        let report = self.cli_json(
            &[
                "import", "history", "--shell", shell, "--path", path, "--json",
            ],
            None,
        )?;
        report["session_id"]
            .as_str()
            .map(str::to_string)
            .context("history import returned no session_id")
    }

    pub fn start_daemon(&self) -> Result<DaemonInfo> {
        // Do not pipe stdio here: the detached daemon may inherit Windows pipe
        // handles from this process, keeping a pipe open after `serve start` exits.
        let status = self
            .command(&["serve", "start"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("run compiled sivtr serve start")?;
        if !status.success() {
            bail!("sivtr serve start failed: {status}");
        }
        self.daemon_info()
    }

    pub fn stop_daemon(&self) -> Result<()> {
        let _ = self.cli_output(&["serve", "stop"], None);
        self.kill_stale_daemon();
        Ok(())
    }

    pub fn restart_daemon(&self) -> Result<DaemonInfo> {
        self.stop_daemon()?;
        self.start_daemon()
    }

    pub fn daemon_info(&self) -> Result<DaemonInfo> {
        let path = self.sivtr_home.join("daemon.json");
        let text = fs::read_to_string(&path)
            .with_context(|| format!("read daemon info {}", path.display()))?;
        serde_json::from_str(&text).context("parse daemon info")
    }

    pub fn daemon_request(&self, request: LocalRequest) -> Result<LocalResponse> {
        let info = self.daemon_info()?;
        sivtr::remote::ipc::exchange(&info, request, PROTOCOL_VERSION, Duration::from_secs(30))
    }

    pub fn daemon_studio(&self, request: Value) -> Result<Value> {
        match self.daemon_request(LocalRequest::Studio { request })? {
            LocalResponse::WebJson(value) => Ok(value),
            other => bail!("unexpected daemon response: {other:?}"),
        }
    }

    pub fn daemon_studio_error(&self, request: Value) -> String {
        match self.daemon_studio(request) {
            Ok(value) => panic!("expected daemon rejection, got {value}"),
            Err(error) => format!("{error:#}"),
        }
    }

    pub fn daemon_studio_cloud(&self, request: Value) -> Result<Value> {
        match self.daemon_request(LocalRequest::StudioCloud { request })? {
            LocalResponse::WebJson(value) => Ok(value),
            other => bail!("unexpected daemon response: {other:?}"),
        }
    }

    pub fn daemon_studio_cloud_error(&self, request: Value) -> String {
        match self.daemon_studio_cloud(request) {
            Ok(value) => panic!("expected daemon rejection, got {value}"),
            Err(error) => format!("{error:#}"),
        }
    }

    fn kill_stale_daemon(&self) {
        let path = self.sivtr_home.join("daemon.json");
        let Ok(text) = fs::read_to_string(&path) else {
            return;
        };
        let Ok(info) = serde_json::from_str::<DaemonInfo>(&text) else {
            return;
        };
        #[cfg(windows)]
        {
            let _ = Command::new("taskkill")
                .args(["/PID", &info.pid.to_string(), "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(unix)]
        {
            let _ = Command::new("kill")
                .args(["-9", &info.pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = fs::remove_file(&path);
    }
}

impl Drop for StudioEnv {
    fn drop(&mut self) {
        let _ = self.cli_output(&["serve", "stop"], None);
        self.kill_stale_daemon();
    }
}

/// Minimal stdio MCP client for the compiled repository binary.
pub struct McpServer {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<Result<Value, String>>,
    next_id: u64,
}

impl McpServer {
    pub fn start(data: &Path) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sivtr"));
        command
            .args(["mcp", "serve", "--idle-exit", "0"])
            .current_dir(data)
            .env("SIVTR_HOME", data)
            .env("HOME", data)
            .env("USERPROFILE", data);
        apply_isolated_provider_env(&mut command, data);
        for name in SENSITIVE_ENV_VARS {
            command.env_remove(name);
        }
        Self::spawn(command)
    }

    pub fn start_isolated(env: &StudioEnv) -> Self {
        Self::spawn(env.command(&["mcp", "serve", "--idle-exit", "0"]))
    }

    fn spawn(mut command: Command) -> Self {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().expect("start stdio MCP server");
        let input = child.stdin.take();
        let stdout = child.stdout.take().expect("capture MCP stdout");
        let (sender, output) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let value = line.map_err(|error| error.to_string()).and_then(|line| {
                    serde_json::from_str(&line).map_err(|error| error.to_string())
                });
                if sender.send(value).is_err() {
                    break;
                }
            }
        });
        let mut server = Self {
            child,
            input,
            output,
            next_id: 1,
        };
        let initialized = server.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "studio-integration-check", "version": "1.0.0"}
            }),
        );
        assert!(initialized["capabilities"]["tools"].is_object());
        server.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        server
    }

    fn send(&mut self, message: &Value) {
        let input = self.input.as_mut().expect("MCP stdin is open");
        writeln!(input, "{message}").expect("write MCP request");
        input.flush().expect("flush MCP request");
    }

    pub fn raw_request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(&request);
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let response = self
                .output
                .recv_timeout(remaining)
                .expect("MCP response within 15 seconds")
                .expect("MCP stdout contains JSON");
            if response.get("id").is_none() {
                continue;
            }
            assert_eq!(response["jsonrpc"], "2.0");
            assert_eq!(response["id"], id);
            return response;
        }
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let response = self.raw_request(method, params);
        assert!(response.get("error").is_none(), "MCP error: {response}");
        response["result"].clone()
    }

    pub fn call(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        assert_ne!(result["isError"], true, "tool failed: {result}");
        let content = result["content"].as_array().expect("MCP content array");
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        serde_json::from_str(content[0]["text"].as_str().expect("text result"))
            .expect("decode sivtr JSON result")
    }

    pub fn call_error(&mut self, name: &str, arguments: Value) -> String {
        let response =
            self.raw_request("tools/call", json!({"name": name, "arguments": arguments}));
        if let Some(error) = response.get("error") {
            return error["message"].as_str().unwrap_or_default().to_string();
        }
        let result = &response["result"];
        assert_eq!(result["isError"], true, "expected tool error: {response}");
        result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    pub fn close(mut self) {
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.child.try_wait().expect("check MCP exit") {
                assert!(status.success(), "MCP exited with {status}");
                return;
            }
            assert!(
                Instant::now() < deadline,
                "MCP did not exit after stdin closed"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        // Also reap the child when an assertion or a response timeout fails.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod isolation_tests {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::ffi::{OsStr, OsString};

    #[test]
    fn provider_overrides_map_inside_the_isolated_temp_root() {
        let env = StudioEnv::new().expect("isolated studio env");
        let root = env.root();
        assert!(root.is_absolute(), "isolated root must be absolute");

        let mut seen = HashSet::new();
        for name in ISOLATED_HOME_DIR_VARS {
            let path = env.agent_home(name);
            env.validate_isolated_path(name, &path, false)
                .expect("directory override stays inside temp root");
            assert!(path.is_absolute(), "{name} must be absolute");
            assert!(path.starts_with(root), "{name} escaped {}", root.display());
            assert!(seen.insert(path), "duplicate isolated path for {name}");
        }
        for (name, relative) in ISOLATED_HOME_FILE_VARS {
            let path = env.agent_file(relative);
            env.validate_isolated_path(name, &path, true)
                .expect("file override stays inside temp root");
            assert!(path.is_absolute(), "{name} must be absolute");
            assert!(path.starts_with(root), "{name} escaped {}", root.display());
            assert!(
                path.file_name().is_some(),
                "{name} must name a file under the temp root"
            );
            assert!(seen.insert(path), "duplicate isolated path for {name}");
        }

        let command = env.command(&["--version"]);
        let applied: HashMap<OsString, Option<OsString>> = command
            .get_envs()
            .map(|(key, value)| (key.to_os_string(), value.map(|value| value.to_os_string())))
            .collect();
        for name in ISOLATED_HOME_DIR_VARS {
            let got = applied
                .get(OsStr::new(*name))
                .and_then(|value| value.as_deref());
            assert_eq!(
                got,
                Some(env.agent_home(name).as_os_str()),
                "{name} must be applied under the temp root"
            );
        }
        for (name, relative) in ISOLATED_HOME_FILE_VARS {
            let got = applied
                .get(OsStr::new(*name))
                .and_then(|value| value.as_deref());
            assert_eq!(
                got,
                Some(env.agent_file(relative).as_os_str()),
                "{name} must be applied under the temp root"
            );
        }
        for name in ["QODER_HOME", "QODER_CN_HOME"] {
            assert!(
                ISOLATED_HOME_DIR_VARS.contains(&name),
                "{name} must be isolated by the fixture"
            );
            let got = applied
                .get(OsStr::new(name))
                .and_then(|value| value.as_deref());
            assert_eq!(
                got,
                Some(env.root().join(name.to_ascii_lowercase()).as_os_str()),
                "{name} must be applied under the temp root"
            );
        }
    }
}
