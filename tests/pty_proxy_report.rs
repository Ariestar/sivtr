//! CLI contract for `pty-proxy report`: metadata stays in the private journal
//! and the terminal marker carries only the exit code and a random token.

use std::process::Command;

fn token_from_marker(stdout: &str) -> String {
    let marker_start = stdout
        .find("\x1b]133;D;")
        .unwrap_or_else(|| panic!("missing end marker in {stdout:?}"));
    let marker = &stdout[marker_start..];
    let field = marker
        .split("\x1b\\")
        .next()
        .expect("marker body")
        .split(';')
        .find_map(|field| field.strip_prefix("sivtr="))
        .unwrap_or_else(|| panic!("missing token in {marker:?}"));
    field.to_string()
}

#[test]
fn report_keeps_metadata_private_and_binds_the_end_marker_by_token() {
    let dir = tempfile::tempdir().expect("temp dir");
    let home = dir.path().join("home");
    let sivtr_home = dir.path().join("sivtr");
    std::fs::create_dir_all(&home).expect("home dir");
    std::fs::create_dir_all(&sivtr_home).expect("sivtr home");

    let run = |command: &str, prompt: &str, cwd: &str, exit: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_sivtr"))
            .args([
                "pty-proxy",
                "report",
                "--command-id",
                "7",
                "--command",
                command,
                "--prompt",
                prompt,
                "--cwd",
                cwd,
                "--exit",
                exit,
            ])
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("SIVTR_HOME", &sivtr_home)
            .env("SIVTR_TERMINAL_ID", "pty_report_test")
            .output()
            .expect("run report");
        assert!(
            output.status.success(),
            "report failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("utf8 stdout")
    };

    let first = run("echo secret-first", "secret-prompt", "/secret/first", "3");
    let second = run(
        "echo secret-second",
        "secret-prompt-2",
        "/secret/second",
        "9",
    );
    assert!(first.contains("\x1b]133;D;3;sivtr="), "{first:?}");
    assert!(second.contains("\x1b]133;D;9;sivtr="), "{second:?}");
    for output in [&first, &second] {
        assert!(
            !output.contains("secret"),
            "terminal output leaked metadata: {output:?}"
        );
    }
    let first_token = token_from_marker(&first);
    let second_token = token_from_marker(&second);
    assert_eq!(first_token.len(), 32);
    assert_eq!(second_token.len(), 32);
    assert_ne!(first_token, second_token);
    assert!(first_token.bytes().all(|byte| byte.is_ascii_hexdigit()));

    let journal = std::fs::read_to_string(sivtr_home.join("pty").join("pty_report_test.pending"))
        .expect("read pending journal");
    let records: Vec<serde_json::Value> = journal
        .lines()
        .map(|line| serde_json::from_str(line).expect("journal line"))
        .collect();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["command"], "echo secret-first");
    assert_eq!(records[1]["command"], "echo secret-second");
    assert_eq!(records[0]["report_token"], first_token);
    assert_eq!(records[1]["report_token"], second_token);
}

#[test]
fn report_write_errors_carry_context_without_command_metadata() {
    let dir = tempfile::tempdir().expect("temp dir");
    let home = dir.path().join("home");
    let sivtr_home = dir.path().join("sivtr");
    std::fs::create_dir_all(&home).expect("home dir");
    std::fs::create_dir_all(&sivtr_home).expect("sivtr home");
    // A file where the journal directory belongs makes the report write fail.
    std::fs::write(sivtr_home.join("pty"), b"not a directory").expect("block pty dir");

    let output = Command::new(env!("CARGO_BIN_EXE_sivtr"))
        .args([
            "pty-proxy",
            "report",
            "--command-id",
            "7",
            "--command",
            "echo secret-command",
            "--prompt",
            "secret-prompt",
            "--cwd",
            "/secret/cwd",
            "--exit",
            "7",
        ])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("SIVTR_HOME", &sivtr_home)
        .env("SIVTR_TERMINAL_ID", "pty_report_test")
        .output()
        .expect("run report");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("failed to write pty-proxy report"),
        "missing report write context: {stderr}"
    );
    for secret in ["secret-command", "secret-prompt", "/secret/cwd"] {
        assert!(!stderr.contains(secret), "error leaked {secret}: {stderr}");
    }
}
