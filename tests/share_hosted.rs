//! End-to-end coverage for the hosted Thread Version snapshot share path.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::{Arc, Mutex};

use sivtr_core::cloud::{open_hosted_share, recipient_public_key, HostedShareBundle};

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

/// Minimal mock of the hosted share service: one key fetch and one bundle
/// upload per fixed Version snapshot share.
fn serve_share_service(
    secret: [u8; 32],
    requests: usize,
) -> (String, std::thread::JoinHandle<()>, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock service");
    let address = listener.local_addr().expect("mock address");
    let public_key = recipient_public_key(&secret);
    let uploads = Arc::new(Mutex::new(Vec::new()));
    let captured = uploads.clone();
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
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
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
            if request_line.starts_with("POST /api/shares") {
                if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                    captured
                        .lock()
                        .expect("uploads lock")
                        .push(String::from_utf8_lossy(&buffer[position + 4..]).to_string());
                }
            }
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
    (format!("http://{address}"), handle, uploads)
}

#[test]
fn thread_share_publishes_a_fixed_version_snapshot_without_personal_cloud() {
    let home = tempfile::tempdir().expect("temp home");
    let created = Command::new(env!("CARGO_BIN_EXE_sivtr"))
        .args([
            "thread",
            "new",
            "--title",
            "Hosted Thread",
            "--text",
            "hosted-unique-marker",
            "--response",
            "hosted answer",
            "--json",
        ])
        .env("SIVTR_HOME", home.path())
        .output()
        .expect("run thread new");
    assert!(
        created.status.success(),
        "thread new failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let created_json: serde_json::Value =
        serde_json::from_slice(&created.stdout).expect("thread new JSON");
    let thread_id = created_json["thread"]["id"]
        .as_str()
        .expect("thread id")
        .to_string();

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

    let preview = Command::new(env!("CARGO_BIN_EXE_sivtr"))
        .args(["thread", "share", &thread_id, "--json"])
        .env("SIVTR_HOME", home.path())
        .output()
        .expect("run thread share preview");
    assert!(
        preview.status.success(),
        "share preview failed: {}",
        String::from_utf8_lossy(&preview.stderr)
    );
    let preview_json: serde_json::Value =
        serde_json::from_slice(&preview.stdout).expect("preview JSON");
    let digest = preview_json["digest"]
        .as_str()
        .expect("preview digest")
        .to_string();
    let version_id = preview_json["version"]
        .as_str()
        .expect("preview version")
        .to_string();
    assert_eq!(preview_json["status"], "preview");
    assert_eq!(preview_json["fixed_snapshot"], true);

    let secret = [61_u8; 32];
    let (service, handle, uploads) = serve_share_service(secret, 2);
    let confirm = Command::new(env!("CARGO_BIN_EXE_sivtr"))
        .args([
            "thread",
            "share",
            &thread_id,
            "--confirm",
            "--preview",
            &digest,
            "--expires",
            "7d",
            "--json",
        ])
        .env("SIVTR_HOME", home.path())
        .env("SIVTR_SHARE_SERVICE_URL", &service)
        .env("SIVTR_SHARE_BASE_URL", "https://sivtr.pages.dev")
        .output()
        .expect("run thread share confirm");
    handle.join().expect("mock service thread");
    assert!(
        confirm.status.success(),
        "share confirm failed: {}",
        String::from_utf8_lossy(&confirm.stderr)
    );
    let confirm_json: serde_json::Value =
        serde_json::from_slice(&confirm.stdout).expect("confirm JSON");
    assert_eq!(confirm_json["status"], "created");
    assert_eq!(confirm_json["mode"], "hosted");
    assert_eq!(confirm_json["fixed_snapshot"], true);
    assert_eq!(
        confirm_json["scope"],
        format!("version:{thread_id}@{version_id}")
    );
    assert!(
        confirm_json["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://sivtr.pages.dev/s/cap-web-")),
        "{confirm_json}"
    );
    assert_eq!(
        before,
        std::fs::read(&cloud_config).expect("read config after"),
        "hosted share must not touch personal cloud config"
    );
    assert!(
        !sentinel_remote.exists(),
        "hosted share must not create the personal remote"
    );

    let uploads = uploads.lock().expect("uploads lock");
    assert_eq!(uploads.len(), 1, "expected one uploaded bundle");
    assert!(
        !uploads[0].contains("hosted-unique-marker"),
        "uploaded payload must not contain plaintext"
    );
    let wrapper: serde_json::Value =
        serde_json::from_str(&uploads[0]).expect("uploaded bundle JSON");
    let uploaded: HostedShareBundle =
        serde_json::from_value(wrapper["bundle"].clone()).expect("uploaded bundle payload");
    let views = open_hosted_share(&uploaded, &secret).expect("open uploaded bundle");
    assert!(views.iter().any(|view| view
        .records
        .iter()
        .any(|record| record.combined_text().contains("hosted-unique-marker"))));
}
