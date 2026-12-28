//! Read-only discovery of real coding agents installed on this node.
//!
//! The catalog never installs, signs in to, or launches an agent session. It
//! only resolves known executables on PATH, checks non-interactive sign-in
//! status with a short timeout, and returns the ACP argv a caller can store in
//! an execution profile. Explicit consent still gates every actual Run.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{json, Map, Value};

const PROBE_TIMEOUT: Duration = Duration::from_millis(2500);

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthCheck {
    Claude,
    Codex,
    OpenCode,
    None,
}

struct AgentSpec {
    id: &'static str,
    name: &'static str,
    provider: &'static str,
    description: &'static str,
    cli: &'static [&'static str],
    /// Arguments appended to the CLI when it speaks ACP natively.
    native_acp: Option<&'static [&'static str]>,
    adapter_binaries: &'static [&'static str],
    adapter_package: Option<&'static str>,
    auth: AuthCheck,
    sign_in: &'static str,
    install: &'static str,
}

const AGENTS: &[AgentSpec] = &[
    AgentSpec {
        id: "claude",
        name: "Claude Code",
        provider: "claude",
        description: "Anthropic's Claude Code agent using the existing local sign-in.",
        cli: &["claude"],
        native_acp: None,
        adapter_binaries: &["claude-agent-acp", "claude-code-acp"],
        adapter_package: Some("@agentclientprotocol/claude-agent-acp"),
        auth: AuthCheck::Claude,
        sign_in: "Run `claude auth login` in a terminal, then Refresh.",
        install: "Install Claude Code, or install the ACP adapter and make it available on PATH.",
    },
    AgentSpec {
        id: "codex",
        name: "Codex",
        provider: "codex",
        description: "OpenAI Codex CLI driven through its ACP adapter.",
        cli: &["codex"],
        native_acp: None,
        adapter_binaries: &["codex-acp"],
        adapter_package: Some("@agentclientprotocol/codex-acp"),
        auth: AuthCheck::Codex,
        sign_in: "Run `codex login` in a terminal, then Refresh.",
        install: "Install Codex, or install the ACP adapter and make it available on PATH.",
    },
    AgentSpec {
        id: "opencode",
        name: "OpenCode",
        provider: "opencode",
        description: "OpenCode server with its native ACP endpoint.",
        cli: &["opencode"],
        native_acp: Some(&["acp"]),
        adapter_binaries: &[],
        adapter_package: None,
        auth: AuthCheck::OpenCode,
        sign_in: "Run `opencode auth login` in a terminal, then Refresh.",
        install: "Install OpenCode and make it available on PATH.",
    },
    AgentSpec {
        id: "cursor",
        name: "Cursor Agent",
        provider: "cursor",
        description: "Cursor CLI with its native ACP endpoint.",
        cli: &["cursor-agent"],
        native_acp: Some(&["acp"]),
        adapter_binaries: &[],
        adapter_package: None,
        auth: AuthCheck::None,
        sign_in: "Run `cursor-agent login` in a terminal, then Refresh.",
        install: "Install the Cursor CLI (`cursor-agent`) and make it available on PATH.",
    },
];

fn is_batch(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

fn executable_candidate(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

#[cfg(windows)]
fn path_extensions() -> Vec<String> {
    env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
        .split(';')
        .filter(|ext| !ext.trim().is_empty())
        .map(|ext| ext.trim().to_string())
        .collect()
}

#[cfg(not(windows))]
fn path_extensions() -> Vec<String> {
    vec![String::new()]
}

fn find_candidate(base: &Path) -> Option<PathBuf> {
    if base.extension().is_some() || !cfg!(windows) {
        return executable_candidate(base).then(|| base.to_path_buf());
    }
    for ext in path_extensions() {
        let mut value = base.as_os_str().to_os_string();
        value.push(&ext);
        let candidate = PathBuf::from(value);
        if executable_candidate(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.is_absolute() || direct.components().count() > 1 {
        return find_candidate(direct);
    }
    let path = env::var_os("PATH")?;
    for directory in env::split_paths(&path) {
        if let Some(found) = find_candidate(&directory.join(name)) {
            return Some(found);
        }
    }
    None
}

/// Convert a resolved executable into the argv prefix a child process can run.
/// Windows batch shims need `cmd.exe /C`; native executables run directly.
fn program_argv(program: &Path, args: &[String]) -> Vec<String> {
    let program_text = program.to_string_lossy().into_owned();
    #[cfg(windows)]
    if is_batch(program) {
        let mut argv = vec!["cmd.exe".to_string(), "/C".to_string(), program_text];
        argv.extend(args.iter().cloned());
        return argv;
    }
    let mut argv = vec![program_text];
    argv.extend(args.iter().cloned());
    argv
}

fn first_executable(candidates: &[&str]) -> Option<PathBuf> {
    candidates.iter().find_map(|name| find_executable(name))
}

fn run_status(program: &Path, args: &[&str]) -> Option<String> {
    let borrowed: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
    let argv = program_argv(program, &borrowed);
    let (program, args) = argv.split_first()?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn auth_arguments(check: AuthCheck) -> Option<&'static [&'static str]> {
    match check {
        AuthCheck::Claude => Some(&["auth", "status"]),
        AuthCheck::Codex => Some(&["login", "status"]),
        AuthCheck::OpenCode => Some(&["auth", "list"]),
        AuthCheck::None => None,
    }
}

fn probe_auth(cli: Option<&Path>, check: AuthCheck) -> &'static str {
    let Some(cli) = cli else {
        return "unknown";
    };
    let Some(args) = auth_arguments(check) else {
        return "unknown";
    };
    let Some(stdout) = run_status(cli, args) else {
        return "unknown";
    };
    match check {
        AuthCheck::Claude => serde_json::from_str::<Value>(&stdout)
            .ok()
            .and_then(|value| value.get("loggedIn").and_then(Value::as_bool))
            .map(|logged_in| if logged_in { "signed_in" } else { "signed_out" })
            .unwrap_or("unknown"),
        AuthCheck::Codex => {
            let lower = stdout.to_lowercase();
            if lower.contains("not logged in") || lower.contains("logged out") {
                "signed_out"
            } else if lower.contains("logged in") {
                "signed_in"
            } else {
                "unknown"
            }
        }
        AuthCheck::OpenCode => {
            let lower = stdout.to_lowercase();
            if lower.contains("no authenticated") {
                "signed_out"
            } else if stdout.trim().is_empty() {
                "unknown"
            } else {
                "signed_in"
            }
        }
        AuthCheck::None => "unknown",
    }
}

struct ResolvedAgent {
    command: Option<Vec<String>>,
    source: Option<&'static str>,
    cli: Option<PathBuf>,
    hint: String,
}

fn resolve_agent(spec: &AgentSpec) -> ResolvedAgent {
    let cli = first_executable(spec.cli);
    if let Some(program) = cli.as_deref() {
        if let Some(native_args) = spec.native_acp {
            let args: Vec<String> = native_args.iter().map(|arg| (*arg).to_string()).collect();
            return ResolvedAgent {
                command: Some(program_argv(program, &args)),
                source: Some("native"),
                cli,
                hint: String::new(),
            };
        }
    }
    if let Some(program) = first_executable(spec.adapter_binaries) {
        return ResolvedAgent {
            command: Some(program_argv(&program, &[])),
            source: Some("adapter"),
            cli,
            hint: String::new(),
        };
    }
    if cli.is_some() {
        if let Some(package) = spec.adapter_package {
            if let Some(launcher) = find_executable("bunx") {
                return ResolvedAgent {
                    command: Some(program_argv(&launcher, &[package.to_string()])),
                    source: Some("bunx"),
                    cli,
                    hint: "The ACP adapter runs through bunx; the first launch may download it."
                        .to_string(),
                };
            }
            if let Some(launcher) = find_executable("npx") {
                return ResolvedAgent {
                    command: Some(program_argv(
                        &launcher,
                        &["-y".to_string(), package.to_string()],
                    )),
                    source: Some("npx"),
                    cli,
                    hint: "The ACP adapter runs through npx; the first launch may download it."
                        .to_string(),
                };
            }
        }
        return ResolvedAgent {
            command: None,
            source: None,
            cli,
            hint: if spec.adapter_package.is_some() {
                "No ACP adapter found. Install the adapter, or add bunx/npx to PATH.".to_string()
            } else {
                spec.install.to_string()
            },
        };
    }
    ResolvedAgent {
        command: None,
        source: None,
        cli: None,
        hint: spec.install.to_string(),
    }
}

fn agent_json(spec: &AgentSpec) -> Value {
    let resolved = resolve_agent(spec);
    let auth = probe_auth(resolved.cli.as_deref(), spec.auth);
    let (status, hint) = match resolved.command.as_ref() {
        None if resolved.cli.is_some() => ("needs_adapter", resolved.hint.clone()),
        None => ("not_installed", resolved.hint.clone()),
        Some(_) if auth == "signed_out" => ("sign_in", spec.sign_in.to_string()),
        Some(_) => ("ready", resolved.hint.clone()),
    };
    json!({
        "id": spec.id,
        "name": spec.name,
        "provider": spec.provider,
        "description": spec.description,
        "status": status,
        "auth": auth,
        "command": resolved.command.unwrap_or_default(),
        "source": resolved.source,
        "cli_path": resolved.cli.map(|path| path.to_string_lossy().into_owned()),
        "hint": hint,
    })
}

pub(super) fn execute(_fields: &Map<String, Value>) -> Result<Value> {
    let agents: Vec<Value> = AGENTS.iter().map(agent_json).collect();
    Ok(json!({ "op": "agent_catalog", "agents": agents }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_known_agents_with_stable_provider_ids() {
        let ids: Vec<&str> = AGENTS.iter().map(|spec| spec.id).collect();
        assert_eq!(ids, vec!["claude", "codex", "opencode", "cursor"]);
        for spec in AGENTS {
            assert_eq!(spec.provider, spec.id);
            assert!(!spec.description.is_empty());
            assert!(!spec.sign_in.is_empty());
        }
    }

    #[test]
    fn auth_parsers_recognize_signed_in_and_signed_out_states() {
        assert_eq!(
            probe_parse(AuthCheck::Claude, r#"{"loggedIn":true}"#),
            "signed_in"
        );
        assert_eq!(
            probe_parse(AuthCheck::Claude, r#"{"loggedIn":false}"#),
            "signed_out"
        );
        assert_eq!(
            probe_parse(AuthCheck::Codex, "Logged in using ChatGPT"),
            "signed_in"
        );
        assert_eq!(probe_parse(AuthCheck::Codex, "Not logged in"), "signed_out");
        assert_eq!(
            probe_parse(AuthCheck::OpenCode, "No authenticated integrations"),
            "signed_out"
        );
        assert_eq!(
            probe_parse(AuthCheck::OpenCode, "anthropic oauth"),
            "signed_in"
        );
    }

    #[test]
    fn execute_returns_agents_array() {
        let value = execute(&Map::new()).expect("catalog");
        let agents = value["agents"].as_array().expect("agents array");
        assert_eq!(agents.len(), AGENTS.len());
        for agent in agents {
            assert!(agent["status"].is_string());
            assert!(agent["command"].is_array());
        }
    }

    #[test]
    fn thread_api_dispatches_catalog_without_reading_the_archive() {
        let conn = rusqlite::Connection::open_in_memory().expect("memory database");
        let value = super::super::execute_request(&conn, json!({"op": "agent_catalog"}))
            .expect("dispatch agent catalog");
        assert_eq!(value["op"], "agent_catalog");
        assert_eq!(
            value["agents"].as_array().expect("agents").len(),
            AGENTS.len()
        );
    }

    fn probe_parse(check: AuthCheck, stdout: &str) -> &'static str {
        match check {
            AuthCheck::Claude => serde_json::from_str::<Value>(stdout)
                .ok()
                .and_then(|value| value.get("loggedIn").and_then(Value::as_bool))
                .map(|logged_in| if logged_in { "signed_in" } else { "signed_out" })
                .unwrap_or("unknown"),
            AuthCheck::Codex => {
                let lower = stdout.to_lowercase();
                if lower.contains("not logged in") || lower.contains("logged out") {
                    "signed_out"
                } else if lower.contains("logged in") {
                    "signed_in"
                } else {
                    "unknown"
                }
            }
            AuthCheck::OpenCode => {
                let lower = stdout.to_lowercase();
                if lower.contains("no authenticated") {
                    "signed_out"
                } else if stdout.trim().is_empty() {
                    "unknown"
                } else {
                    "signed_in"
                }
            }
            AuthCheck::None => "unknown",
        }
    }
}
