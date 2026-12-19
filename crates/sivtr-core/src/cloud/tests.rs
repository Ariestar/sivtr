use super::*;
use crate::archive::schema::init_schema;
use crate::archive::store::SessionUpsert;
use crate::record::model::MessageRole;
use crate::studio::drive::policy::{self as drive_policy, PolicyFields};
use crate::test_fixtures::{message_part, terminal_record};
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::path::Path;

struct MemoryBackend {
    objects: std::sync::Mutex<BTreeMap<String, Vec<u8>>>,
}

impl MemoryBackend {
    fn new() -> Self {
        Self {
            objects: std::sync::Mutex::new(BTreeMap::new()),
        }
    }
}

impl CloudBackend for MemoryBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        self.objects
            .lock()
            .expect("mutex poisoned")
            .insert(key.to_string(), bytes.to_vec());
        Ok(())
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        let mut objects = self.objects.lock().expect("mutex poisoned");
        if objects.contains_key(key) {
            return Ok(false);
        }
        objects.insert(key.to_string(), bytes.to_vec());
        Ok(true)
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .objects
            .lock()
            .expect("mutex poisoned")
            .get(key)
            .cloned())
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.objects.lock().expect("mutex poisoned").remove(key);
        Ok(())
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        Ok(self
            .objects
            .lock()
            .expect("mutex poisoned")
            .iter()
            .filter(|(key, _)| key.starts_with(prefix))
            .map(|(key, bytes)| CloudObject {
                key: key.clone(),
                modified: None,
                size: bytes.len() as u64,
            })
            .collect())
    }
}

#[test]
fn envelope_round_trip_uses_aad() {
    let key = [7_u8; 32];
    let envelope = encrypt(b"payload", &key, "aad").expect("encrypt");
    assert_eq!(
        decrypt(&envelope, &key, "aad").expect("decrypt"),
        b"payload"
    );
    assert!(decrypt(&envelope, &key, "other").is_err());
}

#[test]
fn content_defined_chunks_cover_bytes_and_stay_bounded() {
    let data = (0..(3 * 1024 * 1024u32))
        .map(|index| (index.wrapping_mul(31) % 251) as u8)
        .collect::<Vec<_>>();
    let pieces = split_chunks(&data);
    assert!(!pieces.is_empty());
    assert_eq!(
        pieces.iter().map(|piece| piece.len()).sum::<usize>(),
        data.len()
    );
    assert!(pieces
        .iter()
        .all(|piece| !piece.is_empty() && piece.len() <= CHUNK_MAX_BYTES));
}

#[test]
fn chunk_hash_is_content_addressed() {
    let first = sha256_hex(b"same");
    let second = sha256_hex(b"same");
    assert_eq!(first, second);
    assert_eq!(
        chunk_key(&first, "scope").expect("key"),
        format!("objects/scope/{}/{}", &first[..2], first)
    );
}

#[test]
fn chunks_round_trip_in_their_declared_codec() {
    let data = b"cloud chunk payload ".repeat(4096);
    let compressed = compress(&data, ChunkCodec::Zstd).expect("compress");
    assert!(
        compressed.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]),
        "new chunks must use the zstd frame format"
    );
    assert_eq!(
        decompress(&compressed, ChunkCodec::Zstd).expect("decompress"),
        data
    );

    use std::io::Write as _;
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(&data).expect("write gzip");
    let gzip = gzip.finish().expect("finish gzip");
    assert!(gzip.starts_with(&[0x1f, 0x8b]));
    assert_eq!(
        decompress(&gzip, ChunkCodec::Gzip).expect("decompress hosted gzip"),
        data
    );
}

#[test]
fn sync_push_pull_and_verify_round_trip() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("session-1", 1, "first", "cloud payload")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "session-1",
            source_path: Path::new("memory://session-1"),
            cwd: None,
            workspace_key: "",
            title: Some("first"),
            stamp: (0, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");

    let backend = MemoryBackend::new();
    let key = [9_u8; 32];
    let pushed = sync_push(&conn, &backend, &key, "test-device").expect("push");
    assert_eq!(pushed.generation, 1);
    assert_eq!(pushed.sessions_written, 1);
    assert!(pushed.chunks_uploaded > 0);

    let status = sync_status(&conn, &backend, &key).expect("status");
    assert!(status.missing.is_empty());
    assert!(status.changed.is_empty());

    let verified = verify_remote(&backend, &key).expect("verify");
    assert_eq!(verified.generation, 1);
    assert_eq!(verified.sessions, 1);
    assert!(verified.chunks_checked > 0);

    conn.execute("UPDATE sessions SET cloud_backed = 0", [])
        .expect("clear cloud-backed flag");
    let pulled_identical = sync_pull(&conn, &backend, &key).expect("pull identical");
    assert_eq!(pulled_identical.sessions_added, 0);
    assert_eq!(pulled_identical.sessions_unchanged, 1);
    let row = store::list_session_rows(&conn, Some("terminal"), Some("session-1"), None)
        .expect("list sessions")
        .into_iter()
        .next()
        .expect("local session");
    assert!(row.cloud_backed, "identical pull marks the local row");

    conn.execute_batch("DELETE FROM records; DELETE FROM sessions;")
        .expect("clear archive");
    let pulled = sync_pull(&conn, &backend, &key).expect("pull");
    assert_eq!(pulled.sessions_added, 1);
    assert_eq!(pulled.records_added, 1);
    assert!(pulled.conflicts.is_empty());

    let restored = store::load_records_by_key(&conn, "terminal", "session-1", BlobMode::Full)
        .expect("load restored")
        .expect("restored session exists");
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].title, "first");
    assert_eq!(
        store::remove_missing_sessions(&conn, "terminal", &[]).expect("source cleanup"),
        0,
        "cloud-restored sessions survive source reconciliation"
    );
}

#[test]
fn stale_local_state_refreshes_from_catalog() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("stale-session", 1, "stale", "recover me")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "stale-session",
            source_path: Path::new("memory://stale-session"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (0, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");
    let backend = MemoryBackend::new();
    let key = [17_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("initial push");
    conn.execute_batch("DELETE FROM records; DELETE FROM sessions;")
        .expect("simulate stale local cache");
    sync_push(&conn, &backend, &key, "device").expect("push with stale cache");
    let pulled = sync_pull(&conn, &backend, &key).expect("refresh");
    assert_eq!(pulled.sessions_added, 1);
    assert!(
        store::load_records_by_key(&conn, "terminal", "stale-session", BlobMode::Full)
            .expect("load")
            .is_some()
    );
}

#[test]
fn repeated_push_is_idempotent() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("session-2", 1, "second", "stable payload")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "session-2",
            source_path: Path::new("memory://session-2"),
            cwd: None,
            workspace_key: "",
            title: Some("second"),
            stamp: (0, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");
    let backend = MemoryBackend::new();
    let key = [3_u8; 32];
    let first = sync_push(&conn, &backend, &key, "device").expect("first push");
    let second = sync_push(&conn, &backend, &key, "device").expect("second push");
    assert_eq!(first.generation, 1);
    assert_eq!(second.generation, 1);
    assert_eq!(second.sessions_written, 0);
    assert_eq!(second.chunks_uploaded, 0);
}

#[test]
fn cloud_hash_cache_invalidates_on_local_change() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let insert = |text: &str, stamp: (u64, u32, u64)| {
        let records = vec![terminal_record("cached", 1, "cached", text)];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "cached",
                source_path: Path::new("memory://cached"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp,
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    };
    insert("first payload", (1, 0, 13));
    let backend = MemoryBackend::new();
    let key = [51_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("initial push");
    let cached: i64 = conn
        .query_row("SELECT COUNT(*) FROM cloud_session_cache", [], |row| {
            row.get(0)
        })
        .expect("cache count");
    assert_eq!(cached, 1);
    assert!(sync_status(&conn, &backend, &key)
        .expect("warm status")
        .changed
        .is_empty());

    insert("other payload", (1, 0, 13));
    assert_eq!(
        sync_status(&conn, &backend, &key)
            .expect("changed status")
            .changed,
        vec!["terminal/cached".to_string()]
    );
    let pushed = sync_push(&conn, &backend, &key, "device").expect("second push");
    assert_eq!(pushed.generation, 2);
    assert_eq!(pushed.sessions_written, 1);
    assert!(sync_status(&conn, &backend, &key)
        .expect("clean status")
        .changed
        .is_empty());
}

#[test]
fn stale_revision_cannot_store_a_cloud_hash() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("revision", 1, "revision", "first")];
    let (_, first) = store::write_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "revision",
            source_path: Path::new("memory://revision"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (1, 0, 5),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
        store::SessionWrite {
            cloud_backed: false,
            clear_cursor: false,
            origin: crate::archive::SessionOrigin::Native,
            body: None,
            attachments: &std::collections::BTreeMap::new(),
            link: None,
        },
    )
    .expect("first insert");
    let changed = vec![terminal_record("revision", 1, "revision", "other")];
    let (_, second) = store::write_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "revision",
            source_path: Path::new("memory://revision"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (1, 0, 5),
            fingerprint: 0,
            records: &changed,
            usage_events: &[],
        },
        store::SessionWrite {
            cloud_backed: false,
            clear_cursor: false,
            origin: crate::archive::SessionOrigin::Native,
            body: None,
            attachments: &std::collections::BTreeMap::new(),
            link: None,
        },
    )
    .expect("second insert");
    assert!(first.content_revision < second.content_revision);

    store::store_cloud_hashes(&conn, &[(first, "stale".into(), true)]).expect("stale cache");
    assert!(store::cloud_hash_map(&conn).expect("cache").is_empty());
    store::store_cloud_hashes(&conn, &[(second, "fresh".into(), true)]).expect("fresh cache");
    let cache = store::cloud_hash_map(&conn).expect("cache");
    assert_eq!(cache.len(), 1);
    assert_eq!(
        cache.values().next().expect("row").content_hash.as_str(),
        "fresh"
    );
    assert_eq!(
        cache.values().next().expect("row").include_attachments,
        Some(true)
    );
    let second_row = store::session_row_by_key(&conn, "terminal", "revision")
        .expect("row lookup")
        .expect("row");
    assert!(store::cached_cloud_hash(&cache, &second_row, false).is_none());
    assert_eq!(
        store::cached_cloud_hash(&cache, &second_row, true),
        Some("fresh")
    );
}

#[test]
fn push_marks_local_sessions_as_cloud_backed() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("backed", 1, "backed", "payload")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "backed",
            source_path: Path::new("memory://backed"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (1, 0, 7),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");
    let backend = MemoryBackend::new();
    let key = [57_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    let row = store::session_row_by_key(&conn, "terminal", "backed")
        .expect("row")
        .expect("session");
    assert!(row.cloud_backed);
    assert_eq!(
        store::remove_missing_sessions(&conn, "terminal", &[]).expect("cleanup"),
        0
    );
}

#[test]
fn empty_remote_push_creates_an_initial_catalog() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let backend = MemoryBackend::new();
    let key = [53_u8; 32];
    let pushed = sync_push(&conn, &backend, &key, "device").expect("push");
    assert_eq!(pushed.generation, 1);
    assert_eq!(pushed.sessions_total, 0);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert_eq!(catalog.generation, 1);
    assert!(catalog.sessions.is_empty());
    assert_eq!(
        sync_pull(&conn, &backend, &key)
            .expect("pull")
            .sessions_added,
        0
    );
}

#[test]
fn push_keeps_a_moved_session_and_the_new_path_owner() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let upsert = |session_id: &str, path: &str| {
        let records = vec![terminal_record(session_id, 1, session_id, "payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new(path),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 7),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("upsert session");
    };
    upsert("moved", "memory://old");
    let backend = MemoryBackend::new();
    let key = [54_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("initial push");
    upsert("moved", "memory://new");
    upsert("new-owner", "memory://old");
    let pushed = sync_push(&conn, &backend, &key, "device").expect("moved push");
    assert_eq!(pushed.sessions_removed, 0);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    let paths = catalog
        .sessions
        .iter()
        .map(|entry| (entry.session_id.as_str(), entry.source_path.as_str()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(paths.get("moved"), Some(&"memory://new"));
    assert_eq!(paths.get("new-owner"), Some(&"memory://old"));
}

#[test]
fn excluded_session_does_not_remove_a_stale_remote_path_owner() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let upsert = |session_id: &str| {
        let records = vec![terminal_record(session_id, 1, session_id, "payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new("memory://shared-path"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 7),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("upsert session");
    };
    upsert("remote-owner");
    let backend = MemoryBackend::new();
    let key = [55_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("initial push");
    conn.execute(
        "DELETE FROM sessions WHERE id IN (SELECT id FROM sessions_native
             WHERE provider = 'terminal' AND session_id = 'remote-owner')",
        [],
    )
    .expect("delete local owner");
    upsert("attached");
    let excluded = BTreeSet::from([("terminal".to_string(), "attached".to_string())]);
    let pushed =
        sync_push_excluding(&conn, &backend, &key, "device", &excluded).expect("excluded push");
    assert_eq!(pushed.sessions_removed, 0);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert_eq!(catalog.sessions.len(), 1);
    assert_eq!(catalog.sessions[0].session_id, "remote-owner");
}

#[test]
fn excluded_conflicting_session_is_not_marked_cloud_backed() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let upsert = |text: &str| {
        let records = vec![terminal_record("attached", 1, text, "payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "attached",
                source_path: Path::new("memory://attached"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 7),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("upsert session");
    };
    upsert("old");
    let backend = MemoryBackend::new();
    let key = [56_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("initial push");
    conn.execute("UPDATE sessions SET cloud_backed = 0", [])
        .expect("clear marker");
    upsert("new");

    let excluded = BTreeSet::from([("terminal".to_string(), "attached".to_string())]);
    sync_push_excluding(&conn, &backend, &key, "device", &excluded).expect("excluded push");
    let rows = store::list_session_rows(&conn, Some("terminal"), Some("attached"), None)
        .expect("list sessions");
    assert!(!rows[0].cloud_backed);
}

#[test]
fn push_replaces_remote_entry_for_reused_source_path() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let insert = |session_id: &str| {
        let records = vec![terminal_record(session_id, 1, session_id, "payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new("memory://same-file"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, 7),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    };
    insert("old-id");
    let backend = MemoryBackend::new();
    let key = [52_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("initial push");
    insert("new-id");
    let pushed = sync_push(&conn, &backend, &key, "device").expect("replacement push");
    assert_eq!(pushed.sessions_removed, 1);
    assert_eq!(pushed.sessions_written, 1);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert_eq!(catalog.sessions.len(), 1);
    assert_eq!(catalog.sessions[0].session_id, "new-id");
    assert!(
        sync_pull(&conn, &backend, &key)
            .expect("pull")
            .sessions_added
            == 0
    );
}

#[test]
fn capability_id_cannot_be_republished() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("published", 1, "published", "payload")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "published",
            source_path: Path::new("memory://published"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (1, 0, 7),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");
    let backend = MemoryBackend::new();
    let key = [63_u8; 32];
    let recipient = [64_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    create_capability(
        &backend,
        &key,
        &recipient_public_key(&recipient),
        CapabilityScope::Session("published".into()),
        "published-id",
        None,
    )
    .expect("first capability");
    assert!(create_capability(
        &backend,
        &key,
        &recipient_public_key(&recipient),
        CapabilityScope::Provider("terminal".into()),
        "published-id",
        None,
    )
    .is_err());
    let capability = read_capability(&backend, "published-id")
        .expect("read")
        .expect("published");
    assert_eq!(
        capability.scope,
        CapabilityScope::Session("published".into())
    );
}

#[test]
fn capability_update_republishes_the_same_id() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("republished", 1, "republished", "payload")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "republished",
            source_path: Path::new("memory://republished"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (1, 0, 7),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");
    let backend = MemoryBackend::new();
    let key = [74_u8; 32];
    let recipient_secret = [75_u8; 32];
    let recipient = recipient_public_key(&recipient_secret);
    sync_push(&conn, &backend, &key, "device").expect("push");
    let created = create_capability(
        &backend,
        &key,
        &recipient,
        CapabilityScope::Session("republished".into()),
        "cap-republished",
        None,
    )
    .expect("create capability");
    assert_eq!(created.revision, 1);
    let updated = update_capability(
        &backend,
        &key,
        &recipient,
        CapabilityScope::Provider("terminal".into()),
        "cap-republished",
        None,
        Some(created.created_at.as_str()),
    )
    .expect("update capability");
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.scope, CapabilityScope::Provider("terminal".into()));
    assert_eq!(updated.created_at, created.created_at);
    assert!(update_capability(
        &backend,
        &key,
        &recipient,
        CapabilityScope::Provider("terminal".into()),
        "cap-republished",
        None,
        Some("stale-incarnation"),
    )
    .is_err());
    let payload = unwrap_capability(&updated, &recipient_secret).expect("unwrap updated");
    assert_eq!(payload.sessions.len(), 1);
}

#[test]
fn capability_pin_preserves_chunks_until_revoke() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let insert = |text: &str| {
        let records = vec![terminal_record("pin-session", 1, "pin", text)];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "pin-session",
                source_path: Path::new("memory://pin-session"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, text.len() as u64),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    };
    insert("old pinned payload");
    let backend = MemoryBackend::new();
    let library_key = [71_u8; 32];
    let recipient = [72_u8; 32];
    sync_push(&conn, &backend, &library_key, "device").expect("push");
    create_capability(
        &backend,
        &library_key,
        &recipient_public_key(&recipient),
        CapabilityScope::Session("pin-session".into()),
        "cap-pin",
        None,
    )
    .expect("create capability");
    insert("new payload");
    sync_push(&conn, &backend, &library_key, "device").expect("second push");

    let pinned = garbage_collect(&backend, &library_key, Duration::ZERO, false).expect("pinned gc");
    assert_eq!(pinned.deleted, 0);
    assert!(verify_remote(&backend, &library_key).is_ok());

    revoke_capability(&backend, "cap-pin").expect("revoke");
    let released =
        garbage_collect(&backend, &library_key, Duration::ZERO, false).expect("released gc");
    assert!(released.orphaned > 0);
    assert!(released.deleted > 0);
    assert!(verify_remote(&backend, &library_key).is_ok());
}

#[test]
fn garbage_collect_refuses_while_capabilities_exist() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("shared-gc", 1, "shared", "payload")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "shared-gc",
            source_path: Path::new("memory://shared-gc"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (1, 0, 7),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");
    let backend = MemoryBackend::new();
    let key = [62_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    backend.put("caps/cap-1", b"encrypted").expect("capability");
    assert!(garbage_collect(&backend, &key, Duration::ZERO, true).is_err());
}

#[test]
fn local_backend_lists_objects_recursively() {
    let directory = tempfile::tempdir().expect("temp cloud");
    let backend = LocalDirBackend::new(directory.path().to_path_buf());
    backend
        .put("objects/scope/aa/one", b"one")
        .expect("put one");
    backend
        .put("objects/scope/bb/two", b"two")
        .expect("put two");
    backend
        .put("catalog.json.enc", b"catalog")
        .expect("put catalog");
    let mut objects = backend.list("objects/").expect("list");
    objects.sort_by(|left, right| left.key.cmp(&right.key));
    assert_eq!(
        objects
            .iter()
            .map(|object| object.key.as_str())
            .collect::<Vec<_>>(),
        vec!["objects/scope/aa/one", "objects/scope/bb/two"]
    );
    assert_eq!(objects.iter().map(|object| object.size).sum::<u64>(), 6);
    assert!(objects.iter().all(|object| object.modified.is_some()));
}

#[test]
fn sync_lock_excludes_push_and_gc() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let backend = MemoryBackend::new();
    let key = [56_u8; 32];
    let guard = acquire_cloud_lock(&backend).expect("lock");
    assert!(sync_push(&conn, &backend, &key, "device").is_err());
    assert!(garbage_collect(&backend, &key, Duration::ZERO, true).is_err());
    drop(guard);
    assert!(sync_push(&conn, &backend, &key, "device").is_ok());
}

#[test]
fn garbage_collect_removes_orphaned_chunks() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let insert = |text: &str| {
        let records = vec![terminal_record("gc-session", 1, "gc", text)];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: "gc-session",
                source_path: Path::new("memory://gc-session"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (1, 0, text.len() as u64),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    };
    insert("old payload");
    let backend = MemoryBackend::new();
    let key = [61_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("initial push");
    insert("new payload");
    sync_push(&conn, &backend, &key, "device").expect("replacement push");

    let dry_run = garbage_collect(&backend, &key, Duration::ZERO, true).expect("dry run");
    assert!(dry_run.orphaned > 0);
    assert_eq!(dry_run.deleted, dry_run.orphaned);
    assert_eq!(dry_run.retained, 0);
    let scanned = backend.list("objects/").expect("objects").len();
    assert_eq!(scanned, dry_run.scanned);

    let collected = garbage_collect(&backend, &key, Duration::ZERO, false).expect("collect");
    assert_eq!(collected.deleted, dry_run.deleted);
    assert!(collected.bytes_deleted > 0);
    assert_eq!(
        backend.list("objects/").expect("objects").len(),
        collected.scanned - collected.deleted
    );
    assert!(verify_remote(&backend, &key).is_ok());
}

#[test]
fn garbage_collect_preserves_studio_organization_sync_objects() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "gc-org", "org gc payload");
    let backend = MemoryBackend::new();
    let key = [105_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    let org_object = format!("replica/org/v1/{}.enc", "ac".repeat(32));
    backend
        .put(&org_object, b"encrypted organization sync")
        .expect("seed organization sync object");
    garbage_collect(&backend, &key, Duration::ZERO, false).expect("collect");
    assert!(
        backend.get(&org_object).expect("read org object").is_some(),
        "organization sync objects are outside the chunk collector and stay protected"
    );
}

#[test]
fn catalog_search_spans_multiple_sessions() {
    let mut catalog = Catalog::default();
    catalog.sessions.push(SessionEntry {
        provider: "terminal".into(),
        session_id: "one".into(),
        source_path: "memory://one".into(),
        cwd: None,
        workspace_key: String::new(),
        title: None,
        project: String::new(),
        starred: false,
        started_at: None,
        ended_at: None,
        content_hash: "a".repeat(64),
        usage_events: Vec::new(),
        record_count: 1,
        preview: "alpha marker".into(),
        chunks: Vec::new(),
        attachments: Vec::new(),
    });
    catalog.sessions.push(SessionEntry {
        provider: "terminal".into(),
        session_id: "two".into(),
        source_path: "memory://two".into(),
        cwd: None,
        workspace_key: String::new(),
        title: None,
        project: String::new(),
        starred: false,
        started_at: None,
        ended_at: None,
        content_hash: "b".repeat(64),
        usage_events: Vec::new(),
        record_count: 1,
        preview: "beta marker".into(),
        chunks: Vec::new(),
        attachments: Vec::new(),
    });
    let matches = cross_session_matches(&catalog, "marker");
    assert_eq!(matches.len(), 2);
}

#[test]
fn capability_scope_and_revocation() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    for (session_id, text) in [
        ("session-1", "scoped payload"),
        ("session-2", "other payload"),
    ] {
        let records = vec![terminal_record(session_id, 1, session_id, text)];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new(&format!("memory://{session_id}")),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }

    let backend = MemoryBackend::new();
    let library_key = [11_u8; 32];
    let recipient_secret = [12_u8; 32];
    let recipient_public = recipient_public_key(&recipient_secret);
    register_public_key(&backend, "alice", &recipient_public).expect("register");
    let fetched = load_public_key(&backend, "alice").expect("load public");
    assert_eq!(fetched, recipient_public);
    sync_push(&conn, &backend, &library_key, "owner").expect("push");

    let _capability = create_capability(
        &backend,
        &library_key,
        &fetched,
        CapabilityScope::Session("session-1".into()),
        "cap-1",
        None,
    )
    .expect("create capability");
    let stored = read_capability(&backend, "cap-1")
        .expect("read capability")
        .expect("capability exists");
    let payload = unwrap_capability(&stored, &recipient_secret).expect("unwrap");
    assert_eq!(payload.sessions.len(), 1);
    assert_eq!(payload.sessions[0].entry.session_id, "session-1");
    assert_eq!(
        payload.sessions[0].session_key,
        session_key(&library_key, "terminal", "session-1")
    );
    assert!(unwrap_capability(&stored, &[13_u8; 32]).is_err());

    let catalog = read_catalog(&backend, &library_key).expect("catalog");
    let out_of_scope = catalog
        .sessions
        .iter()
        .find(|entry| entry.session_id == "session-2")
        .expect("out of scope session");
    assert!(
        download_session(&backend, &payload.sessions[0].session_key, out_of_scope).is_err(),
        "scoped key must not decrypt another session"
    );

    revoke_capability(&backend, "cap-1").expect("revoke");
    assert!(read_capability(&backend, "cap-1")
        .expect("read revoked")
        .is_none());
}

#[test]
fn reclaim_cache_removes_sessions_outside_scope() {
    let mut conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    for (session_id, text) in [("keep", "keep payload"), ("drop", "drop payload")] {
        let records = vec![terminal_record(session_id, 1, session_id, text)];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new(&format!("memory://{session_id}")),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }
    let backend = MemoryBackend::new();
    let key = [5_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    let removed = reclaim_cache(
        &mut conn,
        &backend,
        &key,
        &CapabilityScope::Session("keep".into()),
    )
    .expect("reclaim");
    assert_eq!(removed, 1);
    assert!(
        store::load_records_by_key(&conn, "terminal", "keep", BlobMode::Full)
            .expect("load keep")
            .is_some()
    );
    assert!(
        store::load_records_by_key(&conn, "terminal", "drop", BlobMode::Full)
            .expect("load drop")
            .is_none()
    );
}

#[test]
fn chunks_and_object_keys_are_session_scoped() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    for session_id in ["first", "second"] {
        let records = vec![terminal_record("shared", 1, "shared", "shared payload")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new(&format!("memory://{session_id}")),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }
    let backend = MemoryBackend::new();
    let library_key = [21_u8; 32];
    sync_push(&conn, &backend, &library_key, "device").expect("push");
    let catalog = read_catalog(&backend, &library_key).expect("catalog");
    let first = &catalog.sessions[0];
    let second = &catalog.sessions[1];
    // Records are rebound to each session's canonical id, so two sessions
    // never share a payload chunk; object keys stay scoped regardless.
    assert_ne!(first.chunks[0].hash, second.chunks[0].hash);

    let first_key = session_key(&library_key, &first.provider, &first.session_id);
    let second_key = session_key(&library_key, &second.provider, &second.session_id);
    let first_object = chunk_key(
        &first.chunks[0].hash,
        &chunk_scope(&first_key, &first.session_id),
    )
    .expect("first object key");
    let second_object = chunk_key(
        &second.chunks[0].hash,
        &chunk_scope(&second_key, &second.session_id),
    )
    .expect("second object key");
    assert_ne!(first_object, second_object);
    assert!(download_session(&backend, &first_key, first).is_ok());
    assert!(download_session(&backend, &second_key, second).is_ok());
    assert!(download_session(&backend, &first_key, second).is_err());
}

#[test]
fn revocation_blocks_retained_payload_fetches() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let records = vec![terminal_record("target", 1, "target", "restricted payload")];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "terminal",
            session_id: "target",
            source_path: Path::new("memory://target"),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (0, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");
    let backend = MemoryBackend::new();
    let library_key = [31_u8; 32];
    let recipient = [32_u8; 32];
    register_public_key(&backend, "bob", &recipient_public_key(&recipient)).expect("register");
    sync_push(&conn, &backend, &library_key, "owner").expect("push");
    create_capability(
        &backend,
        &library_key,
        &recipient_public_key(&recipient),
        CapabilityScope::Session("target".into()),
        "cap-revoke",
        None,
    )
    .expect("create");
    let capability = read_capability(&backend, "cap-revoke")
        .expect("read")
        .expect("exists");
    let payload = unwrap_capability(&capability, &recipient).expect("unwrap");
    revoke_capability(&backend, "cap-revoke").expect("revoke");

    let empty = Connection::open_in_memory().expect("empty archive");
    init_schema(&empty).expect("schema");
    assert!(
        sync_pull_capability(&empty, &backend, "cap-revoke", &payload).is_err(),
        "revoked capability must stop retained-payload fetches"
    );
}

#[test]
fn ambiguous_session_scope_is_rejected() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    for provider in ["terminal", "codex"] {
        let records = vec![terminal_record("review", 1, "review", "same id")];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider,
                session_id: "review",
                source_path: Path::new("memory://review"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }
    let backend = MemoryBackend::new();
    let library_key = [41_u8; 32];
    let recipient = [42_u8; 32];
    register_public_key(&backend, "bob", &recipient_public_key(&recipient)).expect("register");
    sync_push(&conn, &backend, &library_key, "owner").expect("push");
    assert!(create_capability(
        &backend,
        &library_key,
        &recipient_public_key(&recipient),
        CapabilityScope::Session("review".into()),
        "cap-ambiguous",
        None,
    )
    .is_err());
}

#[test]
fn offload_keeps_cloud_copy_and_restore_rehydrates_one_session() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    for session_id in ["keep", "offload"] {
        let records = vec![terminal_record(
            session_id,
            1,
            session_id,
            "offload lifecycle payload",
        )];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id,
                source_path: Path::new(&format!("memory://{session_id}")),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }
    conn.execute(
        "INSERT INTO record_embeddings (record_id, record_ref, content_hash, vector)
             VALUES ((SELECT r.id FROM records r JOIN sessions_native s ON s.id = r.session_row
                      WHERE s.session_id = 'offload'), 'terminal/offload/1', 'hash', X'00')",
        [],
    )
    .expect("seed embedding");
    let backend = MemoryBackend::new();
    let library_key = [51_u8; 32];
    sync_push(&conn, &backend, &library_key, "device").expect("push");

    let offloaded =
        store::offload_session(&conn, "terminal", "offload").expect("offload local row");
    assert_eq!(offloaded.session_id, "offload");
    let repeated = store::offload_session(&conn, "terminal", "offload")
        .expect("repeated offload returns the tombstone");
    assert_eq!(repeated.offloaded_at, offloaded.offloaded_at);
    assert!(store::session_row_by_key(&conn, "terminal", "offload")
        .expect("read row")
        .is_none());
    assert!(store::is_offloaded(&conn, "terminal", "offload").expect("tombstone"));
    let embeddings: i64 = conn
        .query_row("SELECT COUNT(*) FROM record_embeddings", [], |row| {
            row.get(0)
        })
        .expect("count embeddings");
    assert_eq!(embeddings, 0, "offload removes derived vectors");

    let pulled = sync_pull(&conn, &backend, &library_key).expect("pull");
    assert_eq!(pulled.sessions_added, 0, "tombstone blocks automatic pull");
    assert!(store::session_row_by_key(&conn, "terminal", "offload")
        .expect("read row")
        .is_none());

    let restored = sync_pull_session(&conn, &backend, &library_key, "terminal", "offload")
        .expect("restore one session");
    assert_eq!(restored.sessions_added, 1);
    store::clear_offloaded(&conn, "terminal", "offload").expect("clear tombstone");
    assert!(store::session_row_by_key(&conn, "terminal", "offload")
        .expect("read row")
        .is_some());
    assert!(!store::is_offloaded(&conn, "terminal", "offload").expect("tombstone"));
}

fn seed_session_records(
    conn: &Connection,
    provider: &str,
    session_id: &str,
    records: &[WorkRecord],
) {
    store::upsert_session(
        conn,
        &SessionUpsert {
            provider,
            session_id,
            source_path: Path::new(&format!("memory://{session_id}")),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (0, 0, 1),
            fingerprint: 1,
            records,
            usage_events: &[],
        },
    )
    .expect("insert session");
}

fn seed_terminal_session(conn: &Connection, session_id: &str, payload: &str) {
    let records = vec![terminal_record(session_id, 1, session_id, payload)];
    seed_session_records(conn, "terminal", session_id, &records);
}

#[test]
fn verify_remote_session_rejects_missing_chunk() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "verified", "remote verification payload");
    let backend = MemoryBackend::new();
    let library_key = [52_u8; 32];
    sync_push(&conn, &backend, &library_key, "device").expect("push");
    verify_remote_session(&conn, &backend, &library_key, "terminal", "verified")
        .expect("uploaded copy verifies");

    let manifest = read_catalog(&backend, &library_key).expect("catalog");
    let entry = manifest
        .sessions
        .iter()
        .find(|entry| entry.session_id == "verified")
        .expect("session entry");
    let session_key = session_key(&library_key, &entry.provider, &entry.session_id);
    let scope_id = chunk_scope(&session_key, &entry.session_id);
    let object_key = chunk_key(&entry.chunks[0].hash, &scope_id).expect("chunk key");
    backend.delete(&object_key).expect("delete remote chunk");

    let error = verify_remote_session(&conn, &backend, &library_key, "terminal", "verified")
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing"), "{error}");
}

#[test]
fn verify_remote_session_rejects_local_changes() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "changed", "first payload");
    let backend = MemoryBackend::new();
    let library_key = [53_u8; 32];
    sync_push(&conn, &backend, &library_key, "device").expect("push");
    seed_terminal_session(&conn, "changed", "second payload");

    let error = verify_remote_session(&conn, &backend, &library_key, "terminal", "changed")
        .unwrap_err()
        .to_string();
    assert!(error.contains("local changes"), "{error}");
}

#[test]
fn hosted_bundle_round_trips_and_hides_plaintext() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "visible", "hosted unique marker alpha");
    seed_terminal_session(&conn, "hidden", "hosted out-of-scope marker beta");
    let service_secret = [56_u8; 32];
    let service_public = recipient_public_key(&service_secret);
    let selection = ShareSelection::from_scope(&conn, &CapabilityScope::Session("visible".into()))
        .expect("normalize scope");
    let bundle = prepare_hosted_share(&selection, &service_public, "cap-hosted", None, 1)
        .expect("prepare hosted bundle");
    let encoded = serde_json::to_vec(&bundle).expect("serialize bundle");
    let text = String::from_utf8_lossy(&encoded);
    assert!(!text.contains("hosted unique marker alpha"));
    assert!(!text.contains("hosted out-of-scope marker beta"));

    let sessions = open_hosted_share(&bundle, &service_secret).expect("open hosted bundle");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session_id, "visible");
    assert_eq!(sessions[0].records.len(), 1);
}

#[test]
fn hosted_bundle_carries_attachments_only_when_requested() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let session_id = crate::session::SessionId::new("with-image").expect("session id");
    let bytes = b"fake png bytes";
    let hash = crate::session::attachment_hash(bytes);
    let mut session = crate::session::Session::from_events(
        session_id.clone(),
        "claude",
        vec![
            crate::session::SessionEvent::Message {
                role: MessageRole::User,
                text: "look at this".into(),
                at: None,
            },
            crate::session::SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("screen.png".into()),
                at: Some("2026-01-01T00:00:00Z".into()),
                hash: hash.clone(),
                bytes: bytes.len() as u64,
            },
        ],
    );
    session.attachments.insert(hash, bytes.to_vec());
    crate::archive::session_store::ingest(
        &conn,
        &session,
        Some(&crate::session::NativeLink {
            session_id: session_id.clone(),
            provider: "claude".into(),
            native_id: "with-image".into(),
            path: None,
        }),
        crate::archive::SessionOrigin::Native,
    )
    .expect("seed image session");

    let scope = CapabilityScope::Session("with-image".into());
    let omitted = ShareSelection::from_scope_with(&conn, &scope, false)
        .expect("selection without attachments");
    assert!(omitted.sessions[0].attachments.is_empty());

    let selection =
        ShareSelection::from_scope_with(&conn, &scope, true).expect("selection with attachments");
    let service_secret = [57_u8; 32];
    let service_public = recipient_public_key(&service_secret);
    let bundle = prepare_hosted_share(&selection, &service_public, "cap-image", None, 1)
        .expect("prepare hosted bundle");
    let sessions = open_hosted_share(&bundle, &service_secret).expect("open hosted bundle");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].attachments.len(), 1);
    assert_eq!(sessions[0].attachments[0].media_type, "image/png");
    assert_eq!(
        sessions[0].attachments[0].name.as_deref(),
        Some("screen.png")
    );
    assert_eq!(sessions[0].attachments[0].data, bytes);
}

#[test]
#[ignore = "regenerates the cross-language hosted bundle fixture"]
fn write_hosted_attachment_fixture() {
    let Some(path) = std::env::var_os("SIVTR_HOSTED_FIXTURE") else {
        return;
    };
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let session_id = crate::session::SessionId::new("fixture-image").expect("session id");
    let bytes = b"fixture image bytes";
    let hash = crate::session::attachment_hash(bytes);
    let mut session = crate::session::Session::from_events(
        session_id.clone(),
        "claude",
        vec![
            crate::session::SessionEvent::Message {
                role: MessageRole::User,
                text: "fixture".into(),
                at: None,
            },
            crate::session::SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("fixture.png".into()),
                at: None,
                hash: hash.clone(),
                bytes: bytes.len() as u64,
            },
        ],
    );
    session.attachments.insert(hash, bytes.to_vec());
    crate::archive::session_store::ingest(
        &conn,
        &session,
        Some(&crate::session::NativeLink {
            session_id,
            provider: "claude".into(),
            native_id: "fixture-image".into(),
            path: None,
        }),
        crate::archive::SessionOrigin::Native,
    )
    .expect("seed fixture session");
    let scope = CapabilityScope::Session("fixture-image".into());
    let selection = ShareSelection::from_scope_with(&conn, &scope, true).expect("selection");
    let service_secret = [66_u8; 32];
    let bundle = prepare_hosted_share(
        &selection,
        &recipient_public_key(&service_secret),
        "cap-fixture",
        None,
        1,
    )
    .expect("prepare fixture bundle");
    std::fs::write(
        path,
        serde_json::to_vec(&bundle).expect("serialize fixture"),
    )
    .expect("write fixture");
}

#[test]
fn cloud_sync_carries_attachments_when_enabled() {
    let source = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&source).expect("archive schema");
    let session_id = crate::session::SessionId::new("cloud-image").expect("session id");
    let bytes = b"cloud image bytes";
    let hash = crate::session::attachment_hash(bytes);
    let mut session = crate::session::Session::from_events(
        session_id.clone(),
        "claude",
        vec![crate::session::SessionEvent::Attachment {
            media_type: "image/png".into(),
            name: Some("cloud.png".into()),
            at: None,
            hash: hash.clone(),
            bytes: bytes.len() as u64,
        }],
    );
    session.attachments.insert(hash, bytes.to_vec());
    crate::archive::session_store::ingest(
        &source,
        &session,
        Some(&crate::session::NativeLink {
            session_id,
            provider: "claude".into(),
            native_id: "cloud-image".into(),
            path: None,
        }),
        crate::archive::SessionOrigin::Native,
    )
    .expect("seed image session");

    let backend = MemoryBackend::new();
    let key = [58_u8; 32];
    sync_push_excluding_with(&source, &backend, &key, "device", &BTreeSet::new(), true)
        .expect("push with attachments");
    let catalog = read_catalog(&backend, &key).expect("catalog");
    let entry = catalog
        .sessions
        .iter()
        .find(|entry| entry.session_id == "cloud-image")
        .expect("cloud image entry");
    assert_eq!(entry.attachments.len(), 1);
    assert_eq!(entry.attachments[0].name.as_deref(), Some("cloud.png"));

    let target = Connection::open_in_memory().expect("target archive");
    init_schema(&target).expect("target schema");
    sync_pull(&target, &backend, &key).expect("pull");
    let row = crate::archive::store::session_row_by_key(&target, "claude", "cloud-image")
        .expect("session row")
        .expect("restored session");
    let attachments = crate::archive::session_log::load_session_attachments(&target, row.row_id)
        .expect("restored attachments");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].data, bytes);
    assert_eq!(attachments[0].name.as_deref(), Some("cloud.png"));
}

#[test]
fn scope_and_anchor_selections_produce_the_same_payload() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let alpha: Vec<WorkRecord> = (1..=3)
        .map(|index| {
            terminal_record(
                "alpha",
                index,
                &format!("alpha {index}"),
                &format!("alpha marker {index}"),
            )
        })
        .collect();
    let beta: Vec<WorkRecord> = (1..=2)
        .map(|index| {
            terminal_record(
                "beta",
                index,
                &format!("beta {index}"),
                &format!("beta marker {index}"),
            )
        })
        .collect();
    let outside = vec![terminal_record(
        "outside",
        1,
        "outside",
        "outside unselected marker",
    )];
    seed_session_records(&conn, "terminal", "alpha", &alpha);
    seed_session_records(&conn, "terminal", "beta", &beta);
    seed_session_records(&conn, "terminal", "outside", &outside);

    let scope_selection = ShareSelection::from_scope(
        &conn,
        &CapabilityScope::Selection(vec!["terminal/alpha".into(), "terminal/beta".into()]),
    )
    .expect("normalize multi-session scope");
    let anchors: Vec<WorkRef> = alpha
        .iter()
        .chain(&beta)
        .map(|record| record.work_ref.whole())
        .collect();
    let anchor_selection =
        ShareSelection::from_anchors(&conn, &anchors).expect("normalize anchors");

    let service_secret = [68_u8; 32];
    let service_public = recipient_public_key(&service_secret);
    let scope_bundle = prepare_hosted_share(
        &scope_selection,
        &service_public,
        "cap-scope-equivalence",
        None,
        1,
    )
    .expect("prepare scope bundle");
    let anchor_bundle = prepare_hosted_share(
        &anchor_selection,
        &service_public,
        "cap-anchor-equivalence",
        None,
        1,
    )
    .expect("prepare anchor bundle");

    let scope_view = open_hosted_share(&scope_bundle, &service_secret).expect("open scope bundle");
    let anchor_view =
        open_hosted_share(&anchor_bundle, &service_secret).expect("open anchor bundle");
    let snapshot = |sessions: &[SharedSessionView]| {
        sessions
            .iter()
            .map(|session| {
                (
                    session.session_id.clone(),
                    session.record_count,
                    session
                        .records
                        .iter()
                        .map(|record| (record.work_ref.index(), record.combined_text()))
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(snapshot(&scope_view), snapshot(&anchor_view));
    assert!(scope_view.iter().all(|session| {
        !session
            .records
            .iter()
            .any(|record| record.combined_text().contains("outside unselected marker"))
    }));
    assert_eq!(scope_view.len(), 2);
}

#[test]
fn hosted_selection_keeps_only_selected_records() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let alpha: Vec<WorkRecord> = (1..=3)
        .map(|index| {
            terminal_record(
                "alpha",
                index,
                &format!("alpha {index}"),
                &format!("alpha marker {index}"),
            )
        })
        .collect();
    let beta: Vec<WorkRecord> = (1..=3)
        .map(|index| {
            terminal_record(
                "beta",
                index,
                &format!("beta {index}"),
                &format!("beta marker {index}"),
            )
        })
        .collect();
    seed_session_records(&conn, "terminal", "alpha", &alpha);
    seed_session_records(&conn, "terminal", "beta", &beta);

    let service_secret = [64_u8; 32];
    let selection = ShareSelection::from_anchors(
        &conn,
        &[
            alpha[1].work_ref.whole(),
            beta[0].work_ref.whole(),
            beta[2].work_ref.whole(),
        ],
    )
    .expect("normalize anchors");
    let bundle = prepare_hosted_share(
        &selection,
        &recipient_public_key(&service_secret),
        "cap-selection",
        None,
        1,
    )
    .expect("prepare selection bundle");
    let encoded = serde_json::to_string(&bundle).expect("serialize bundle");
    for marker in ["alpha marker 1", "alpha marker 3", "beta marker 2"] {
        assert!(!encoded.contains(marker), "unselected {marker} leaked");
    }

    let sessions = open_hosted_share(&bundle, &service_secret).expect("open selection bundle");
    assert_eq!(sessions.len(), 2);
    let alpha_view = sessions
        .iter()
        .find(|session| session.session_id == "alpha")
        .expect("alpha session");
    assert_eq!(alpha_view.record_count, 1);
    assert_eq!(
        alpha_view
            .records
            .iter()
            .map(|record| record.work_ref.index())
            .collect::<Vec<_>>(),
        vec![2]
    );
    assert!(alpha_view.records[0]
        .combined_text()
        .contains("alpha marker 2"));

    let beta_view = sessions
        .iter()
        .find(|session| session.session_id == "beta")
        .expect("beta session");
    assert_eq!(beta_view.record_count, 2);
    assert_eq!(
        beta_view
            .records
            .iter()
            .map(|record| record.work_ref.index())
            .collect::<Vec<_>>(),
        vec![1, 3]
    );
    assert!(beta_view
        .records
        .iter()
        .all(|record| !record.combined_text().contains("beta marker 2")));
    assert!(beta_view
        .records
        .iter()
        .any(|record| record.combined_text().contains("beta marker 1")));
    assert!(beta_view
        .records
        .iter()
        .any(|record| record.combined_text().contains("beta marker 3")));
}

#[test]
fn hosted_selection_keeps_only_selected_parts() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let mut record = terminal_record("parted", 1, "parted", "first part marker");
    record.parts.push(message_part(
        2,
        MessageRole::Assistant,
        "second part marker",
    ));
    seed_session_records(&conn, "terminal", "parted", &[record.clone()]);

    let service_secret = [65_u8; 32];
    let selection = ShareSelection::from_anchors(&conn, &[record.work_ref.with_part(2)])
        .expect("normalize anchors");
    let bundle = prepare_hosted_share(
        &selection,
        &recipient_public_key(&service_secret),
        "cap-selection-parts",
        None,
        1,
    )
    .expect("prepare part selection bundle");
    let sessions = open_hosted_share(&bundle, &service_secret).expect("open part bundle");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].record_count, 1);
    assert_eq!(sessions[0].records.len(), 1);
    let parts = &sessions[0].records[0].parts;
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].seq, 2);
    assert!(parts[0].text().contains("second part marker"));
    assert!(!sessions[0].records[0]
        .combined_text()
        .contains("first part marker"));
}

#[test]
fn hosted_bundle_resolves_session_prefix_against_source_path() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let session_path = "C:/grok/sessions/01a24017-a063-7bd1-8222-b6ced89e8137";
    let records = vec![terminal_record(
        "01a24017",
        1,
        "short id session",
        "hosted path lookup payload",
    )];
    store::upsert_session(
        &conn,
        &SessionUpsert {
            provider: "grok",
            session_id: session_path,
            source_path: Path::new(session_path),
            cwd: None,
            workspace_key: "",
            title: None,
            stamp: (0, 0, 1),
            fingerprint: 1,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("insert session");

    let service_secret = [59_u8; 32];
    let selection = ShareSelection::from_scope(&conn, &CapabilityScope::Session("01a24017".into()))
        .expect("normalize scope");
    let bundle = prepare_hosted_share(
        &selection,
        &recipient_public_key(&service_secret),
        "cap-hosted-prefix",
        None,
        1,
    )
    .expect("prepare hosted bundle");
    let sessions = open_hosted_share(&bundle, &service_secret).expect("open hosted bundle");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session_id, session_path);
    assert_eq!(sessions[0].records.len(), 1);
}

#[test]
fn hosted_bundle_keeps_identical_chunks_per_session() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "first", "identical hosted payload");
    seed_terminal_session(&conn, "second", "identical hosted payload");
    let service_secret = [57_u8; 32];
    let selection =
        ShareSelection::from_scope(&conn, &CapabilityScope::All).expect("normalize scope");
    let bundle = prepare_hosted_share(
        &selection,
        &recipient_public_key(&service_secret),
        "cap-hosted-all",
        None,
        1,
    )
    .expect("prepare all bundle");
    let sessions = open_hosted_share(&bundle, &service_secret).expect("open all bundle");
    assert_eq!(sessions.len(), 2);
    assert!(sessions.iter().all(|session| session.records.len() == 1));
}

#[test]
fn hosted_bundle_keeps_identical_chunks_across_providers() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    for provider in ["alpha", "beta"] {
        let records = vec![terminal_record(
            "shared",
            1,
            "shared",
            "identical hosted payload",
        )];
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider,
                session_id: "shared",
                source_path: Path::new("memory://shared"),
                cwd: None,
                workspace_key: "",
                title: None,
                stamp: (0, 0, 1),
                fingerprint: 1,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }
    let service_secret = [58_u8; 32];
    let selection =
        ShareSelection::from_scope(&conn, &CapabilityScope::All).expect("normalize scope");
    let bundle = prepare_hosted_share(
        &selection,
        &recipient_public_key(&service_secret),
        "cap-hosted-providers",
        None,
        1,
    )
    .expect("prepare all bundle");
    let sessions = open_hosted_share(&bundle, &service_secret).expect("open all bundle");
    assert_eq!(sessions.len(), 2);
    assert!(sessions.iter().all(|session| session.records.len() == 1));
}

#[test]
fn rekey_reencrypts_catalog_and_chunks() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "rekeyed", "rekey payload");
    let backend = MemoryBackend::new();
    let old_key = [61_u8; 32];
    let new_key = [62_u8; 32];
    sync_push(&conn, &backend, &old_key, "device").expect("push");
    let outcome = rekey(&backend, &old_key, &new_key).expect("rekey");
    assert_eq!(outcome.report.sessions, 1);
    assert_eq!(outcome.report.generation, 2);
    assert!(read_catalog(&backend, &old_key).is_err());
    let catalog = read_catalog(&backend, &new_key).expect("new catalog");
    assert_eq!(catalog.sessions.len(), 1);

    let restored = Connection::open_in_memory().expect("restored archive");
    init_schema(&restored).expect("archive schema");
    let report = sync_pull(&restored, &backend, &new_key).expect("pull under new key");
    assert_eq!(report.sessions_added, 1);
    assert!(store::session_row_by_key(&restored, "terminal", "rekeyed")
        .expect("row")
        .is_some());
}

#[test]
fn catalog_view_and_pull_work_without_a_local_session() {
    let _guard = crate::test_env_lock();
    let source_home = tempfile::tempdir().expect("source home");
    let previous = std::env::var_os("SIVTR_HOME");
    std::env::set_var("SIVTR_HOME", source_home.path());
    let conn = crate::archive::open().expect("source archive");
    seed_terminal_session(&conn, "catalogued", "catalog payload");
    let backend = MemoryBackend::new();
    let key = [71_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    drop(conn);

    let target_home = tempfile::tempdir().expect("target home");
    std::env::set_var("SIVTR_HOME", target_home.path());
    let settings = CloudSettings {
        remote: "memory://".into(),
        key_file: target_home.path().join("cloud.key"),
        credential_profile: None,
        s3_region: None,
        s3_endpoint: None,
        include_attachments: true,
    };
    std::fs::write(&settings.key_file, key).expect("write library key");
    let sessions = catalog_sessions(&settings, &backend, Some("catalog"), 10).expect("catalog");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].state, "cloud");
    let report =
        crate::archive::ops::session_restore(&settings, &backend, "terminal", "catalogued")
            .expect("pull");
    assert_eq!(report.restored, 1);
    let sessions = catalog_sessions(&settings, &backend, None, 10).expect("catalog");
    assert_eq!(sessions[0].state, "local");

    match previous {
        Some(value) => std::env::set_var("SIVTR_HOME", value),
        None => std::env::remove_var("SIVTR_HOME"),
    }
}

#[test]
fn take_remote_session_overwrites_a_local_conflict() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "conflict", "remote payload");
    let backend = MemoryBackend::new();
    let key = [82_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    seed_terminal_session(&conn, "conflict", "local divergence");
    let report =
        take_remote_session(&conn, &backend, &key, "terminal", "conflict").expect("take remote");
    assert_eq!(report.sessions_added, 1);
    let records = store::load_records_by_key(
        &conn,
        "terminal",
        "conflict",
        crate::archive::store::BlobMode::Full,
    )
    .expect("records")
    .expect("session records");
    let text = records
        .iter()
        .map(|record| record.combined_text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("remote payload"));
    assert!(!text.contains("local divergence"));
}

#[test]
fn explicit_delete_tombstone_blocks_resurrection() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "deleted", "delete payload");
    let backend = MemoryBackend::new();
    let key = [84_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    assert!(delete_remote_session(&conn, &backend, &key, "terminal", "deleted").expect("delete"));
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert!(catalog.sessions.is_empty());
    assert_eq!(catalog.tombstones.len(), 1);

    seed_terminal_session(&conn, "deleted", "delete payload");
    let resurrect = sync_push(&conn, &backend, &key, "device").expect("push unchanged");
    assert_eq!(resurrect.sessions_written, 0);
    assert!(read_catalog(&backend, &key)
        .expect("catalog")
        .sessions
        .is_empty());

    seed_terminal_session(&conn, "deleted", "changed after delete");
    let changed = sync_push(&conn, &backend, &key, "device").expect("push changed");
    assert_eq!(changed.sessions_written, 1);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert_eq!(catalog.sessions.len(), 1);
    assert!(catalog.tombstones.is_empty());
}

#[test]
fn device_capability_restores_attachments() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let session_id = crate::session::SessionId::new("device-image").expect("session id");
    let bytes = b"device image bytes";
    let hash = crate::session::attachment_hash(bytes);
    let mut session = crate::session::Session::from_events(
        session_id.clone(),
        "claude",
        vec![
            crate::session::SessionEvent::Message {
                role: MessageRole::User,
                text: "look".into(),
                at: None,
            },
            crate::session::SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("device.png".into()),
                at: None,
                hash: hash.clone(),
                bytes: bytes.len() as u64,
            },
        ],
    );
    session.attachments.insert(hash, bytes.to_vec());
    crate::archive::session_store::ingest(
        &conn,
        &session,
        Some(&crate::session::NativeLink {
            session_id,
            provider: "claude".into(),
            native_id: "device-image".into(),
            path: None,
        }),
        crate::archive::SessionOrigin::Native,
    )
    .expect("seed image session");

    let scope = CapabilityScope::Session("device-image".into());
    let selection = ShareSelection::from_scope_with(&conn, &scope, true).expect("selection");
    let backend = MemoryBackend::new();
    let library_key = [74_u8; 32];
    let recipient_secret = [75_u8; 32];
    let recipient_public = recipient_public_key(&recipient_secret);
    create_scope_capability_from_selection(
        &backend,
        &library_key,
        &recipient_public,
        &selection,
        "cap-dev-image",
        None,
    )
    .expect("create device capability");
    let capability = read_capability(&backend, "cap-dev-image")
        .expect("read capability")
        .expect("capability exists");
    let payload = unwrap_capability(&capability, &recipient_secret).expect("unwrap");

    let target = Connection::open_in_memory().expect("target archive");
    init_schema(&target).expect("archive schema");
    sync_pull_capability(&target, &backend, "cap-dev-image", &payload).expect("attach");
    let row = store::session_row_by_key(&target, "claude", "device-image")
        .expect("session row")
        .expect("restored session");
    let attachments = crate::archive::session_log::load_session_attachments(&target, row.row_id)
        .expect("restored attachments");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].data, bytes);
}

#[test]
fn rekey_keeps_attachment_payloads_readable() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session_with_attachment(&conn, "rekey-image", b"rekey image bytes");
    let backend = MemoryBackend::new();
    let old_key = [76_u8; 32];
    let new_key = [77_u8; 32];
    sync_push_excluding_with(&conn, &backend, &old_key, "device", &BTreeSet::new(), true)
        .expect("push attachments");
    rekey(&backend, &old_key, &new_key).expect("rekey");
    verify_remote(&backend, &new_key).expect("verify new key");

    let target = Connection::open_in_memory().expect("target archive");
    init_schema(&target).expect("target schema");
    sync_pull(&target, &backend, &new_key).expect("pull rekeyed");
    let row = store::session_row_by_key(&target, "claude", "rekey-image")
        .expect("session row")
        .expect("restored session");
    let attachments = crate::archive::session_log::load_session_attachments(&target, row.row_id)
        .expect("restored attachments");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].data, b"rekey image bytes");
}

fn seed_terminal_session_with_attachment(conn: &Connection, session_id: &str, bytes: &[u8]) {
    let id = crate::session::SessionId::new(session_id).expect("session id");
    let hash = crate::session::attachment_hash(bytes);
    let mut session = crate::session::Session::from_events(
        id.clone(),
        "claude",
        vec![
            crate::session::SessionEvent::Message {
                role: MessageRole::User,
                text: "attachment".into(),
                at: None,
            },
            crate::session::SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("rekey.png".into()),
                at: None,
                hash: hash.clone(),
                bytes: bytes.len() as u64,
            },
        ],
    );
    session.attachments.insert(hash, bytes.to_vec());
    crate::archive::session_store::ingest(
        conn,
        &session,
        Some(&crate::session::NativeLink {
            session_id: id,
            provider: "claude".into(),
            native_id: session_id.into(),
            path: None,
        }),
        crate::archive::SessionOrigin::Native,
    )
    .expect("seed attachment session");
}

#[test]
fn selection_capability_attaches_only_selected_parts() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    let mut record = terminal_record("part-sel", 1, "part-sel", "first");
    record.parts.push(crate::test_fixtures::message_part(
        2,
        MessageRole::Assistant,
        "second",
    ));
    seed_session_records(&conn, "terminal", "part-sel", &[record]);
    let anchors = vec![crate::record::WorkRef::terminal("part-sel", 1)
        .with_part(2)
        .to_string()
        .parse()
        .expect("part ref")];
    let selection = ShareSelection::from_anchors(&conn, &anchors).expect("selection");
    let backend = MemoryBackend::new();
    let library_key = [72_u8; 32];
    let recipient_secret = [73_u8; 32];
    let recipient_public = recipient_public_key(&recipient_secret);
    create_selection_capability(
        &backend,
        &library_key,
        &recipient_public,
        &selection,
        "cap-dev-sel",
        None,
    )
    .expect("create selection capability");
    let capability = read_capability(&backend, "cap-dev-sel")
        .expect("read capability")
        .expect("capability exists");
    let payload = unwrap_capability(&capability, &recipient_secret).expect("unwrap");

    let target = Connection::open_in_memory().expect("target archive");
    init_schema(&target).expect("archive schema");
    let report = sync_pull_capability(&target, &backend, "cap-dev-sel", &payload).expect("attach");
    assert_eq!(report.sessions_added, 1);
    let records = store::load_records_by_key(
        &target,
        "terminal",
        "cap-dev-sel-1",
        crate::archive::store::BlobMode::Full,
    )
    .expect("load")
    .expect("synthetic session");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].parts.len(), 1);
    assert_eq!(records[0].parts[0].seq, 2);
}

fn drive_target(provider: &str, session_id: &str) -> drive_policy::Target {
    drive_policy::Target {
        canonical_id: crate::record::global_session_id_for(provider, session_id),
        provider: provider.to_string(),
        session_id: session_id.to_string(),
        local: true,
        offloaded: false,
    }
}

fn set_drive_policy(conn: &Connection, provider: &str, session_id: &str, fields: PolicyFields) {
    drive_policy::save(conn, &drive_target(provider, session_id), fields, 0)
        .expect("store drive policy");
}

#[test]
fn legacy_auto_push_obeys_drive_policy() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "push-plain", "plain payload");
    seed_terminal_session(&conn, "push-private", "private payload");
    seed_terminal_session(&conn, "push-manual", "manual payload");
    seed_terminal_session_with_attachment(&conn, "push-stripped", b"private attachment bytes");
    set_drive_policy(
        &conn,
        "terminal",
        "push-private",
        PolicyFields {
            sync: Some(drive_policy::SyncMode::LocalOnly),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &conn,
        "terminal",
        "push-manual",
        PolicyFields {
            auto_sync: Some(false),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &conn,
        "claude",
        "push-stripped",
        PolicyFields {
            attachments: Some(drive_policy::Attachments::Strip),
            ..PolicyFields::default()
        },
    );

    let backend = MemoryBackend::new();
    let key = [91_u8; 32];
    let report = sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), true)
        .expect("policy-aware automatic push");
    assert_eq!(report.sessions_written, 2);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert!(catalog
        .sessions
        .iter()
        .any(|entry| entry.session_id == "push-plain"));
    let stripped = catalog
        .sessions
        .iter()
        .find(|entry| entry.session_id == "push-stripped")
        .expect("stripped catalog entry");
    assert!(
        stripped.attachments.is_empty(),
        "a strip policy must keep attachment payloads local"
    );
    assert!(!catalog
        .sessions
        .iter()
        .any(|entry| entry.session_id == "push-private"));
    assert!(!catalog
        .sessions
        .iter()
        .any(|entry| entry.session_id == "push-manual"));
    let row = store::session_row_by_key(&conn, "claude", "push-stripped")
        .expect("row")
        .expect("stripped session");
    assert!(
        crate::archive::session_log::session_attachment_bytes(&conn, row.row_id)
            .expect("attachment bytes")
            > 0
    );
}

#[test]
fn legacy_auto_pull_obeys_drive_policy() {
    let source = Connection::open_in_memory().expect("source archive");
    init_schema(&source).expect("archive schema");
    for (session_id, text) in [
        ("pull-plain", "plain payload"),
        ("pull-private", "private payload"),
        ("pull-manual", "manual payload"),
    ] {
        seed_terminal_session(&source, session_id, text);
    }
    let backend = MemoryBackend::new();
    let key = [92_u8; 32];
    sync_push(&source, &backend, &key, "device").expect("seed push");

    let target = Connection::open_in_memory().expect("target archive");
    init_schema(&target).expect("archive schema");
    set_drive_policy(
        &target,
        "terminal",
        "pull-private",
        PolicyFields {
            sync: Some(drive_policy::SyncMode::LocalOnly),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &target,
        "terminal",
        "pull-manual",
        PolicyFields {
            auto_sync: Some(false),
            ..PolicyFields::default()
        },
    );
    let report = sync_pull(&target, &backend, &key).expect("policy-aware pull");
    assert_eq!(report.sessions_added, 1);
    assert!(store::session_row_by_key(&target, "terminal", "pull-plain")
        .expect("row")
        .is_some());
    assert!(
        store::session_row_by_key(&target, "terminal", "pull-private")
            .expect("row")
            .is_none()
    );
    assert!(
        store::session_row_by_key(&target, "terminal", "pull-manual")
            .expect("row")
            .is_none()
    );
}

#[test]
fn legacy_sync_status_does_not_report_policy_skips_as_missing() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "status-plain", "plain payload");
    seed_terminal_session(&conn, "status-private", "private payload");
    seed_terminal_session(&conn, "status-manual", "manual payload");
    set_drive_policy(
        &conn,
        "terminal",
        "status-private",
        PolicyFields {
            sync: Some(drive_policy::SyncMode::LocalOnly),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &conn,
        "terminal",
        "status-manual",
        PolicyFields {
            auto_sync: Some(false),
            ..PolicyFields::default()
        },
    );
    let backend = MemoryBackend::new();
    let key = [93_u8; 32];
    sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), true)
        .expect("policy-aware push");

    let status = sync_status_with(&conn, &backend, &key, true).expect("status");
    assert_eq!(status.local_sessions, 3);
    assert_eq!(status.remote_sessions, 1);
    assert!(
        status.missing.is_empty(),
        "policy-skipped sessions are not missing uploads: {:?}",
        status.missing
    );
}

#[test]
fn legacy_retention_obeys_pinned_and_evictable_policies() {
    let _guard = crate::test_env_lock();
    let home = tempfile::tempdir().expect("temporary home");
    let previous = std::env::var_os("SIVTR_HOME");
    std::env::set_var("SIVTR_HOME", home.path());
    let conn = crate::archive::open().expect("archive");
    for (session_id, text) in [
        ("ret-keep", "keep payload"),
        ("ret-pin", "pinned payload"),
        ("ret-evict", "evictable payload"),
    ] {
        seed_terminal_session(&conn, session_id, text);
    }
    conn.execute("UPDATE sessions SET ended_at = '2020-01-01T00:00:00Z'", [])
        .expect("age sessions");
    let backend = MemoryBackend::new();
    let key = [94_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    set_drive_policy(
        &conn,
        "terminal",
        "ret-keep",
        PolicyFields {
            placement: Some(drive_policy::Placement::Keep),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &conn,
        "terminal",
        "ret-pin",
        PolicyFields {
            placement: Some(drive_policy::Placement::Pinned),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &conn,
        "terminal",
        "ret-evict",
        PolicyFields {
            placement: Some(drive_policy::Placement::Evictable),
            ..PolicyFields::default()
        },
    );
    let settings = CloudSettings {
        remote: "memory://".into(),
        key_file: home.path().join("cloud.key"),
        credential_profile: None,
        s3_region: None,
        s3_endpoint: None,
        include_attachments: true,
    };
    std::fs::write(&settings.key_file, key).expect("write library key");
    drop(conn);

    let dry = offload_older_than_days(&settings, &backend, 1, false).expect("retention dry run");
    assert_eq!(dry.candidates, 1);
    assert_eq!(dry.offloaded, 0);
    let applied = offload_older_than_days(&settings, &backend, 1, true).expect("retention");
    assert_eq!(applied.candidates, 1);
    assert_eq!(applied.offloaded, 1);

    let conn = crate::archive::open().expect("reopen archive");
    assert!(store::session_row_by_key(&conn, "terminal", "ret-keep")
        .expect("row")
        .is_some());
    assert!(store::session_row_by_key(&conn, "terminal", "ret-pin")
        .expect("row")
        .is_some());
    assert!(store::session_row_by_key(&conn, "terminal", "ret-evict")
        .expect("row")
        .is_none());
    assert!(store::is_offloaded(&conn, "terminal", "ret-evict").expect("tombstone"));
    drop(conn);

    match previous {
        Some(value) => std::env::set_var("SIVTR_HOME", value),
        None => std::env::remove_var("SIVTR_HOME"),
    }
}

#[test]
fn rekey_rewrites_published_version_history() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "rekey-versioned", "version history payload");
    let backend = MemoryBackend::new();
    let old_key = [95_u8; 32];
    let new_key = [96_u8; 32];
    sync_push(&conn, &backend, &old_key, "device").expect("push");
    let catalog = read_catalog(&backend, &old_key).expect("catalog");
    let entry = catalog.sessions[0].clone();
    let canonical_id = crate::record::global_session_id_for(&entry.provider, &entry.session_id);
    publish_version(
        &backend,
        &old_key,
        "device",
        &canonical_id,
        catalog.generation,
        &entry,
    )
    .expect("publish version");

    let outcome = rekey(&backend, &old_key, &new_key).expect("rekey version history");
    assert_eq!(outcome.report.versions, 1);
    assert!(read_catalog(&backend, &old_key).is_err());
    assert_eq!(
        read_catalog(&backend, &new_key)
            .expect("new catalog")
            .sessions
            .len(),
        1
    );
    let loaded = load_version(&backend, &new_key, &canonical_id, &entry.content_hash)
        .expect("version decrypts under the new key");
    assert_eq!(loaded.manifest.entry.session_id, "rekey-versioned");
    assert!(load_version(&backend, &old_key, &canonical_id, &entry.content_hash).is_err());
    verify_remote(&backend, &new_key).expect("verify rekeyed library");
}

#[test]
fn rekey_refuses_corrupt_studio_replica() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "rekey-replica", "replica payload");
    let backend = MemoryBackend::new();
    let old_key = [97_u8; 32];
    let new_key = [98_u8; 32];
    sync_push(&conn, &backend, &old_key, "device").expect("push");
    backend
        .put(
            &format!("replica/v1/{}.enc", "ab".repeat(32)),
            b"encrypted replica",
        )
        .expect("seed replica");
    let error = rekey(&backend, &old_key, &new_key).expect_err("rekey must refuse");
    let message = format!("{error:#}");
    assert!(message.contains("replica object"), "{message}");
    assert!(
        read_catalog(&backend, &old_key).is_ok(),
        "the catalog must stay readable with the old key"
    );
}

#[test]
fn rekey_refuses_corrupt_studio_metadata_snapshot() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "rekey-snapshot", "snapshot payload");
    let backend = MemoryBackend::new();
    let old_key = [101_u8; 32];
    let new_key = [102_u8; 32];
    sync_push(&conn, &backend, &old_key, "device").expect("push");
    backend
        .put(
            &format!("replica/metadata/v1/{}.enc", "cd".repeat(32)),
            b"encrypted metadata snapshot",
        )
        .expect("seed metadata snapshot");
    let error = rekey(&backend, &old_key, &new_key)
        .expect_err("rekey must refuse when only metadata snapshots remain");
    let message = format!("{error:#}");
    assert!(message.contains("metadata snapshot"), "{message}");
    assert!(
        read_catalog(&backend, &old_key).is_ok(),
        "the catalog must stay readable with the old key"
    );
}

#[test]
fn rekey_refuses_corrupt_studio_organization_sync_object() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "rekey-org", "organization sync payload");
    let backend = MemoryBackend::new();
    let old_key = [103_u8; 32];
    let new_key = [104_u8; 32];
    sync_push(&conn, &backend, &old_key, "device").expect("push");
    backend
        .put(
            &format!("replica/org/v1/{}.enc", "ef".repeat(32)),
            b"encrypted organization sync",
        )
        .expect("seed organization sync object");
    let error = rekey(&backend, &old_key, &new_key)
        .expect_err("rekey must refuse when organization sync objects exist");
    let message = format!("{error:#}");
    assert!(message.contains("organization sync object"), "{message}");
    assert!(
        read_catalog(&backend, &old_key).is_ok(),
        "the catalog must stay readable with the old key"
    );
}

#[test]
fn pull_recomputes_hash_after_attachment_mode_switch() {
    let source = Connection::open_in_memory().expect("source archive");
    init_schema(&source).expect("source schema");
    seed_terminal_session_with_attachment(&source, "mode-switch", b"mode attachment bytes");
    let backend = MemoryBackend::new();
    let key = [100_u8; 32];
    sync_push_excluding_with(&source, &backend, &key, "source", &BTreeSet::new(), true)
        .expect("include push");

    let target = Connection::open_in_memory().expect("target archive");
    init_schema(&target).expect("target schema");
    seed_terminal_session_with_attachment(&target, "mode-switch", b"mode attachment bytes");
    let first = sync_pull(&target, &backend, &key).expect("include pull");
    assert!(first.conflicts.is_empty());
    assert_eq!(first.sessions_unchanged, 1);

    sync_push_excluding_with(&source, &backend, &key, "source", &BTreeSet::new(), false)
        .expect("strip push");
    let catalog = read_catalog(&backend, &key).expect("catalog");
    let entry = catalog
        .sessions
        .iter()
        .find(|entry| entry.session_id == "mode-switch")
        .expect("entry");
    assert!(entry.attachments.is_empty(), "remote copy must be stripped");

    let second = sync_pull(&target, &backend, &key).expect("strip pull");
    assert!(
        second.conflicts.is_empty(),
        "strip-mode pull must not reuse the include-mode cache: {:?}",
        second.conflicts
    );
    assert_eq!(second.sessions_unchanged, 1);
}

#[test]
fn reclaim_keeps_local_changes_and_local_attachments() {
    let mut conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "reclaim-keep", "keep payload");
    seed_terminal_session(&conn, "reclaim-drop", "uploaded payload");
    seed_terminal_session(&conn, "reclaim-policy", "policy keep payload");
    seed_terminal_session_with_attachment(&conn, "reclaim-image", b"local attachment bytes");
    set_drive_policy(
        &conn,
        "terminal",
        "reclaim-policy",
        PolicyFields {
            placement: Some(drive_policy::Placement::Keep),
            ..PolicyFields::default()
        },
    );
    let backend = MemoryBackend::new();
    let key = [99_u8; 32];
    // A text-only upload leaves the attachment payload local-only.
    sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), false)
        .expect("text-only push");
    seed_terminal_session(&conn, "reclaim-drop", "unuploaded local change");

    let removed = reclaim_cache(
        &mut conn,
        &backend,
        &key,
        &CapabilityScope::Session("reclaim-keep".into()),
    )
    .expect("reclaim");
    assert_eq!(
        removed, 0,
        "changed, policy-kept, and attachment-only rows must survive"
    );
    assert!(
        store::load_records_by_key(&conn, "terminal", "reclaim-policy", BlobMode::Full)
            .expect("load policy-kept session")
            .is_some(),
        "placement keep must protect the local row from cache reclaim"
    );
    let records = store::load_records_by_key(
        &conn,
        "terminal",
        "reclaim-drop",
        crate::archive::store::BlobMode::Full,
    )
    .expect("records")
    .expect("local changes kept");
    let text = records
        .iter()
        .map(|record| record.combined_text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("unuploaded local change"));
}

#[test]
fn reclaim_skips_retention_forever_and_unverified_attachments() {
    let mut conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "reclaim-plain", "plain payload");
    seed_terminal_session(&conn, "reclaim-forever", "forever payload");
    seed_terminal_session_with_attachment(&conn, "reclaim-zero", b"");
    seed_terminal_session(&conn, "reclaim-dangling", "dangling payload");
    let dangling_row: i64 = conn
        .query_row(
            "SELECT id FROM sessions_native WHERE provider = 'terminal' AND session_id = 'reclaim-dangling'",
            [],
            |row| row.get(0),
        )
        .expect("dangling row");
    conn.execute(
        "INSERT INTO session_attachments (session_row, hash, seq, name, at)
         VALUES (?1, 'missingblobhash', 1, 'missing.png', NULL)",
        [dangling_row],
    )
    .expect("insert dangling attachment reference");
    set_drive_policy(
        &conn,
        "terminal",
        "reclaim-forever",
        PolicyFields {
            placement: Some(drive_policy::Placement::Evictable),
            retention: Some(drive_policy::Retention::Forever),
            ..PolicyFields::default()
        },
    );
    let backend = MemoryBackend::new();
    let key = [103_u8; 32];
    sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), false)
        .expect("text-only push");

    let removed = reclaim_cache(
        &mut conn,
        &backend,
        &key,
        &CapabilityScope::Session("other".into()),
    )
    .expect("reclaim");
    assert_eq!(
        removed, 1,
        "only the verified plain text session is reclaimed"
    );
    assert!(
        store::session_row_by_key(&conn, "terminal", "reclaim-plain")
            .expect("row")
            .is_none()
    );
    for (provider, session) in [
        ("terminal", "reclaim-forever"),
        ("claude", "reclaim-zero"),
        ("terminal", "reclaim-dangling"),
    ] {
        assert!(
            store::session_row_by_key(&conn, provider, session)
                .expect("row")
                .is_some(),
            "{provider}/{session} must stay local"
        );
    }
    let zero_row: i64 = conn
        .query_row(
            "SELECT id FROM sessions_native WHERE provider = 'claude' AND session_id = 'reclaim-zero'",
            [],
            |row| row.get(0),
        )
        .expect("zero row");
    assert!(
        crate::archive::session_log::session_has_attachments(&conn, zero_row)
            .expect("attachment presence")
    );
    assert!(
        crate::archive::session_log::session_attachments_complete(&conn, zero_row)
            .expect("attachment completeness")
    );
    assert!(
        !crate::archive::session_log::session_attachments_complete(&conn, dangling_row)
            .expect("attachment completeness")
    );
}

#[test]
fn retention_prune_with_cloud_push_skips_unsynced_and_unverified_sessions() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "prune-backed", "backed payload");
    seed_terminal_session(&conn, "prune-manual", "manual payload");
    seed_terminal_session(&conn, "prune-tomb", "tomb payload");
    let backend = MemoryBackend::new();
    let key = [104_u8; 32];
    sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), false)
        .expect("initial push");
    assert!(
        crate::cloud::delete_remote_session(&conn, &backend, &key, "terminal", "prune-tomb")
            .expect("delete remote tomb")
    );
    seed_terminal_session(&conn, "prune-tomb", "tomb payload");
    set_drive_policy(
        &conn,
        "terminal",
        "prune-manual",
        PolicyFields {
            auto_sync: Some(false),
            ..PolicyFields::default()
        },
    );
    seed_terminal_session(&conn, "prune-manual", "manual local change");
    seed_terminal_session_with_attachment(&conn, "prune-stripped", b"attachment payload");
    set_drive_policy(
        &conn,
        "claude",
        "prune-stripped",
        PolicyFields {
            attachments: Some(drive_policy::Attachments::Strip),
            ..PolicyFields::default()
        },
    );
    seed_terminal_session(&conn, "prune-unsynced", "never uploaded payload");
    set_drive_policy(
        &conn,
        "terminal",
        "prune-unsynced",
        PolicyFields {
            auto_sync: Some(false),
            ..PolicyFields::default()
        },
    );
    sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), false)
        .expect("policy-aware automatic push");

    let row = |provider: &str, session: &str| {
        store::session_row_by_key(&conn, provider, session)
            .expect("read row")
            .expect("session row")
    };
    assert!(row("terminal", "prune-backed").cloud_backed);
    assert!(!row("terminal", "prune-manual").cloud_backed);
    assert!(!row("terminal", "prune-tomb").cloud_backed);
    assert!(!row("terminal", "prune-unsynced").cloud_backed);
    assert!(!row("claude", "prune-stripped").cloud_backed);

    conn.execute("UPDATE sessions SET ended_at = '2020-01-01T00:00:00Z'", [])
        .expect("age sessions");
    let report =
        crate::archive::ops::session_prune_with_conn_with_cloud_copy(&conn, 1, true, false, true)
            .expect("guarded prune");
    assert_eq!(report.removed, 1, "{report:?}");
    assert_eq!(report.candidates, 1, "{report:?}");
    assert!(report.skipped_unsynced >= 3, "{report:?}");
    assert!(store::session_row_by_key(&conn, "terminal", "prune-backed")
        .expect("row")
        .is_none());
    for (provider, session) in [
        ("terminal", "prune-manual"),
        ("terminal", "prune-tomb"),
        ("terminal", "prune-unsynced"),
        ("claude", "prune-stripped"),
    ] {
        assert!(
            store::session_row_by_key(&conn, provider, session)
                .expect("row")
                .is_some(),
            "{provider}/{session} must survive automatic retention"
        );
    }

    // Pure-local voluntary cleanup still removes unbacked local rows, while
    // policy-protected attachments and forever rows stay.
    let local =
        crate::archive::ops::session_prune_with_conn_with_cloud_copy(&conn, 1, true, false, false)
            .expect("local prune");
    assert_eq!(local.removed, 3, "{local:?}");
    assert!(store::session_row_by_key(&conn, "claude", "prune-stripped")
        .expect("row")
        .is_some());
}

#[test]
fn service_sync_now_pushes_auto_sync_off_but_not_local_only() {
    let mut conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "now-plain", "plain payload");
    seed_terminal_session(&conn, "now-private", "private payload");
    seed_terminal_session(&conn, "now-manual", "manual payload");
    set_drive_policy(
        &conn,
        "terminal",
        "now-private",
        PolicyFields {
            sync: Some(drive_policy::SyncMode::LocalOnly),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &conn,
        "terminal",
        "now-manual",
        PolicyFields {
            auto_sync: Some(false),
            ..PolicyFields::default()
        },
    );
    let backend = MemoryBackend::new();
    let key = [100_u8; 32];

    let report = sync_now(
        &mut conn,
        &backend,
        &key,
        "device",
        &BTreeSet::new(),
        true,
        false,
    )
    .expect("manual sync");
    assert_eq!(report.pushed.sessions_written, 2);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert!(catalog
        .sessions
        .iter()
        .any(|entry| entry.session_id == "now-plain"));
    assert!(catalog
        .sessions
        .iter()
        .any(|entry| entry.session_id == "now-manual"));
    assert!(!catalog
        .sessions
        .iter()
        .any(|entry| entry.session_id == "now-private"));
}

#[test]
fn legacy_verify_refuses_explicit_restrictions() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "verify-pin", "pinned payload");
    seed_terminal_session_with_attachment(&conn, "verify-strip", b"attachment payload");
    let backend = MemoryBackend::new();
    let key = [101_u8; 32];
    sync_push(&conn, &backend, &key, "device").expect("push");
    set_drive_policy(
        &conn,
        "terminal",
        "verify-pin",
        PolicyFields {
            placement: Some(drive_policy::Placement::Pinned),
            ..PolicyFields::default()
        },
    );
    set_drive_policy(
        &conn,
        "claude",
        "verify-strip",
        PolicyFields {
            attachments: Some(drive_policy::Attachments::Strip),
            ..PolicyFields::default()
        },
    );

    let pinned = verify_remote_session(&conn, &backend, &key, "terminal", "verify-pin")
        .expect_err("pinned policy must block offload verification");
    assert!(
        format!("{pinned:#}").contains("offline-pinned"),
        "{pinned:#}"
    );
    let stripped = verify_remote_session(&conn, &backend, &key, "claude", "verify-strip")
        .expect_err("strip policy must block offload verification");
    assert!(
        format!("{stripped:#}").contains("strips attachments"),
        "{stripped:#}"
    );
}

#[test]
fn automatic_push_never_uploads_a_studio_fork() {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    seed_terminal_session(&conn, "fork-source", "parent payload");
    let captured = crate::studio::execute(
        &conn,
        serde_json::json!({"op": "capture", "source": "terminal/fork-source"}),
    )
    .expect("capture revision");
    let revision = captured["revision"].as_str().expect("revision");
    let fork = crate::studio::execute(
        &conn,
        serde_json::json!({"op": "fork", "revision": revision}),
    )
    .expect("fork branch");
    let child = fork["session_id"].as_str().expect("child id");

    let backend = MemoryBackend::new();
    let key = [63_u8; 32];
    let report = sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), false)
        .expect("automatic push");
    assert_eq!(report.sessions_written, 1, "only the parent uploads");
    let catalog = read_catalog(&backend, &key).expect("catalog");
    assert!(
        !catalog
            .sessions
            .iter()
            .any(|entry| entry.session_id == child),
        "a Studio fork stays local-only by default"
    );
}

#[test]
fn push_skips_local_only_and_auto_sync_off_sessions() {
    use crate::studio::drive::policy::{self as drive_policy, PolicyFields, SyncMode, Target};

    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    for (id, text) in [
        ("private", "never leaves"),
        ("paused", "sync disabled"),
        ("public", "travels"),
    ] {
        let records = vec![terminal_record(id, 1, id, text)];
        let source_path = format!("memory://push-policy/{id}");
        store::upsert_session(
            &conn,
            &SessionUpsert {
                provider: "terminal",
                session_id: id,
                source_path: Path::new(&source_path),
                cwd: None,
                workspace_key: "",
                title: Some(id),
                stamp: (0, 0, 0),
                fingerprint: 0,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("insert session");
    }
    let target = |id: &str| Target {
        canonical_id: crate::record::global_session_id_for("terminal", id),
        provider: "terminal".to_string(),
        session_id: id.to_string(),
        local: true,
        offloaded: false,
    };
    drive_policy::save(
        &conn,
        &target("private"),
        PolicyFields {
            sync: Some(SyncMode::LocalOnly),
            ..PolicyFields::default()
        },
        0,
    )
    .expect("reserve local-only");
    drive_policy::save(
        &conn,
        &target("paused"),
        PolicyFields {
            auto_sync: Some(false),
            ..PolicyFields::default()
        },
        0,
    )
    .expect("disable auto sync");

    let backend = MemoryBackend::new();
    let key = [61_u8; 32];
    let pushed = sync_push_excluding_with(&conn, &backend, &key, "device", &BTreeSet::new(), false)
        .expect("push");
    assert_eq!(pushed.sessions_written, 1);
    assert_eq!(pushed.sessions_total, 1);
    let catalog = read_catalog(&backend, &key).expect("catalog");
    let ids: Vec<&str> = catalog
        .sessions
        .iter()
        .map(|entry| entry.session_id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec!["public"],
        "local-only and auto-sync-off stay local"
    );
}
