//! End-to-end coverage for the default hosted `share create` path.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;

use rusqlite::Connection;
use sivtr_core::archive::{schema, store};
use sivtr_core::cloud::{prepare_hosted_selection_share, recipient_public_key, HostedShareBundle};
use sivtr_core::record::model::{
    MessageRole, WorkActionStatus, WorkActor, WorkContent, WorkContentBlock, WorkPart,
    WorkPartBody, WorkRecord, WorkSessionRef, WorkTarget, WorkTime,
};
use sivtr_core::record::refs::WorkRef;

fn seed_session(home: &Path, session_id: &str, marker: &str) {
    seed_session_keyed(
        home,
        "terminal",
        session_id,
        "memory://share-test",
        session_id,
        marker,
    );
}

fn seed_session_keyed(
    home: &Path,
    provider: &str,
    archive_session_id: &str,
    source_path: &str,
    record_session_id: &str,
    marker: &str,
) {
    let cache = home.join("cache");
    std::fs::create_dir_all(&cache).expect("cache dir");
    let conn = Connection::open(cache.join("archive.db")).expect("archive");
    schema::init_schema(&conn).expect("schema");
    let record = WorkRecord {
        schema_version: 1,
        work_ref: WorkRef::terminal(record_session_id, 1),
        session: WorkSessionRef {
            id: record_session_id.to_string(),
            canonical_id: None,
            path: None,
        },
        cwd: None,
        time: WorkTime::from_components(Some("2026-01-01T00:00:00Z".into()), None, None),
        status: None,
        title: format!("share test {marker}"),
        parts: vec![WorkPart {
            seq: 1,
            occurred_at: None,
            body: WorkPartBody::Message {
                role: MessageRole::User,
                label: None,
                content: WorkContent::Text {
                    content: marker.to_string(),
                    ansi: None,
                },
            },
        }],
    };
    store::upsert_session(
        &conn,
        &store::SessionUpsert {
            provider,
            session_id: archive_session_id,
            source_path: Path::new(source_path),
            cwd: None,
            workspace_key: "",
            title: Some("share test"),
            stamp: (1, 1, 1),
            fingerprint: 1,
            records: &[record],
            usage_events: &[],
        },
    )
    .expect("seed session");
}

fn serve_share_service(secret: [u8; 32], requests: usize) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock service");
    let address = listener.local_addr().expect("mock address");
    let public_key = recipient_public_key(&secret);
    let handle = std::thread::spawn(move || {
        for _ in 0..requests {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buffer = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                let read = stream.read(&mut chunk).expect("read request");
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&buffer[..position]);
                    let length = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("Content-Length: "))
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    let body_start = position + 4;
                    while buffer.len() < body_start + length {
                        let read = stream.read(&mut chunk).expect("read body");
                        if read == 0 {
                            break;
                        }
                        buffer.extend_from_slice(&chunk[..read]);
                    }
                    break;
                }
            }
            let request_line = String::from_utf8_lossy(&buffer);
            let body = serde_json::json!({ "public_key": base64url(&public_key) });
            let payload = if request_line.starts_with("GET /api/key") {
                body.to_string()
            } else {
                "{\"id\":\"cap-web-test\",\"revoke_token\":\"test-revoke-token\"}".to_string()
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            stream
                .write_all(response.as_bytes())
                .expect("write response");
        }
    });
    (format!("http://{address}"), handle)
}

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

#[test]
fn hosted_share_defaults_without_personal_cloud() {
    let home = tempfile::tempdir().expect("temp home");
    seed_session(home.path(), "hosted-session", "hosted-unique-marker");
    let secret = [61_u8; 32];
    let (service, handle) = serve_share_service(secret, 4);
    let run_create = || {
        Command::new(env!("CARGO_BIN_EXE_sivtr"))
            .args([
                "share",
                "create",
                "--scope",
                "session:hosted-session",
                "--expires",
                "7d",
            ])
            .env("SIVTR_HOME", home.path())
            .env("SIVTR_SHARE_SERVICE_URL", &service)
            .env("SIVTR_SHARE_BASE_URL", "https://sivtr.pages.dev")
            .output()
            .expect("run share create")
    };

    let fresh = run_create();
    assert!(
        fresh.status.success(),
        "fresh-home share create failed: {}",
        String::from_utf8_lossy(&fresh.stderr)
    );
    assert!(
        String::from_utf8_lossy(&fresh.stdout).contains("https://sivtr.pages.dev/s/cap-web-"),
        "{}",
        String::from_utf8_lossy(&fresh.stdout)
    );

    let sentinel_remote = home.path().join("sentinel-remote");
    let cloud_config = home.path().join("cloud.toml");
    std::fs::write(
        &cloud_config,
        format!(
            "remote = \"file://{}\"\n",
            sentinel_remote.to_string_lossy().replace('\\', "/")
        ),
    )
    .expect("sentinel cloud config");
    let before = std::fs::read(&cloud_config).expect("read config before");

    let isolated = run_create();
    assert!(
        isolated.status.success(),
        "share create with sentinel config failed: {}",
        String::from_utf8_lossy(&isolated.stderr)
    );
    let stdout = String::from_utf8_lossy(&isolated.stdout);
    assert!(
        stdout.contains("https://sivtr.pages.dev/s/cap-web-"),
        "{stdout}"
    );
    assert_eq!(
        before,
        std::fs::read(&cloud_config).expect("read config after"),
        "personal cloud config must stay untouched"
    );
    assert!(
        !sentinel_remote.exists(),
        "hosted share must not create the personal remote"
    );
    handle.join().expect("mock service thread");
}

#[test]
fn hosted_share_resolves_short_display_id_to_source_path() {
    let home = tempfile::tempdir().expect("temp home");
    let archive_id = "C:/grok/sessions/01a24017-a063-7bd1-8222-b6ced89e8137";
    seed_session_keyed(
        home.path(),
        "grok",
        archive_id,
        archive_id,
        "01a24017",
        "grok path lookup marker",
    );
    let secret = [63_u8; 32];
    let (service, handle) = serve_share_service(secret, 2);
    let output = Command::new(env!("CARGO_BIN_EXE_sivtr"))
        .args([
            "share",
            "create",
            "--scope",
            "session:01a24017",
            "--expires",
            "7d",
        ])
        .env("SIVTR_HOME", home.path())
        .env("SIVTR_SHARE_SERVICE_URL", &service)
        .env("SIVTR_SHARE_BASE_URL", "https://sivtr.pages.dev")
        .output()
        .expect("run share create");
    handle.join().expect("mock service thread");
    assert!(
        output.status.success(),
        "short-id share create failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("https://sivtr.pages.dev/s/cap-web-"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn hosted_bundle_serializes_without_plaintext() {
    let home = tempfile::tempdir().expect("temp home");
    seed_session(home.path(), "bundle-session", "bundle-unique-marker");
    let conn = Connection::open(home.path().join("cache/archive.db")).expect("archive");
    let bundle = sivtr_core::cloud::prepare_hosted_share(
        &conn,
        &sivtr_core::cloud::CapabilityScope::Session("bundle-session".into()),
        &recipient_public_key(&[62_u8; 32]),
        "cap-web-bundle",
        None,
    )
    .expect("prepare bundle");
    let encoded = serde_json::to_string(&bundle).expect("serialize bundle");
    assert!(!encoded.contains("bundle-unique-marker"));
    let _: HostedShareBundle = serde_json::from_str(&encoded).expect("bundle round trip");
}

fn browser_message(seq: usize, role: MessageRole, text: &str) -> WorkPart {
    WorkPart {
        seq,
        occurred_at: None,
        body: WorkPartBody::Message {
            role,
            label: None,
            content: WorkContent::Text {
                content: text.to_string(),
                ansi: None,
            },
        },
    }
}

fn browser_action(
    seq: usize,
    target: WorkTarget,
    input: Option<WorkContent>,
    output: &str,
    status: WorkActionStatus,
    exit_code: Option<i32>,
) -> WorkPart {
    WorkPart {
        seq,
        occurred_at: None,
        body: WorkPartBody::Action {
            id: format!("action-{seq}"),
            actor: WorkActor::Agent,
            target,
            title: None,
            input,
            output: (!output.is_empty())
                .then(|| {
                    vec![WorkContentBlock {
                        content: WorkContent::Text {
                            content: output.to_string(),
                            ansi: None,
                        },
                        start_line: None,
                    }]
                })
                .unwrap_or_default(),
            status,
            exit_code,
        },
    }
}

fn browser_record(session: &str, index: usize, title: &str, parts: Vec<WorkPart>) -> WorkRecord {
    WorkRecord {
        schema_version: 1,
        work_ref: WorkRef::terminal(session, index),
        session: WorkSessionRef {
            id: session.to_string(),
            canonical_id: None,
            path: None,
        },
        cwd: None,
        time: WorkTime::from_components(Some("2026-12-04T10:00:00Z".into()), None, None),
        status: None,
        title: title.to_string(),
        parts,
    }
}

fn seed_records(home: &Path, session: &str, records: &[WorkRecord]) {
    let cache = home.join("cache");
    std::fs::create_dir_all(&cache).expect("cache dir");
    let conn = Connection::open(cache.join("archive.db")).expect("archive");
    schema::init_schema(&conn).expect("schema");
    store::upsert_session(
        &conn,
        &store::SessionUpsert {
            provider: "terminal",
            session_id: session,
            source_path: Path::new(&format!("memory://{session}")),
            cwd: None,
            workspace_key: "",
            title: Some(session),
            stamp: (1, 1, 1),
            fingerprint: 1,
            records,
            usage_events: &[],
        },
    )
    .expect("seed records");
}

/// Seeds a disposable archive for a live share check.
#[test]
#[ignore = "seeds the archive under SIVTR_SEED_HOME for a live share check"]
fn seed_live_share_archive() {
    let home = std::env::var("SIVTR_SEED_HOME").expect("SIVTR_SEED_HOME");
    seed_session(
        Path::new(&home),
        "live-check-session",
        "live share check marker",
    );
}

/// Writes a fine-grained bundle for the local Worker + browser check.
#[test]
#[ignore = "writes a browser-verification bundle to SIVTR_SHARE_BUNDLE_OUT"]
fn export_selection_bundle_for_browser() {
    let out = std::env::var("SIVTR_SHARE_BUNDLE_OUT").expect("SIVTR_SHARE_BUNDLE_OUT");
    let home = tempfile::tempdir().expect("temp home");
    let alpha = browser_record(
        "browser-alpha",
        1,
        "Selected alpha turn",
        vec![
            browser_message(1, MessageRole::User, "alpha selected user marker"),
            browser_message(2, MessageRole::Assistant, "alpha selected assistant marker"),
            browser_message(3, MessageRole::Reasoning, "alpha selected thinking marker"),
            browser_message(4, MessageRole::System, "alpha selected skill marker"),
            browser_action(
                5,
                WorkTarget::Shell,
                Some(WorkContent::Text {
                    content: "echo alpha".into(),
                    ansi: None,
                }),
                "alpha selected shell marker",
                WorkActionStatus::Completed,
                Some(0),
            ),
            browser_action(
                6,
                WorkTarget::Tool {
                    name: Some("Read".into()),
                },
                Some(WorkContent::Text {
                    content: "alpha selected tool input".into(),
                    ansi: None,
                }),
                "",
                WorkActionStatus::Completed,
                None,
            ),
            browser_action(
                7,
                WorkTarget::Tool {
                    name: Some("Grep".into()),
                },
                None,
                "alpha selected result marker",
                WorkActionStatus::Completed,
                None,
            ),
            browser_action(
                8,
                WorkTarget::Tool {
                    name: Some("Write".into()),
                },
                Some(WorkContent::Text {
                    content: "alpha selected error input".into(),
                    ansi: None,
                }),
                "",
                WorkActionStatus::Failed,
                Some(1),
            ),
        ],
    );
    let alpha_unselected = browser_record(
        "browser-alpha",
        2,
        "Unselected alpha turn",
        vec![browser_message(
            1,
            MessageRole::User,
            "alpha unselected marker",
        )],
    );
    let beta = browser_record(
        "browser-beta",
        1,
        "Selected beta turn",
        vec![browser_message(
            1,
            MessageRole::Assistant,
            "beta selected marker",
        )],
    );
    let beta_unselected = browser_record(
        "browser-beta",
        2,
        "Unselected beta turn",
        vec![browser_message(
            1,
            MessageRole::User,
            "beta unselected marker",
        )],
    );
    seed_records(
        home.path(),
        "browser-alpha",
        &[alpha.clone(), alpha_unselected],
    );
    seed_records(
        home.path(),
        "browser-beta",
        &[beta.clone(), beta_unselected],
    );

    let conn = Connection::open(home.path().join("cache/archive.db")).expect("archive");
    let bundle = prepare_hosted_selection_share(
        &conn,
        &[alpha.work_ref.whole(), beta.work_ref.whole()],
        &recipient_public_key(&[66_u8; 32]),
        "cap-web-browser",
        None,
    )
    .expect("prepare browser bundle");
    std::fs::write(out, serde_json::to_vec(&bundle).expect("serialize bundle"))
        .expect("write browser bundle");
}
