//! Env-gated cloud integration checks.
//!
//! Set `SIVTR_TEST_S3_URL` (and the usual AWS credential env vars plus
//! `SIVTR_TEST_S3_REGION` / `SIVTR_TEST_S3_ENDPOINT` when needed) to run
//! against a real S3-compatible bucket. Without it the test is a no-op.

use std::collections::BTreeSet;
use std::path::Path;

use sivtr_cloud::backend_for_remote;
use sivtr_core::archive::schema::init_schema;
use sivtr_core::archive::store::{self, SessionUpsert};
use sivtr_core::cloud;
use sivtr_core::record::model::{
    MessageRole, WorkContent, WorkPart, WorkPartBody, WorkRecord, WorkSessionRef, WorkTime,
};
use sivtr_core::record::RECORD_SCHEMA_VERSION;

fn record(session_id: &str, text: &str) -> WorkRecord {
    WorkRecord {
        schema_version: RECORD_SCHEMA_VERSION,
        work_ref: sivtr_core::record::WorkRef::terminal(session_id, 1),
        session: WorkSessionRef {
            canonical_id: Some(session_id.to_string()),
            path: None,
            provider: None,
        },
        cwd: None,
        time: WorkTime::default(),
        status: None,
        title: session_id.to_string(),
        parts: vec![WorkPart {
            seq: 1,
            occurred_at: None,
            body: WorkPartBody::Message {
                role: MessageRole::Assistant,
                label: None,
                content: WorkContent::Text {
                    content: text.to_string(),
                    ansi: None,
                },
            },
        }],
    }
}

#[test]
fn s3_two_device_push_and_pull() {
    let Ok(url) = std::env::var("SIVTR_TEST_S3_URL") else {
        eprintln!("skipping S3 integration test: SIVTR_TEST_S3_URL is not set");
        return;
    };
    let region = std::env::var("SIVTR_TEST_S3_REGION").ok();
    let endpoint = std::env::var("SIVTR_TEST_S3_ENDPOINT").ok();
    let backend = backend_for_remote(&url, None, region.as_deref(), endpoint.as_deref())
        .expect("open S3 backend");
    cloud::probe_backend(backend.as_ref()).expect("probe S3 backend");

    let key = [91_u8; 32];
    let device_a = tempfile::tempdir().expect("device a home");
    let conn_a = open_home(device_a.path(), &key);
    seed(&conn_a, "device-a-session", "from device a");
    cloud::sync_push_excluding_with(
        &conn_a,
        backend.as_ref(),
        &key,
        "device-a",
        &BTreeSet::new(),
        false,
    )
    .expect("push a");
    drop(conn_a);

    let device_b = tempfile::tempdir().expect("device b home");
    let conn_b = open_home(device_b.path(), &key);
    seed(&conn_b, "device-b-session", "from device b");
    cloud::sync_push_excluding_with(
        &conn_b,
        backend.as_ref(),
        &key,
        "device-b",
        &BTreeSet::new(),
        false,
    )
    .expect("push b");
    drop(conn_b);

    let restored = tempfile::tempdir().expect("restore home");
    let conn = open_home(restored.path(), &key);
    let report = cloud::sync_pull(&conn, backend.as_ref(), &key).expect("pull");
    assert_eq!(report.sessions_added, 2);
    for session_id in ["device-a-session", "device-b-session"] {
        assert!(
            store::session_row_by_key(&conn, "terminal", session_id)
                .expect("read row")
                .is_some(),
            "{session_id} should be restored"
        );
    }
}

fn open_home(home: &Path, key: &[u8; 32]) -> rusqlite::Connection {
    std::env::set_var("SIVTR_HOME", home);
    std::fs::write(home.join("cloud.key"), key).expect("write cloud key");
    let conn = sivtr_core::archive::open().expect("open archive");
    init_schema(&conn).expect("archive schema");
    conn
}

fn seed(conn: &rusqlite::Connection, session_id: &str, text: &str) {
    let records = vec![record(session_id, text)];
    store::upsert_session(
        conn,
        &SessionUpsert {
            provider: "terminal",
            session_id,
            source_path: Path::new(&format!("memory://{session_id}")),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (0, 0, 1),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("seed session");
}
