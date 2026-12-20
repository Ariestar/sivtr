//! Env-gated cloud integration checks for Thread graph replication.
//!
//! Set `SIVTR_TEST_S3_URL` (and the usual AWS credential env vars plus
//! `SIVTR_TEST_S3_REGION` / `SIVTR_TEST_S3_ENDPOINT` when needed) to run
//! against a real S3-compatible bucket. Without it the test is a no-op.

use rusqlite::Connection;
use serde_json::json;
use sivtr_cloud::backend_for_remote;
use sivtr_core::thread::{self, sync::ThreadSyncEnv};

fn open_device() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    sivtr_core::archive::schema::init_schema(&conn).expect("archive schema");
    thread::init(&conn).expect("thread schema");
    conn
}

#[test]
fn s3_two_device_thread_sync() {
    let Ok(url) = std::env::var("SIVTR_TEST_S3_URL") else {
        eprintln!("skipping S3 integration test: SIVTR_TEST_S3_URL is not set");
        return;
    };
    let region = std::env::var("SIVTR_TEST_S3_REGION").ok();
    let endpoint = std::env::var("SIVTR_TEST_S3_ENDPOINT").ok();
    let backend = backend_for_remote(&url, None, region.as_deref(), endpoint.as_deref())
        .expect("open S3 backend");
    sivtr_core::cloud::probe_backend(backend.as_ref()).expect("probe S3 backend");

    let key = [91_u8; 32];
    let device_a = open_device();
    let created = thread::execute(
        &device_a,
        json!({
            "op": "thread_create",
            "title": "S3 shared thread",
            "text": "from device a",
            "policy": "cloud-backed",
        }),
    )
    .expect("create thread");
    let thread_id = created["thread"]["id"]
        .as_str()
        .expect("thread id")
        .to_string();
    let env_a = ThreadSyncEnv {
        backend: backend.as_ref(),
        key,
        device_id: "device-a".to_string(),
        remote: url.clone(),
    };
    thread::sync::push(&device_a, &env_a).expect("push a");

    let device_b = open_device();
    let env_b = ThreadSyncEnv {
        backend: backend.as_ref(),
        key,
        device_id: "device-b".to_string(),
        remote: url,
    };
    let pulled = thread::sync::pull(&device_b, &env_b).expect("pull b");
    assert!(
        pulled["added"].as_u64().unwrap_or(0) >= 1,
        "expected the shared thread to be pulled: {pulled}"
    );
    let local = thread::store::get_thread(&device_b, &thread_id).expect("thread b");
    assert_eq!(
        local.head_version,
        created["thread"]["head_version"].as_str().expect("head")
    );
    assert!(thread::store::list_runs_for_thread(&device_b, &thread_id)
        .expect("runs")
        .is_empty());
}
