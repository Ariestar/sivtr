//! End-to-end coverage for fixed Studio snapshot shares.
//!
//! Every test uses a temporary home under the OS temp directory, a loopback
//! share service on 127.0.0.1, and the real `open_hosted_share` receiver
//! parser. No real account, daemon, or external network is contacted.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::Connection;
use serde_json::{json, Value};
use sivtr_core::archive::session_store::ingest;
use sivtr_core::archive::{schema, SessionOrigin};
use sivtr_core::cloud::{open_hosted_share, recipient_public_key, HostedShareBundle};
use sivtr_core::record::MessageRole;
use sivtr_core::session::{
    attachment_hash, NativeLink, Session, SessionEvent, SessionId, ToolStatus,
};

const SERVICE_SECRET: [u8; 32] = [77; 32];
const REVOKE_TOKEN: &str = "test-revoke-token-7c1e";
const BASE_URL: &str = "https://share.test";
const IMAGE_BYTES: &[u8] = b"fixture-studio-attachment-bytes";

fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let value = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for index in 0..chunk.len() + 1 {
            out.push(TABLE[((value >> (18 - index * 6)) & 0x3f) as usize] as char);
        }
    }
    out
}

struct Sandbox {
    _root: tempfile::TempDir,
    home: PathBuf,
    sivtr_home: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("temporary sandbox");
        let home = root.path().join("home");
        let sivtr_home = root.path().join("sivtr-home");
        for directory in [&home, &sivtr_home] {
            std::fs::create_dir_all(directory).expect("sandbox directory");
        }
        Self {
            _root: root,
            home,
            sivtr_home,
        }
    }

    fn command(&self, service: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sivtr"));
        let tmp = self.home.join("tmp");
        std::fs::create_dir_all(&tmp).expect("sandbox temp directory");
        let provider_homes = [
            ("HOME", self.home.clone()),
            ("USERPROFILE", self.home.clone()),
            ("TEMP", tmp.clone()),
            ("TMP", tmp.clone()),
            ("APPDATA", self.home.join("appdata")),
            ("LOCALAPPDATA", self.home.join("localappdata")),
            ("XDG_CONFIG_HOME", self.home.join(".config")),
            ("XDG_DATA_HOME", self.home.join(".local/share")),
            ("XDG_CACHE_HOME", self.home.join(".cache")),
            ("XDG_STATE_HOME", self.home.join(".local/state")),
            ("SIVTR_HOME", self.sivtr_home.clone()),
            ("CLAUDE_CONFIG_DIR", self.home.join(".claude")),
            ("CODEX_HOME", self.home.join(".codex")),
            ("COMMANDCODE_HOME", self.home.join(".commandcode")),
            ("CURSOR_HOME", self.home.join(".cursor")),
            ("DSH_HOME", self.home.join(".dsh")),
            ("GEMINI_HOME", self.home.join(".gemini")),
            ("GOOSE_PATH_ROOT", self.home.join(".goose")),
            ("GROK_HOME", self.home.join(".grok")),
            ("HERMES_HOME", self.home.join(".hermes")),
            ("OPENCLAW_STATE_DIR", self.home.join(".openclaw-state")),
            ("OPENCLAW_HOME", self.home.join(".openclaw")),
            ("OPENCLAW_CONFIG_PATH", self.home.join(".openclaw.json")),
            ("OPENCODE_HOME", self.home.join(".opencode")),
            ("OPENCODE_DB", self.home.join(".opencode/opencode.db")),
            ("PI_CODING_AGENT_DIR", self.home.join(".pi/agent")),
            (
                "PI_CODING_AGENT_SESSION_DIR",
                self.home.join(".pi/sessions"),
            ),
            ("QODER_HOME", self.home.join(".qoder")),
            ("QODER_CN_HOME", self.home.join(".qoder-cn")),
            ("QWEN_HOME", self.home.join(".qwen")),
            ("T3_HOME", self.home.join(".t3")),
            ("SIVTR_T3_DB", self.home.join(".t3/userdata/statev2.sqlite")),
            ("ZCODE_HOME", self.home.join(".zcode")),
            ("AIDER_DIR", self.home.join(".aider")),
            ("KIMI_DIR", self.home.join(".kimi")),
            ("KIMI_WORK_DIR", self.home.join(".kimi-work")),
            ("KIRO_SESSIONS_DIR", self.home.join(".kiro/sessions")),
            (
                "OPENHANDS_CONVERSATIONS_DIR",
                self.home.join(".openhands/conversations"),
            ),
            ("POOLSIDE_DIR", self.home.join(".poolside")),
            ("ROOCODE_DIR", self.home.join(".roocode")),
            ("TRAE_DIR", self.home.join(".trae-user")),
            ("TRAEX_SESSIONS_DIR", self.home.join(".trae/cli/sessions")),
            ("VSCODE_COPILOT_DIR", self.home.join(".vscode-copilot")),
            ("WINDSURF_DIR", self.home.join(".windsurf")),
            ("ZED_DIR", self.home.join(".zed")),
        ];
        for (key, value) in provider_homes {
            command.env(key, value);
        }
        command.env_remove("CODEX_THREAD_ID");
        command
            .env("SIVTR_SHARE_SERVICE_URL", service)
            .env("SIVTR_SHARE_BASE_URL", BASE_URL);
        command
    }

    fn run(&self, service: &str, args: &[&str], stdin: Option<&Value>) -> Output {
        let mut command = self.command(service);
        command.args(args);
        if stdin.is_some() {
            command.stdin(Stdio::piped());
        }
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().expect("spawn sivtr");
        if let Some(value) = stdin {
            let mut pipe = child.stdin.take().expect("stdin pipe");
            pipe.write_all(
                serde_json::to_string(value)
                    .expect("encode stdin")
                    .as_bytes(),
            )
            .expect("write stdin");
        }
        child.wait_with_output().expect("wait for sivtr")
    }

    fn studio_ok(&self, service: &str, request: &Value) -> Value {
        let output = self.run(service, &["studio"], Some(request));
        assert!(
            output.status.success(),
            "studio request failed: {}\nstderr: {}",
            request,
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("studio JSON output")
    }

    fn studio_err(&self, service: &str, request: &Value) -> String {
        let output = self.run(service, &["studio"], Some(request));
        assert!(
            !output.status.success(),
            "studio request unexpectedly succeeded: {request}\nstdout: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        String::from_utf8_lossy(&output.stderr).to_string()
    }

    fn cli_ok(&self, service: &str, args: &[&str]) -> Value {
        let output = self.run(service, args, None);
        assert!(
            output.status.success(),
            "command `{}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("CLI JSON output")
    }

    fn cli_err(&self, service: &str, args: &[&str]) -> String {
        let output = self.run(service, args, None);
        assert!(
            !output.status.success(),
            "command `{}` unexpectedly succeeded",
            args.join(" ")
        );
        String::from_utf8_lossy(&output.stderr).to_string()
    }
}

fn seed_native_session(sandbox: &Sandbox) -> String {
    seed_native_session_with(sandbox, IMAGE_BYTES)
}

fn seed_native_session_with(sandbox: &Sandbox, image: &[u8]) -> String {
    let cache = sandbox.sivtr_home.join("cache");
    std::fs::create_dir_all(&cache).expect("cache directory");
    let conn = Connection::open(cache.join("archive.db")).expect("archive database");
    schema::init_schema(&conn).expect("archive schema");
    let hash = attachment_hash(image);
    let events = vec![
        SessionEvent::Message {
            role: MessageRole::User,
            text: "ORIGINAL_BODY_MARKER alice@example.com ghp_aBcDeF0123456789ghij".to_string(),
            at: Some("2026-12-14T00:00:00Z".to_string()),
        },
        SessionEvent::ToolCall {
            call_id: "toolu_original_secret".to_string(),
            name: "shell".to_string(),
            input: json!({"command": "echo TOOL_SECRET_MARKER ghp_aBcDeF0123456789ghij"}),
            status: ToolStatus::InProgress,
        },
        SessionEvent::ToolUpdate {
            call_id: "toolu_original_secret".to_string(),
            status: ToolStatus::Completed,
            output: Some("TOOL_RESULT_MARKER".to_string()),
        },
        SessionEvent::Attachment {
            media_type: "image/png".to_string(),
            name: Some("secret-shot.png".to_string()),
            at: Some("2026-12-14T00:00:03Z".to_string()),
            hash: hash.clone(),
            bytes: image.len() as u64,
        },
    ];
    let mut session = Session::from_events(
        SessionId::new("native-share").expect("session id"),
        "claude",
        events,
    );
    session.source_path = Some("/home/alice/.claude/projects/private-origin.jsonl".to_string());
    session.cwd = Some("/home/alice/private-repo".to_string());
    session.title = Some("SECRET_SESSION_TITLE".to_string());
    session.attachments.insert(hash, image.to_vec());
    let link = NativeLink {
        session_id: session.id.clone(),
        provider: "claude".to_string(),
        native_id: "native-share".to_string(),
        path: Some("/home/alice/.native/private-origin.jsonl".to_string()),
    };
    let canonical =
        ingest(&conn, &session, Some(&link), SessionOrigin::Native).expect("seed native session");
    canonical.as_str().to_string()
}

struct StoredShare {
    bundle: Value,
    raw_upload: Vec<u8>,
    audit: Vec<Value>,
}

struct ServiceState {
    secret: [u8; 32],
    token: String,
    shares: BTreeMap<String, StoredShare>,
    requests: Vec<String>,
}

struct MockService {
    url: String,
    state: Arc<Mutex<ServiceState>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockService {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback service");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let address = listener.local_addr().expect("loopback address");
        let state = Arc::new(Mutex::new(ServiceState {
            secret: SERVICE_SECRET,
            token: REVOKE_TOKEN.to_string(),
            shares: BTreeMap::new(),
            requests: Vec::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if let Err(error) = stream.set_nonblocking(false) {
                            eprintln!("mock share service blocking mode failed: {error}");
                            continue;
                        }
                        let state = Arc::clone(&thread_state);
                        std::thread::spawn(move || {
                            if let Err(error) = handle_connection(stream, &state) {
                                eprintln!("mock share service error: {error}");
                            }
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url: format!("http://{address}"),
            state,
            stop,
            handle: Some(handle),
        }
    }

    fn requests(&self) -> usize {
        self.state.lock().expect("service lock").requests.len()
    }

    fn bundle(&self, id: &str) -> HostedShareBundle {
        let value = self
            .state
            .lock()
            .expect("service lock")
            .shares
            .get(id)
            .expect("stored share")
            .bundle
            .clone();
        serde_json::from_value(value).expect("stored hosted bundle")
    }

    fn raw_upload(&self, id: &str) -> String {
        let bytes = self
            .state
            .lock()
            .expect("service lock")
            .shares
            .get(id)
            .expect("stored share")
            .raw_upload
            .clone();
        String::from_utf8_lossy(&bytes).to_string()
    }

    fn audit_events(&self, id: &str) -> Vec<Value> {
        self.state
            .lock()
            .expect("service lock")
            .shares
            .get(id)
            .map(|share| share.audit.clone())
            .unwrap_or_default()
    }

    fn has_share(&self, id: &str) -> bool {
        self.state
            .lock()
            .expect("service lock")
            .shares
            .contains_key(id)
    }
}

impl Drop for MockService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct Request {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed before headers",
            ));
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
    };
    let headers_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = headers_text.lines();
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default();
    let path = target.split('?').next().unwrap_or(target).to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let body_start = header_end + 4;
    while buffer.len() < body_start + length {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let end = (body_start + length).min(buffer.len());
    Ok(Request {
        method,
        path,
        headers,
        body: buffer[body_start..end].to_vec(),
    })
}

fn respond(stream: &mut TcpStream, status: u16, reason: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn bearer_token(request: &Request) -> String {
    request
        .headers
        .get("authorization")
        .map(|value| value.trim().to_string())
        .unwrap_or_default()
        .strip_prefix("Bearer ")
        .unwrap_or_default()
        .to_string()
}

fn handle_connection(
    mut stream: TcpStream,
    state: &Arc<Mutex<ServiceState>>,
) -> std::io::Result<()> {
    let request = read_request(&mut stream)?;
    let method = request.method.clone();
    let path = request.path.clone();
    let secret = state.lock().expect("service lock").secret;
    state
        .lock()
        .expect("service lock")
        .requests
        .push(format!("{method} {path}"));

    if method == "GET" && path == "/api/key" {
        let public = base64url(&recipient_public_key(&secret));
        respond(
            &mut stream,
            200,
            "OK",
            &json!({ "public_key": public }).to_string(),
        );
        return Ok(());
    }
    if method == "POST" && path == "/api/shares" {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let id = body["id"].as_str().unwrap_or_default().to_string();
        let bundle = body["bundle"].clone();
        if !id.starts_with("cap-web-") || bundle.is_null() {
            respond(
                &mut stream,
                400,
                "Bad Request",
                r#"{"error":"invalid share"}"#,
            );
            return Ok(());
        }
        let mut guard = state.lock().expect("service lock");
        if guard.shares.contains_key(&id) {
            respond(&mut stream, 409, "Conflict", r#"{"error":"exists"}"#);
            return Ok(());
        }
        let token = guard.token.clone();
        guard.shares.insert(
            id.clone(),
            StoredShare {
                bundle,
                raw_upload: request.body.clone(),
                audit: Vec::new(),
            },
        );
        drop(guard);
        respond(
            &mut stream,
            200,
            "OK",
            &json!({ "id": id, "revoke_token": token }).to_string(),
        );
        return Ok(());
    }
    if let Some(id) = path.strip_prefix("/api/shares/") {
        if let Some(id) = id.strip_suffix("/audit") {
            if method != "GET" {
                respond(
                    &mut stream,
                    405,
                    "Method Not Allowed",
                    r#"{"error":"method"}"#,
                );
                return Ok(());
            }
            let guard = state.lock().expect("service lock");
            let Some(share) = guard.shares.get(id) else {
                respond(&mut stream, 404, "Not Found", r#"{"error":"missing"}"#);
                return Ok(());
            };
            if bearer_token(&request) != guard.token {
                respond(&mut stream, 403, "Forbidden", r#"{"error":"forbidden"}"#);
                return Ok(());
            }
            let body = json!({
                "id": id,
                "origin": "server",
                "truncated": false,
                "events": share.audit,
            });
            drop(guard);
            respond(&mut stream, 200, "OK", &body.to_string());
            return Ok(());
        }
        let mut guard = state.lock().expect("service lock");
        match method.as_str() {
            "GET" => {
                let Some(share) = guard.shares.get(id) else {
                    respond(&mut stream, 404, "Not Found", r#"{"error":"missing"}"#);
                    return Ok(());
                };
                if bearer_token(&request) != guard.token {
                    respond(&mut stream, 403, "Forbidden", r#"{"error":"forbidden"}"#);
                    return Ok(());
                }
                let body = json!({
                    "id": id,
                    "revision": share.bundle["capability"]["revision"],
                    "content_hash": share.bundle["content_hash"],
                });
                drop(guard);
                respond(&mut stream, 200, "OK", &body.to_string());
                return Ok(());
            }
            "DELETE" => {
                if !guard.shares.contains_key(id) {
                    respond(&mut stream, 404, "Not Found", r#"{"error":"missing"}"#);
                    return Ok(());
                }
                if bearer_token(&request) != guard.token {
                    respond(&mut stream, 403, "Forbidden", r#"{"error":"forbidden"}"#);
                    return Ok(());
                }
                guard.shares.remove(id);
                drop(guard);
                respond(
                    &mut stream,
                    200,
                    "OK",
                    &json!({ "id": id, "revoked": true }).to_string(),
                );
                return Ok(());
            }
            _ => {
                respond(
                    &mut stream,
                    405,
                    "Method Not Allowed",
                    r#"{"error":"method"}"#,
                );
                return Ok(());
            }
        }
    }
    if let Some(id) = path.strip_prefix("/s/") {
        if method != "GET" && method != "HEAD" {
            respond(&mut stream, 404, "Not Found", r#"{"error":"missing"}"#);
            return Ok(());
        }
        let bundle_value = {
            let guard = state.lock().expect("service lock");
            let Some(share) = guard.shares.get(id) else {
                respond(&mut stream, 404, "Not Found", r#"{"error":"missing"}"#);
                return Ok(());
            };
            share.bundle.clone()
        };
        let expires = bundle_value["capability"]["expires_at"].as_str();
        if let Some(expires) = expires {
            let Ok(expires) = DateTime::parse_from_rfc3339(expires) else {
                respond(&mut stream, 404, "Not Found", r#"{"error":"expired"}"#);
                return Ok(());
            };
            if Utc::now() >= expires.with_timezone(&Utc) {
                respond(&mut stream, 404, "Not Found", r#"{"error":"expired"}"#);
                return Ok(());
            }
        }
        let bundle: HostedShareBundle = match serde_json::from_value(bundle_value) {
            Ok(bundle) => bundle,
            Err(_) => {
                respond(&mut stream, 404, "Not Found", r#"{"error":"invalid"}"#);
                return Ok(());
            }
        };
        let sessions = match open_hosted_share(&bundle, &secret) {
            Ok(sessions) if !sessions.is_empty() => sessions,
            _ => {
                respond(&mut stream, 404, "Not Found", r#"{"error":"invalid"}"#);
                return Ok(());
            }
        };
        if method == "GET" {
            let mut guard = state.lock().expect("service lock");
            if let Some(share) = guard.shares.get_mut(id) {
                share.audit.push(json!({
                    "at": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
                    "event": "page_view",
                }));
            }
        }
        let body = serde_json::to_string(&sessions).expect("encode receiver view");
        respond(&mut stream, 200, "OK", &body);
        return Ok(());
    }
    respond(&mut stream, 404, "Not Found", r#"{"error":"missing"}"#);
    Ok(())
}

fn capture(sandbox: &Sandbox, service: &str) -> String {
    let captured = sandbox.studio_ok(
        service,
        &json!({"op":"capture","source":"claude/native-share","name":"share-draft"}),
    );
    captured["revision"]
        .as_str()
        .expect("capture revision")
        .to_string()
}

fn assert_no_source_leaks(value: &str) {
    for marker in [
        "ORIGINAL_BODY_MARKER",
        "TOOL_SECRET_MARKER",
        "TOOL_RESULT_MARKER",
        "ghp_aBcDeF0123456789ghij",
        "toolu_original_secret",
        "private-origin.jsonl",
        "/home/alice",
        "SECRET_SESSION_TITLE",
        "2026-12-14T00:00:00Z",
        "2026-12-14T00:00:03Z",
        "alice@example.com",
    ] {
        assert!(
            !value.contains(marker),
            "receiver payload leaked `{marker}`: {value}"
        );
    }
}

#[test]
fn studio_share_round_trip_matches_preview_and_real_receiver() {
    let sandbox = Sandbox::new();
    seed_native_session(&sandbox);
    let service = MockService::start();
    let base = capture(&sandbox, &service.url);

    let preview = sandbox.studio_ok(
        &service.url,
        &json!({"op":"share_snapshot","revision":base,"expires":"7d"}),
    );
    assert_eq!(preview["op"], "share_snapshot");
    assert_eq!(preview["status"], "preview");
    assert_eq!(preview["fixed_snapshot"], true);
    assert_eq!(preview["revision"], base);
    assert_eq!(preview["record_count"], 3);
    assert_eq!(preview["attachment_count"], 1);
    assert_eq!(preview["include_attachments"], true);
    assert!(preview.get("export").is_none());
    let base_digest = preview["digest"]
        .as_str()
        .expect("preview digest")
        .to_string();
    assert_eq!(base_digest.len(), 64);
    assert_eq!(preview["confirmation"]["required"], true);
    assert_eq!(preview["confirmation"]["preview"], base_digest);
    assert_eq!(preview["confirmation"]["revision"], base);
    assert_eq!(preview["confirmation"]["include_attachments"], true);
    assert_eq!(preview["confirmation"]["rerun"]["revision"], base);
    assert_eq!(preview["confirmation"]["rerun"]["confirm"], true);
    assert_eq!(preview["confirmation"]["rerun"]["preview"], base_digest);
    assert_eq!(preview["confirmation"]["rerun"]["expires"], "7d");
    let preview_expires = preview["expires_at"].as_str().expect("preview expiry");
    assert!(DateTime::parse_from_rfc3339(preview_expires).is_ok());
    assert!(preview["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .any(|warning| warning == "email"));
    assert_eq!(
        service.requests(),
        0,
        "preview must not contact the share service"
    );

    let past = sandbox.studio_err(
        &service.url,
        &json!({"op":"share_snapshot","revision":base,"expires":"2020-01-01T00:00:00Z"}),
    );
    assert!(past.contains("expiry must be in the future"), "{past}");
    assert_eq!(service.requests(), 0);

    let mismatch = sandbox.studio_err(
        &service.url,
        &json!({
            "op":"share_snapshot",
            "revision":base,
            "confirm":true,
            "preview":"0".repeat(64),
            "expires":"7d",
        }),
    );
    assert!(mismatch.contains("preview digest mismatch"), "{mismatch}");
    assert_eq!(
        service.requests(),
        0,
        "a mismatched confirmation must not upload"
    );

    let edited = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"edit",
            "revision":base,
            "edits":[
                {"action":"replace","index":1,"path":"/text","value":"PUBLISHED_QUESTION_MARKER"},
                {"action":"mask","index":2,"path":"/input"},
                {"action":"replace","index":3,"path":"/output","value":"PUBLISHED_TOOL_RESULT"}
            ]
        }),
    );
    let edited_revision = edited["revision"]
        .as_str()
        .expect("edited revision")
        .to_string();
    let hidden = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"field_hide",
            "revision":edited_revision,
            "fields":[{"index":3,"path":"/output"}]
        }),
    );
    let hidden_revision = hidden["revision"]
        .as_str()
        .expect("hidden revision")
        .to_string();
    let stripped = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"edit",
            "revision":hidden_revision,
            "edits":[{"action":"exclude","indices":[3]}]
        }),
    );
    let stripped_revision = stripped["revision"]
        .as_str()
        .expect("stripped revision")
        .to_string();
    let encrypted = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"field_encrypt",
            "revision":edited_revision,
            "fields":[{"index":1,"path":"/text"}],
            "key":"ab".repeat(32)
        }),
    );
    let encrypted_revision = encrypted["revision"]
        .as_str()
        .expect("encrypted revision")
        .to_string();

    let hidden_preview = sandbox.studio_ok(
        &service.url,
        &json!({"op":"share_snapshot","revision":hidden_revision,"expires":"7d"}),
    );
    let hidden_digest = hidden_preview["digest"]
        .as_str()
        .expect("hidden digest")
        .to_string();
    assert_ne!(hidden_digest, base_digest);
    assert_eq!(hidden_preview["record_count"], 3);

    let stale = sandbox.studio_err(
        &service.url,
        &json!({
            "op":"share_snapshot",
            "revision":hidden_revision,
            "confirm":true,
            "preview":base_digest,
            "expires":"7d",
        }),
    );
    assert!(stale.contains("preview digest mismatch"), "{stale}");
    assert_eq!(service.requests(), 0);

    let created = sandbox.cli_ok(
        &service.url,
        &[
            "studio",
            "share_snapshot",
            &hidden_revision,
            "--confirm",
            "--preview",
            &hidden_digest,
            "--expires",
            "7d",
        ],
    );
    assert_eq!(created["status"], "created");
    assert_eq!(created["fixed_snapshot"], true);
    assert_eq!(created["revision"], hidden_revision);
    assert_eq!(created["share_revision"], 1);
    assert_eq!(created["digest"], hidden_digest);
    assert_eq!(created["include_attachments"], true);
    assert_eq!(created["record_count"], 3);
    assert_eq!(created["attachment_count"], 1);
    let id = created["id"].as_str().expect("share id").to_string();
    assert!(id.starts_with("cap-web-"));
    assert_eq!(
        created["url"].as_str().expect("share url"),
        format!("{BASE_URL}/s/{id}")
    );

    let bundle = service.bundle(&id);
    assert_eq!(bundle.content_hash, hidden_digest);
    let raw_upload = service.raw_upload(&id);
    for marker in [
        "PUBLISHED_QUESTION_MARKER",
        "PUBLISHED_TOOL_RESULT",
        "ORIGINAL_BODY_MARKER",
        "TOOL_SECRET_MARKER",
        "ghp_aBcDeF0123456789ghij",
        "secret-shot.png",
        "/home/alice",
        "SECRET_SESSION_TITLE",
    ] {
        assert!(
            !raw_upload.contains(marker),
            "encrypted upload leaked `{marker}`"
        );
    }

    let receiver = open_hosted_share(&bundle, &SERVICE_SECRET).expect("open hosted bundle");
    assert_eq!(receiver.len(), 1);
    let view = &receiver[0];
    assert_eq!(view.provider, "terminal");
    assert!(view.session_id.starts_with("studio-"));
    assert_eq!(view.project, "");
    assert_eq!(view.cwd, None);
    assert_eq!(view.started_at, None);
    assert_eq!(view.ended_at, None);
    assert_eq!(view.record_count, 3);
    assert!(view.title.starts_with("PUBLISHED_QUESTION_MARKER"));
    assert_eq!(view.attachments.len(), 1);
    assert_eq!(view.attachments[0].data, IMAGE_BYTES);
    assert_eq!(view.attachments[0].name.as_deref(), Some("secret-shot.png"));
    let view_json = serde_json::to_string(view).expect("encode receiver view");
    assert_no_source_leaks(&view_json);
    assert!(!view_json.contains("PUBLISHED_TOOL_RESULT"));

    let exported = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"disclose",
            "revision":hidden_revision,
            "include_attachments":true,
            "export":true,
        }),
    );
    assert_eq!(
        serde_json::to_value(&view.records).expect("encode receiver records"),
        exported["export"]["records"],
        "receiver records must equal the previewed projection"
    );
    let tool_call = serde_json::to_string(&view.records[1]).expect("tool call record");
    assert!(tool_call.contains("[masked]"), "{tool_call}");
    let tool_result = serde_json::to_string(&view.records[2]).expect("tool result record");
    assert!(tool_result.contains("[hidden]"), "{tool_result}");

    // Excluding attachments changes the digest and removes attachment bytes and
    // metadata from the receiver payload.
    let without_preview = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"share_snapshot",
            "revision":hidden_revision,
            "include_attachments":false,
            "expires":"7d",
        }),
    );
    let without_digest = without_preview["digest"]
        .as_str()
        .expect("without digest")
        .to_string();
    assert_ne!(without_digest, hidden_digest);
    assert_eq!(without_preview["attachments"][0]["included"], false);
    let without = sandbox.cli_ok(
        &service.url,
        &[
            "studio",
            "share_snapshot",
            &hidden_revision,
            "--confirm",
            "--preview",
            &without_digest,
            "--expires",
            "7d",
            "--no-attachments",
        ],
    );
    assert_eq!(without["include_attachments"], false);
    assert_eq!(without["attachment_count"], 0);
    let without_id = without["id"].as_str().expect("without id").to_string();
    let without_bundle = service.bundle(&without_id);
    assert_eq!(without_bundle.content_hash, without_digest);
    let without_receiver =
        open_hosted_share(&without_bundle, &SERVICE_SECRET).expect("open without bundle");
    assert!(without_receiver[0].attachments.is_empty());
    let without_json = serde_json::to_string(&without_receiver).expect("encode without");
    assert_no_source_leaks(&without_json);
    let image_hash = attachment_hash(IMAGE_BYTES);
    for excluded in ["secret-shot.png", &image_hash, "image/png"] {
        assert!(
            !without_json.contains(excluded),
            "excluded attachment leaked `{excluded}`"
        );
    }

    // Stripped revision drops the tool result record entirely.
    let stripped_preview = sandbox.studio_ok(
        &service.url,
        &json!({"op":"share_snapshot","revision":stripped_revision,"expires":"7d"}),
    );
    assert_eq!(stripped_preview["record_count"], 2);
    let stripped_digest = stripped_preview["digest"]
        .as_str()
        .expect("stripped digest")
        .to_string();
    assert_ne!(stripped_digest, hidden_digest);
    let stripped_share = sandbox.cli_ok(
        &service.url,
        &[
            "studio",
            "share_snapshot",
            &stripped_revision,
            "--confirm",
            "--preview",
            &stripped_digest,
            "--expires",
            "7d",
        ],
    );
    let stripped_id = stripped_share["id"]
        .as_str()
        .expect("stripped id")
        .to_string();
    let stripped_receiver = open_hosted_share(&service.bundle(&stripped_id), &SERVICE_SECRET)
        .expect("open stripped bundle");
    assert_eq!(stripped_receiver[0].record_count, 2);
    assert_eq!(stripped_receiver[0].records.len(), 2);
    let stripped_json = serde_json::to_string(&stripped_receiver).expect("encode stripped");
    assert!(!stripped_json.contains("PUBLISHED_TOOL_RESULT"));
    assert!(!stripped_json.contains("[hidden]"));
    assert!(!stripped_json.contains("TOOL_RESULT_MARKER"));

    // Encrypted field revisions publish only the ciphertext envelope.
    let encrypted_preview = sandbox.studio_ok(
        &service.url,
        &json!({"op":"share_snapshot","revision":encrypted_revision,"expires":"7d"}),
    );
    let encrypted_digest = encrypted_preview["digest"]
        .as_str()
        .expect("encrypted digest")
        .to_string();
    let encrypted_share = sandbox.cli_ok(
        &service.url,
        &[
            "studio",
            "share_snapshot",
            &encrypted_revision,
            "--confirm",
            "--preview",
            &encrypted_digest,
            "--expires",
            "7d",
        ],
    );
    let encrypted_id = encrypted_share["id"]
        .as_str()
        .expect("encrypted id")
        .to_string();
    let encrypted_receiver = open_hosted_share(&service.bundle(&encrypted_id), &SERVICE_SECRET)
        .expect("open encrypted bundle");
    let encrypted_json =
        serde_json::to_string(&encrypted_receiver).expect("encode encrypted receiver");
    assert!(!encrypted_json.contains("PUBLISHED_QUESTION_MARKER"));
    assert!(encrypted_json.contains("sivtr-field-v1:"));
}

#[test]
fn studio_share_fixed_snapshot_revoke_expiry_and_audit_boundaries() {
    let sandbox = Sandbox::new();
    seed_native_session(&sandbox);
    let service = MockService::start();
    let base = capture(&sandbox, &service.url);
    let expires_at =
        (Utc::now() + chrono::Duration::seconds(2)).to_rfc3339_opts(SecondsFormat::Millis, true);
    let preview = sandbox.studio_ok(
        &service.url,
        &json!({"op":"share_snapshot","revision":base,"expires":expires_at}),
    );
    let digest = preview["digest"].as_str().expect("digest").to_string();
    let created = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"share_snapshot",
            "revision":base,
            "confirm":true,
            "preview":digest,
            "expires":expires_at,
        }),
    );
    let id = created["id"].as_str().expect("share id").to_string();

    let listed = sandbox.cli_ok(&service.url, &["share", "list", "--json"]);
    let record = listed["shares"]
        .as_array()
        .expect("shares")
        .iter()
        .find(|share| share["id"] == id)
        .expect("fixed snapshot listed");
    assert_eq!(record["transport"], "hosted");
    assert_eq!(record["live"], false);
    assert_eq!(record["fixed_snapshot"], true);
    assert_eq!(record["content_hash"], digest);
    assert_eq!(record["status"], "expiring");

    let first_page = sandbox.run(&service.url, &["share", "list"], None);
    assert!(first_page.status.success());
    assert!(String::from_utf8_lossy(&first_page.stdout).contains("\tfixed"));

    // The fixed snapshot never rebuilds from the archive after it changes.
    let conn = Connection::open(sandbox.sivtr_home.join("cache/archive.db")).expect("archive");
    let mut changed = Session::from_events(
        SessionId::new("native-share").expect("session id"),
        "claude",
        vec![SessionEvent::Message {
            role: MessageRole::User,
            text: "CHANGED_AFTER_SHARE".to_string(),
            at: None,
        }],
    );
    changed.cwd = Some("/changed/cwd".to_string());
    ingest(&conn, &changed, None, SessionOrigin::Native).expect("change archive session");
    let refresh_error = sandbox.cli_err(&service.url, &["share", "refresh", &id]);
    assert!(
        refresh_error.contains("fixed snapshot and cannot be refreshed"),
        "{refresh_error}"
    );
    let page_before = sandbox.run(&service.url, &["share", "audit", &id, "--json"], None);
    assert!(
        page_before.status.success(),
        "{}",
        String::from_utf8_lossy(&page_before.stderr)
    );

    // Receiver page delivery is parsed by the real hosted receiver and logged
    // by the service, not synthesized locally.
    let receiver = open_hosted_share(&service.bundle(&id), &SERVICE_SECRET).expect("receiver");
    let receiver_json = serde_json::to_string(&receiver).expect("receiver json");
    assert!(
        receiver_json.contains("PUBLISHED_QUESTION_MARKER")
            || receiver_json.contains("ORIGINAL_BODY_MARKER")
    );
    assert!(!receiver_json.contains("CHANGED_AFTER_SHARE"));
    let audit_events = service.audit_events(&id);
    assert!(
        audit_events.is_empty(),
        "direct receiver parse is not a page view"
    );

    // Simulate two real page deliveries through the loopback service.
    let page_url = format!("{}/s/{id}", service.url);
    for _ in 0..2 {
        let response = ureq::get(&page_url).call();
        assert!(
            response.is_ok(),
            "page delivery should succeed before expiry"
        );
    }
    let audit = sandbox.cli_ok(&service.url, &["share", "audit", &id, "--json"]);
    assert_eq!(audit["id"], id);
    assert_eq!(audit["transport"], "hosted");
    assert_eq!(audit["fixed_snapshot"], true);
    assert_eq!(audit["status"], "expiring");
    assert_eq!(audit["content_hash"], digest);
    assert_eq!(audit["service"], service.url);
    assert_eq!(audit["server_access"]["origin"], "server");
    let server_events = audit["server_access"]["events"].as_array().expect("events");
    assert_eq!(server_events.len(), 2);
    assert!(server_events
        .iter()
        .all(|event| event["event"] == "page_view"));
    let local_events = audit["local_events"].as_array().expect("local events");
    assert!(local_events
        .iter()
        .any(|event| event["kind"] == "share.studio_snapshot" && event["origin"] == "local"));
    assert!(local_events.iter().all(|event| event["origin"] == "local"));
    let audit_text = serde_json::to_string(&audit).expect("encode audit");
    assert!(!audit_text.contains(REVOKE_TOKEN));
    assert!(!audit_text.contains(&base64url(&SERVICE_SECRET)));
    let audit_file = std::fs::read_to_string(sandbox.sivtr_home.join("cloud-audit.jsonl"))
        .expect("local audit file");
    assert!(!audit_file.contains(REVOKE_TOKEN));
    assert!(!audit_file.contains(&base64url(&SERVICE_SECRET)));
    assert!(audit_file.contains("share.studio_snapshot"));
    let local_audit = sandbox.cli_ok(&service.url, &["audit", "--json"]);
    assert!(local_audit["events"]
        .as_array()
        .expect("audit events")
        .iter()
        .all(|event| event["origin"] == "local"));

    // Wrong revoke tokens are rejected without removing the link or registry.
    let wrong = sandbox.cli_err(
        &service.url,
        &[
            "share",
            "revoke",
            &id,
            "--token",
            "wrong-revoke-token",
            "--service",
            &service.url,
            "--json",
        ],
    );
    assert!(!wrong.contains("wrong-revoke-token"), "{wrong}");
    assert!(service.has_share(&id));
    let still_listed = sandbox.cli_ok(&service.url, &["share", "list", "--json"]);
    assert!(still_listed["shares"]
        .as_array()
        .expect("shares")
        .iter()
        .any(|share| share["id"] == id));

    // Wait for the actual expiry instant; delivery and local status agree.
    let deadline = DateTime::parse_from_rfc3339(&expires_at)
        .expect("expiry timestamp")
        .with_timezone(&Utc);
    while Utc::now() <= deadline + chrono::Duration::milliseconds(50) {
        std::thread::sleep(Duration::from_millis(25));
    }
    let expired = ureq::get(&page_url).call();
    assert!(expired.is_err(), "expired page must not be served");
    let expired_list = sandbox.cli_ok(&service.url, &["share", "list", "--json"]);
    let expired_record = expired_list["shares"]
        .as_array()
        .expect("shares")
        .iter()
        .find(|share| share["id"] == id)
        .expect("expired share listed");
    assert_eq!(expired_record["status"], "expired");
    let pruned = sandbox.cli_ok(&service.url, &["share", "prune-expired", "--json"]);
    assert_eq!(pruned["hosted"], 1);
    assert_eq!(pruned["errors"].as_array().expect("errors").len(), 0);
    assert!(!service.has_share(&id));
    let after_prune = sandbox.cli_ok(&service.url, &["share", "list", "--json"]);
    assert!(!after_prune["shares"]
        .as_array()
        .expect("shares")
        .iter()
        .any(|share| share["id"] == id));

    // A fresh fixed snapshot can be revoked through the usual CLI entry.
    let second_expiry =
        (Utc::now() + chrono::Duration::hours(1)).to_rfc3339_opts(SecondsFormat::Millis, true);
    let second_preview = sandbox.studio_ok(
        &service.url,
        &json!({"op":"share_snapshot","revision":base,"expires":second_expiry}),
    );
    let second_digest = second_preview["digest"]
        .as_str()
        .expect("second digest")
        .to_string();
    let second = sandbox.cli_ok(
        &service.url,
        &[
            "studio",
            "share_snapshot",
            &base,
            "--confirm",
            "--preview",
            &second_digest,
            "--expires",
            &second_expiry,
        ],
    );
    let second_id = second["id"].as_str().expect("second id").to_string();
    let revoked = sandbox.cli_ok(&service.url, &["share", "revoke", &second_id, "--json"]);
    assert_eq!(revoked["revoked"], true);
    assert_eq!(revoked["mode"], "hosted");
    assert!(!service.has_share(&second_id));
    let gone = ureq::get(&format!("{}/s/{second_id}", service.url)).call();
    assert!(gone.is_err(), "revoked page must not be served");
    let audit_gone = sandbox.cli_err(&service.url, &["share", "audit", &second_id]);
    assert!(audit_gone.contains("not recorded"), "{audit_gone}");
}

#[test]
fn studio_share_preview_rejects_over_limit_payload_before_upload() {
    let sandbox = Sandbox::new();
    let cache = sandbox.sivtr_home.join("cache");
    std::fs::create_dir_all(&cache).expect("cache directory");
    let conn = Connection::open(cache.join("archive.db")).expect("archive");
    schema::init_schema(&conn).expect("schema");
    let payload = vec![b'x'; 12_582_913];
    let hash = attachment_hash(&payload);
    let mut events = vec![SessionEvent::Message {
        role: MessageRole::User,
        text: "oversized share marker".to_string(),
        at: None,
    }];
    for index in 0..4 {
        events.push(SessionEvent::Attachment {
            media_type: "image/png".to_string(),
            name: Some(format!("shot-{index}.png")),
            at: None,
            hash: hash.clone(),
            bytes: payload.len() as u64,
        });
    }
    let mut session = Session::from_events(
        SessionId::new("oversized-share").expect("session id"),
        "claude",
        events,
    );
    session.attachments.insert(hash, payload);
    ingest(
        &conn,
        &session,
        Some(&NativeLink {
            session_id: session.id.clone(),
            provider: "claude".to_string(),
            native_id: "oversized-share".to_string(),
            path: None,
        }),
        SessionOrigin::Native,
    )
    .expect("seed oversized session");
    let service = MockService::start();
    let captured = sandbox.studio_ok(
        &service.url,
        &json!({"op":"capture","source":"claude/oversized-share"}),
    );
    let revision = captured["revision"].as_str().expect("revision").to_string();
    let error = sandbox.studio_err(
        &service.url,
        &json!({"op":"share_snapshot","revision":revision,"expires":"7d"}),
    );
    assert!(error.contains("over the 48 MiB share limit"), "{error}");
    assert_eq!(service.requests(), 0);
    let no_attachments = sandbox.studio_ok(
        &service.url,
        &json!({
            "op":"share_snapshot",
            "revision":revision,
            "include_attachments":false,
            "expires":"7d",
        }),
    );
    assert_eq!(no_attachments["status"], "preview");
    assert_eq!(no_attachments["attachment_count"], 4);
    assert_eq!(no_attachments["attachments"][0]["included"], false);
}
