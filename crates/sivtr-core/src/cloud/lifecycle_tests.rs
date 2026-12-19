//! Lifecycle tests: previewable version cleanup, orphan reclamation, and
//! staged library key rotation. Every test uses a temporary directory file
//! backend and in-memory archives; no real S3, credentials, daemon, or user
//! profile is touched.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{anyhow, Result};
use rusqlite::Connection;
use serde_json::json;

use super::*;
use crate::archive::schema::init_schema;
use crate::archive::store::SessionUpsert;
use crate::record::global_session_id_for;
use crate::record::model::MessageRole;
use crate::studio::drive::policy::{
    self as drive_policy, Attachments, Placement, PolicyFields, Retention,
};
use crate::studio::drive::{execute_with_env as drive_execute, DriveEnv};
use crate::studio::replica::{self, ReplicaEnv};
use crate::test_fixtures::terminal_record;

fn in_memory() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    init_schema(&conn).expect("archive schema");
    conn
}

fn seed_terminal(conn: &Connection, session_id: &str, text: &str) {
    let records = vec![terminal_record(session_id, 1, session_id, text)];
    store::upsert_session(
        conn,
        &SessionUpsert {
            provider: "terminal",
            session_id,
            source_path: Path::new(&format!("memory://{session_id}")),
            cwd: None,
            workspace_key: "",
            title: Some(session_id),
            stamp: (0, 0, 1),
            fingerprint: 1,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("seed terminal session");
}

fn seed_attachment_session(conn: &Connection, session_id: &str, text: &str, bytes: &[u8]) {
    let id = crate::session::SessionId::new(session_id).expect("session id");
    let hash = crate::session::attachment_hash(bytes);
    let mut session = crate::session::Session::from_events(
        id.clone(),
        "claude",
        vec![
            crate::session::SessionEvent::Message {
                role: MessageRole::User,
                text: text.into(),
                at: None,
            },
            crate::session::SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("shot.png".into()),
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

fn seed_native_text(conn: &Connection, session_id: &str, provider: &str, text: &str) {
    let id = crate::session::SessionId::new(session_id).expect("session id");
    let mut session = crate::session::Session::from_events(
        id.clone(),
        provider,
        vec![crate::session::SessionEvent::Message {
            role: MessageRole::User,
            text: text.into(),
            at: None,
        }],
    );
    session.source_path = Some(format!("memory://{provider}/{session_id}"));
    crate::archive::session_store::ingest(
        conn,
        &session,
        Some(&crate::session::NativeLink {
            session_id: id,
            provider: provider.into(),
            native_id: session_id.into(),
            path: None,
        }),
        crate::archive::SessionOrigin::Native,
    )
    .expect("seed native event session");
}

fn push_and_publish(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    provider: &str,
    session_id: &str,
) -> (String, String) {
    sync_push_excluding_with(conn, backend, key, "test-device", &BTreeSet::new(), true)
        .expect("push");
    let catalog = read_catalog(backend, key).expect("catalog");
    let entry = catalog
        .sessions
        .iter()
        .find(|entry| entry.provider == provider && entry.session_id == session_id)
        .expect("catalog entry")
        .clone();
    let canonical_id = global_session_id_for(&entry.provider, &entry.session_id);
    publish_version(
        backend,
        key,
        "test-device",
        &canonical_id,
        catalog.generation,
        &entry,
    )
    .expect("publish version");
    (canonical_id, entry.content_hash)
}

fn set_policy(conn: &Connection, provider: &str, session_id: &str, fields: PolicyFields) {
    let canonical_id = global_session_id_for(provider, session_id);
    let target = drive_policy::Target {
        canonical_id,
        provider: provider.to_string(),
        session_id: session_id.to_string(),
        local: true,
        offloaded: false,
    };
    drive_policy::save(conn, &target, fields, 0).expect("save policy");
}

fn object_map(backend: &dyn CloudBackend) -> BTreeMap<String, Vec<u8>> {
    let mut map = BTreeMap::new();
    for object in backend.list("").expect("list objects") {
        let bytes = backend
            .get(&object.key)
            .expect("read object")
            .expect("object exists");
        map.insert(object.key, bytes);
    }
    map
}

fn keys_with_prefix(backend: &dyn CloudBackend, prefix: &str) -> BTreeSet<String> {
    backend
        .list(prefix)
        .expect("list prefix")
        .into_iter()
        .map(|object| object.key)
        .collect()
}

fn cleanup_options(canonical_id: &str, versions: &[&str]) -> VersionCleanupOptions {
    VersionCleanupOptions {
        session: Some(canonical_id.to_string()),
        selectors: versions
            .iter()
            .map(|hash| VersionSelector {
                canonical_id: canonical_id.to_string(),
                content_hash: (*hash).to_string(),
            })
            .collect(),
        grace: Duration::ZERO,
        reclaim_orphans: true,
    }
}

struct StudioObjects {
    replicas: BTreeSet<String>,
    snapshots: BTreeSet<String>,
    org: BTreeSet<String>,
}

fn replica_env<'a>(
    backend: &'a dyn CloudBackend,
    key: &[u8; 32],
    include_attachments: bool,
) -> ReplicaEnv<'a> {
    ReplicaEnv {
        backend,
        key: *key,
        device_id: "test-device".to_string(),
        remote: "file://fixture".to_string(),
        include_attachments,
    }
}

/// Seed one frozen replica, one metadata snapshot, and one organization sync
/// document into the temporary remote backend.
fn seed_studio_objects(
    conn: &Connection,
    backend: &dyn CloudBackend,
    key: &[u8; 32],
) -> StudioObjects {
    seed_native_text(conn, "studio-source", "claude", "frozen studio payload");
    let captured = crate::studio::execute(
        conn,
        json!({"op":"capture","source":"claude/studio-source"}),
    )
    .expect("capture revision");
    let revision = captured["revision"]
        .as_str()
        .expect("revision hash")
        .to_string();
    crate::studio::execute(conn, json!({"op":"show","revision":revision,"name":"work"}))
        .expect("name view");
    let env = replica_env(backend, key, true);
    replica::execute_with_env(
        conn,
        &env,
        json!({"op":"replica_snapshot","revision":revision,"confirm":true}),
    )
    .expect("publish metadata snapshot");
    replica::execute_with_env(
        conn,
        &env,
        json!({"op":"replica_org_enable","enabled":true,"confirm":true}),
    )
    .expect("enable org sync");
    let pushed =
        replica::execute_with_env(conn, &env, json!({"op":"replica_org_push","confirm":true}))
            .expect("push org metadata");
    assert_eq!(pushed["objects"]["written"].as_u64(), Some(1), "{pushed}");
    let _ = revision;
    StudioObjects {
        replicas: keys_with_prefix(backend, crate::studio::replica::PREFIX),
        snapshots: keys_with_prefix(backend, crate::studio::replica::SNAPSHOT_PREFIX),
        org: keys_with_prefix(backend, crate::studio::replica::ORG_PREFIX),
    }
}

fn version_attachment_chunk_keys(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    canonical_id: &str,
    content_hash: &str,
) -> Vec<String> {
    let loaded = load_version(backend, key, canonical_id, content_hash).expect("load version");
    super::versions::entry_attachment_object_keys(key, &loaded.manifest.entry)
        .expect("attachment chunk keys")
}

fn version_all_chunk_keys(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    canonical_id: &str,
    content_hash: &str,
) -> Vec<String> {
    let loaded = load_version(backend, key, canonical_id, content_hash).expect("load version");
    super::versions::entry_object_keys(key, &loaded.manifest.entry).expect("chunk keys")
}

#[test]
fn version_cleanup_previews_without_writing_and_reclaims_only_unprotected_history() {
    let directory = tempfile::tempdir().expect("temporary backend");
    let backend = LocalDirBackend::new(directory.path().to_path_buf());
    let conn = in_memory();
    let key = [31_u8; 32];

    // A session with two attachment-bearing versions: the old version is
    // unprotected, while the current version and its attachment stay live.
    seed_attachment_session(&conn, "prunable", "prunable one", b"alpha attachment bytes");
    let (prunable, prunable_old) = push_and_publish(&conn, &backend, &key, "claude", "prunable");
    let old_attachment_keys =
        version_attachment_chunk_keys(&backend, &key, &prunable, &prunable_old);
    let old_all_keys = version_all_chunk_keys(&backend, &key, &prunable, &prunable_old);
    seed_attachment_session(&conn, "prunable", "prunable two", b"beta attachment bytes");
    let (_, prunable_current) = push_and_publish(&conn, &backend, &key, "claude", "prunable");
    assert_ne!(prunable_old, prunable_current);
    let current_attachment_keys =
        version_attachment_chunk_keys(&backend, &key, &prunable, &prunable_current);

    // Shared reference: the capability pins the old version's chunks.
    seed_terminal(&conn, "shared-session", "shared one");
    let (shared, shared_old) =
        push_and_publish(&conn, &backend, &key, "terminal", "shared-session");
    let recipient_secret = [77_u8; 32];
    create_capability(
        &backend,
        &key,
        &recipient_public_key(&recipient_secret),
        CapabilityScope::Session("shared-session".into()),
        "cap-share",
        None,
    )
    .expect("create shared capability");
    seed_terminal(&conn, "shared-session", "shared two");
    let (_, shared_current) = push_and_publish(&conn, &backend, &key, "terminal", "shared-session");
    assert_ne!(shared_old, shared_current);

    // Pinned placement and forever retention protect every version.
    seed_terminal(&conn, "pinned-session", "pinned one");
    let (pinned, pinned_old) =
        push_and_publish(&conn, &backend, &key, "terminal", "pinned-session");
    set_policy(
        &conn,
        "terminal",
        "pinned-session",
        PolicyFields {
            placement: Some(Placement::Pinned),
            ..PolicyFields::default()
        },
    );
    seed_terminal(&conn, "pinned-session", "pinned two");
    let (_, _pinned_current) =
        push_and_publish(&conn, &backend, &key, "terminal", "pinned-session");

    seed_terminal(&conn, "forever-session", "forever one");
    let (forever, forever_old) =
        push_and_publish(&conn, &backend, &key, "terminal", "forever-session");
    set_policy(
        &conn,
        "terminal",
        "forever-session",
        PolicyFields {
            retention: Some(Retention::Forever),
            ..PolicyFields::default()
        },
    );
    seed_terminal(&conn, "forever-session", "forever two");
    let _ = push_and_publish(&conn, &backend, &key, "terminal", "forever-session");

    // Unsynced local data protects the session's history.
    seed_terminal(&conn, "unsynced-session", "unsynced one");
    let (unsynced, unsynced_old) =
        push_and_publish(&conn, &backend, &key, "terminal", "unsynced-session");
    seed_terminal(&conn, "unsynced-session", "unsynced two");
    let _ = push_and_publish(&conn, &backend, &key, "terminal", "unsynced-session");

    // Deletion marker: the tombstone stays intact while its old version can
    // still be pruned after the session leaves the catalog.
    seed_terminal(&conn, "tombstoned", "tombstone one");
    let (tombstoned, tombstone_version) =
        push_and_publish(&conn, &backend, &key, "terminal", "tombstoned");
    assert!(
        delete_remote_session(&conn, &backend, &key, "terminal", "tombstoned")
            .expect("delete remote session")
    );

    // Frozen replica, metadata snapshot, and organization sync objects are
    // protected namespaces counted in the preview.
    let studio_conn = in_memory();
    let studio = seed_studio_objects(&studio_conn, &backend, &key);
    assert!(!studio.replicas.is_empty());
    assert!(!studio.snapshots.is_empty());
    assert!(!studio.org.is_empty());
    let studio_keys: BTreeMap<String, Vec<u8>> = object_map(&backend)
        .into_iter()
        .filter(|(key, _)| key.starts_with("replica/"))
        .collect();

    let before_preview = object_map(&backend);
    let first_preview = preview_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_old]),
    )
    .expect("preview cleanup");
    assert_eq!(
        before_preview,
        object_map(&backend),
        "preview must not write to the remote"
    );
    assert_eq!(first_preview.delete.len(), 1);
    assert_eq!(first_preview.delete[0].content_hash, prunable_old);
    assert!(first_preview.protected.is_empty());
    assert!(first_preview
        .orphans
        .iter()
        .any(|orphan| orphan.kind == "attachment" && old_attachment_keys.contains(&orphan.key)));
    assert!(first_preview.orphan_bytes > 0);
    assert!(first_preview.protection.replicas >= 1);
    assert!(first_preview.protection.snapshots >= 1);
    assert!(first_preview.protection.org_documents >= 1);
    assert!(first_preview.protection.capability_pins > 0);
    assert!(first_preview.protection.tombstones >= 1);
    assert!(first_preview
        .versions
        .iter()
        .find(|version| version.content_hash == prunable_current)
        .is_some_and(|version| version.protected
            && version
                .reasons
                .iter()
                .any(|reason| reason == "current version")));
    let second_preview = preview_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_old]),
    )
    .expect("second preview");
    assert_eq!(first_preview.preview, second_preview.preview);
    assert_eq!(before_preview, object_map(&backend));

    // Selecting the current version is reported as protected and apply
    // refuses without writing.
    let current_preview = preview_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_current]),
    )
    .expect("current preview");
    assert_eq!(current_preview.delete.len(), 0);
    assert_eq!(current_preview.protected.len(), 1);
    assert!(current_preview.protected[0]
        .reasons
        .iter()
        .any(|reason| reason == "current version"));
    assert!(apply_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_current]),
        &current_preview.preview,
    )
    .is_err());
    assert_eq!(before_preview, object_map(&backend));

    seed_terminal(&conn, "unsynced-session", "local edit not uploaded");
    for (canonical_id, hash, expected_reason) in [
        (&shared, &shared_old, "shared reference"),
        (&pinned, &pinned_old, "offline-pinned"),
        (&forever, &forever_old, "retention forever"),
        (&unsynced, &unsynced_old, "local changes are not uploaded"),
    ] {
        let preview = preview_version_cleanup(
            &conn,
            &backend,
            &key,
            true,
            &cleanup_options(canonical_id, &[hash]),
        )
        .expect("protected preview");
        assert_eq!(preview.delete.len(), 0, "{expected_reason}");
        assert_eq!(preview.protected.len(), 1, "{expected_reason}");
        assert!(
            preview.protected[0]
                .reasons
                .iter()
                .any(|reason| reason == expected_reason),
            "{expected_reason}: {:?}",
            preview.protected[0].reasons
        );
        let error = apply_version_cleanup(
            &conn,
            &backend,
            &key,
            true,
            &cleanup_options(canonical_id, &[hash]),
            &preview.preview,
        )
        .expect_err("protected version must not be deleted");
        assert!(format!("{error:#}").contains("protected"), "{error:#}");
    }
    assert_eq!(before_preview, object_map(&backend));

    // Concurrent catalog modification invalidates the preview digest and
    // deletes nothing.
    let stale_preview = preview_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_old]),
    )
    .expect("preview before concurrent change");
    seed_terminal(&conn, "concurrent-session", "concurrent payload");
    let _ = push_and_publish(&conn, &backend, &key, "terminal", "concurrent-session");
    let stale_error = apply_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_old]),
        &stale_preview.preview,
    )
    .expect_err("stale digest must be rejected");
    assert!(
        format!("{stale_error:#}").contains("changed since the preview"),
        "{stale_error:#}"
    );
    assert!(load_version(&backend, &key, &prunable, &prunable_old).is_ok());

    // Apply the fresh preview: only the selected version and its orphaned
    // chunks/attachments disappear.
    let fresh_preview = preview_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_old]),
    )
    .expect("fresh preview");
    let catalog_before_apply = read_catalog(&backend, &key).expect("catalog before apply");
    let report = apply_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&prunable, &[&prunable_old]),
        &fresh_preview.preview,
    )
    .expect("apply cleanup");
    assert!(report.applied);
    assert_eq!(report.deleted_versions.len(), 1);
    assert_eq!(report.deleted_versions[0].content_hash, prunable_old);
    assert!(report.deleted_orphans.len() >= old_attachment_keys.len());
    assert!(load_version(&backend, &key, &prunable, &prunable_old).is_err());
    assert!(load_version(&backend, &key, &prunable, &prunable_current).is_ok());
    for object_key in &old_all_keys {
        assert!(
            backend.get(object_key).expect("read old chunk").is_none(),
            "orphaned old chunk `{object_key}` should be reclaimed"
        );
    }
    for object_key in &current_attachment_keys {
        assert!(
            backend
                .get(object_key)
                .expect("read current chunk")
                .is_some(),
            "current attachment chunk `{object_key}` must stay"
        );
    }
    let catalog_after_apply = read_catalog(&backend, &key).expect("catalog after apply");
    assert_eq!(
        catalog_before_apply.tombstones,
        catalog_after_apply.tombstones
    );
    assert_eq!(
        catalog_before_apply.tombstones.len(),
        catalog_after_apply.tombstones.len()
    );
    for (key_path, bytes) in &studio_keys {
        assert_eq!(
            backend.get(key_path).expect("read studio object").as_ref(),
            Some(bytes),
            "frozen copy/snapshot/org object `{key_path}` must be preserved"
        );
    }

    // The tombstone session's old version remains independently prunable.
    let tombstone_preview = preview_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&tombstoned, &[&tombstone_version]),
    )
    .expect("tombstone preview");
    assert_eq!(tombstone_preview.delete.len(), 1);
    assert!(tombstone_preview.protected.is_empty());
    apply_version_cleanup(
        &conn,
        &backend,
        &key,
        true,
        &cleanup_options(&tombstoned, &[&tombstone_version]),
        &tombstone_preview.preview,
    )
    .expect("prune tombstoned history");
    let catalog_after_tombstone = read_catalog(&backend, &key).expect("catalog");
    assert!(catalog_after_tombstone
        .tombstones
        .iter()
        .any(|tombstone| tombstone.session_id == "tombstoned"));

    // Standalone garbage collection keeps all version history, replicas,
    // snapshots, and organization sync documents outside its object scope.
    let _ = garbage_collect(&backend, &key, Duration::ZERO, false).expect("gc");
    for (key_path, bytes) in &studio_keys {
        assert_eq!(
            backend.get(key_path).expect("read studio object").as_ref(),
            Some(bytes)
        );
    }
    assert!(load_version(&backend, &key, &shared, &shared_old).is_ok());
    assert!(load_version(&backend, &key, &prunable, &prunable_current).is_ok());
}

// ---------------------------------------------------------------------------
// Key rotation
// ---------------------------------------------------------------------------

struct RotationFixture {
    _directory: tempfile::TempDir,
    backend: LocalDirBackend,
    studio_conn: Connection,
    old_key: [u8; 32],
    new_key: [u8; 32],
    history: String,
    history_old: String,
    history_new: String,
    image: String,
    image_old: String,
    image_new: String,
    studio: StudioObjects,
}

fn rotation_fixture() -> RotationFixture {
    let directory = tempfile::tempdir().expect("temporary backend");
    let backend = LocalDirBackend::new(directory.path().to_path_buf());
    let conn = in_memory();
    let old_key = [41_u8; 32];
    let new_key = [42_u8; 32];
    seed_terminal(&conn, "history", "version one");
    let (history, history_old) = push_and_publish(&conn, &backend, &old_key, "terminal", "history");
    seed_terminal(&conn, "history", "version two");
    let (_, history_new) = push_and_publish(&conn, &backend, &old_key, "terminal", "history");

    // One deletion marker must survive rotation untouched.
    seed_terminal(&conn, "tombstoned-before-rekey", "deleted payload");
    sync_push_excluding_with(
        &conn,
        &backend,
        &old_key,
        "test-device",
        &BTreeSet::new(),
        true,
    )
    .expect("push before tombstone");
    assert!(delete_remote_session(
        &conn,
        &backend,
        &old_key,
        "terminal",
        "tombstoned-before-rekey"
    )
    .expect("delete session before rekey"));

    seed_attachment_session(&conn, "image", "image one", b"attachment one bytes");
    let (image, image_old) = push_and_publish(&conn, &backend, &old_key, "claude", "image");
    seed_attachment_session(&conn, "image", "image two", b"attachment two bytes");
    let (_, image_new) = push_and_publish(&conn, &backend, &old_key, "claude", "image");

    let studio_conn = in_memory();
    let studio = seed_studio_objects(&studio_conn, &backend, &old_key);
    drop(conn);
    RotationFixture {
        _directory: directory,
        backend,
        studio_conn,
        old_key,
        new_key,
        history,
        history_old,
        history_new,
        image,
        image_old,
        image_new,
        studio,
    }
}

fn assert_studio_readable_with_key(fixture: &RotationFixture, key: &[u8; 32]) -> Result<()> {
    let env = replica_env(&fixture.backend, key, true);
    let replicas =
        replica::execute_with_env(&fixture.studio_conn, &env, json!({"op":"replica_list"}))?;
    anyhow::ensure!(
        replicas["count"].as_u64().unwrap_or(0) >= 1,
        "replica list is empty"
    );
    let snapshots = replica::execute_with_env(
        &fixture.studio_conn,
        &env,
        json!({"op":"replica_snapshots"}),
    )?;
    anyhow::ensure!(
        snapshots["snapshots"].as_array().map_or(0, Vec::len) >= 1,
        "metadata snapshot list is empty"
    );
    for object_key in keys_with_prefix(&fixture.backend, crate::studio::replica::ORG_PREFIX) {
        let bytes = fixture
            .backend
            .get(&object_key)?
            .ok_or_else(|| anyhow!("organization sync object disappeared"))?;
        crate::studio::replica::org::decrypt_org_document(key, &object_key, &bytes)?;
    }
    Ok(())
}

fn assert_versions_readable(backend: &dyn CloudBackend, key: &[u8; 32], fixture: &RotationFixture) {
    for (canonical_id, hash) in [
        (&fixture.history, &fixture.history_old),
        (&fixture.history, &fixture.history_new),
        (&fixture.image, &fixture.image_old),
        (&fixture.image, &fixture.image_new),
    ] {
        load_version(backend, key, canonical_id, hash).expect("version decrypts under active key");
    }
    let old = load_version(backend, key, &fixture.history, &fixture.history_old).expect("old");
    let entry_key = session_key(key, "terminal", "history");
    let jsonl = download_session(backend, &entry_key, &old.manifest.entry).expect("download old");
    assert!(String::from_utf8_lossy(&jsonl).contains("version one"));

    let image_old =
        load_version(backend, key, &fixture.image, &fixture.image_old).expect("image old");
    let image_key = session_key(key, "claude", "image");
    let attachments =
        download_attachments(backend, &image_key, &image_old.manifest.entry).expect("attachments");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].data, b"attachment one bytes");
    let image_new =
        load_version(backend, key, &fixture.image, &fixture.image_new).expect("image new");
    let attachments =
        download_attachments(backend, &image_key, &image_new.manifest.entry).expect("attachments");
    assert_eq!(attachments[0].data, b"attachment two bytes");
}

#[test]
fn rekey_rewrites_history_replicas_snapshots_org_and_attachments() {
    let fixture = rotation_fixture();
    let old_key = fixture.old_key;
    let new_key = fixture.new_key;
    let backend = &fixture.backend;
    let old_studio_keys: BTreeSet<String> = fixture
        .studio
        .replicas
        .iter()
        .chain(fixture.studio.snapshots.iter())
        .chain(fixture.studio.org.iter())
        .cloned()
        .collect();
    let old_versions: BTreeSet<String> = keys_with_prefix(backend, VERSION_PREFIX);
    assert_eq!(old_versions.len(), 4);
    assert!(!old_studio_keys.is_empty());

    let outcome = rekey(backend, &old_key, &new_key).expect("rekey full library");
    assert!(!outcome.recovered);
    assert_eq!(outcome.report.sessions, 2);
    assert_eq!(outcome.report.versions, 4);
    assert_eq!(outcome.report.replicas, fixture.studio.replicas.len());
    assert_eq!(outcome.report.snapshots, fixture.studio.snapshots.len());
    assert_eq!(outcome.report.org_documents, fixture.studio.org.len());
    let report_json = serde_json::to_string(&outcome.report).expect("serialize report");
    for key in [&old_key, &new_key] {
        let hex: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
        assert!(
            !report_json.contains(&hex),
            "report must not leak key bytes"
        );
    }

    assert!(read_catalog(backend, &old_key).is_err());
    let catalog = read_catalog(backend, &new_key).expect("new catalog");
    assert_eq!(catalog.sessions.len(), 2);
    assert_eq!(catalog.tombstones.len(), 1);
    assert_eq!(catalog.tombstones[0].session_id, "tombstoned-before-rekey");
    verify_remote(backend, &new_key).expect("new key verifies");
    assert_versions_readable(backend, &new_key, &fixture);
    for object_key in &old_versions {
        let (canonical_id, content_hash) =
            super::versions::parse_version_key(object_key).expect("version key");
        assert!(
            load_version(backend, &old_key, canonical_id, content_hash).is_err(),
            "old key must not decrypt rotated version `{object_key}`"
        );
    }

    // Old-key replica/snapshot/org object names were removed and the new
    // names decrypt only with the new key.
    for object_key in &old_studio_keys {
        assert!(
            backend.get(object_key).expect("read old studio").is_none(),
            "old-key studio object `{object_key}` should be retired"
        );
    }
    assert_studio_readable_with_key(&fixture, &new_key).expect("studio readable with new key");
    assert!(assert_studio_readable_with_key(&fixture, &old_key).is_err());
    assert!(replica::execute_with_env(
        &fixture.studio_conn,
        &replica_env(backend, &new_key, true),
        json!({"op":"replica_list"}),
    )
    .is_ok());

    // A second device can pull organization metadata and the referenced
    // replica under the new key.
    let target = in_memory();
    let recovered = replica::execute_with_env(
        &target,
        &replica_env(backend, &new_key, true),
        json!({"op":"replica_org_enable","enabled":true,"confirm":true}),
    )
    .expect("enable org on target");
    assert_eq!(recovered["enabled"], true);
    let pulled = replica::execute_with_env(
        &target,
        &replica_env(backend, &new_key, true),
        json!({"op":"replica_org_pull","confirm":true}),
    )
    .expect("pull org under new key");
    assert_eq!(pulled["revisions"]["pulled"].as_u64(), Some(1), "{pulled}");
    let views = crate::studio::execute(&target, json!({"op":"views"})).expect("views");
    assert!(views
        .as_array()
        .expect("views list")
        .iter()
        .any(|view| view["name"] == "work"));

    // Garbage collection after rotation reclaims old-scope chunks while
    // preserving history, replicas, snapshots, and organization sync.
    let collected = garbage_collect(backend, &new_key, Duration::ZERO, false).expect("gc");
    assert!(collected.deleted > 0);
    verify_remote(backend, &new_key).expect("verify after gc");
    assert_versions_readable(backend, &new_key, &fixture);
    assert_studio_readable_with_key(&fixture, &new_key).expect("studio after gc");
    assert!(!pending_rekey(backend).expect("pending"));
    assert!(keys_with_prefix(backend, "_sivtr/rekey/").is_empty());
}

#[test]
fn rekey_refuses_corrupt_data_unknown_objects_and_broken_backends_without_writes() {
    // Corrupt version, chunk, replica, snapshot, and organization objects.
    let targets = ["version", "chunk", "replica", "snapshot", "org"];
    for target in targets {
        let fixture = rotation_fixture();
        let key = fixture.old_key;
        let corrupt_key = match target {
            "version" => format!(
                "{}{}/{}.enc",
                VERSION_PREFIX, fixture.history, fixture.history_old
            ),
            "chunk" => {
                let catalog = read_catalog(&fixture.backend, &key).expect("catalog");
                let entry = catalog
                    .sessions
                    .iter()
                    .find(|entry| entry.session_id == "history")
                    .expect("entry");
                let session_key = session_key(&key, &entry.provider, &entry.session_id);
                super::chunk_key(
                    &entry.chunks[0].hash,
                    &chunk_scope(&session_key, &entry.session_id),
                )
                .expect("chunk key")
            }
            "replica" => fixture
                .studio
                .replicas
                .iter()
                .next()
                .expect("replica key")
                .clone(),
            "snapshot" => fixture
                .studio
                .snapshots
                .iter()
                .next()
                .expect("snapshot key")
                .clone(),
            "org" => fixture.studio.org.iter().next().expect("org key").clone(),
            _ => unreachable!("known target"),
        };
        fixture
            .backend
            .put(&corrupt_key, b"corrupted ciphertext")
            .expect("corrupt object");
        let before = object_map(&fixture.backend);
        let error = rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
            .expect_err("corrupt remote must be refused");
        let message = format!("{error:#}");
        assert!(
            message.contains("failed")
                || message.contains("decrypt")
                || message.contains("corrupt")
                || message.contains("cloud"),
            "{target}: {message}"
        );
        assert_eq!(
            before,
            object_map(&fixture.backend),
            "{target}: refusal must not write or remove objects"
        );
        assert!(read_catalog(&fixture.backend, &key).is_ok());
    }

    // Unknown objects are refused.
    let fixture = rotation_fixture();
    fixture
        .backend
        .put("mystery/object.bin", b"unknown")
        .expect("seed unknown");
    let mut before = object_map(&fixture.backend);
    let error = rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
        .expect_err("unknown object must be refused");
    assert!(
        format!("{error:#}").contains("unknown cloud object"),
        "{error:#}"
    );
    assert_eq!(before, object_map(&fixture.backend));

    // Active share capabilities / pins are refused.
    for key_path in ["caps/cap-test.enc", "pins/cap-test.enc"] {
        let fixture = rotation_fixture();
        fixture
            .backend
            .put(key_path, b"capability")
            .expect("seed cap");
        before = object_map(&fixture.backend);
        let error = rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
            .expect_err("capability must be refused");
        assert!(
            format!("{error:#}").contains("share capabilities"),
            "{error:#}"
        );
        assert_eq!(before, object_map(&fixture.backend));
    }

    // A backend whose put_if_absent is not exclusive is refused before any
    // staging write.
    let fixture = rotation_fixture();
    before = object_map(&fixture.backend);
    let broken = BrokenIfAbsentBackend {
        inner: fixture.backend.clone(),
    };
    let error = rekey(&broken, &fixture.old_key, &fixture.new_key)
        .expect_err("broken backend must be refused");
    assert!(
        format!("{error:#}").contains("key rotation requirements"),
        "{error:#}"
    );
    assert_eq!(before, object_map(&fixture.backend));
    assert!(fixture.backend.get("sync.lock").expect("lock").is_none());

    // Rotating to the same key is refused.
    let fixture = rotation_fixture();
    before = object_map(&fixture.backend);
    assert!(rekey(&fixture.backend, &fixture.old_key, &fixture.old_key).is_err());
    assert_eq!(before, object_map(&fixture.backend));
}

struct BrokenIfAbsentBackend {
    inner: LocalDirBackend,
}

impl CloudBackend for BrokenIfAbsentBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        self.inner.put(key, bytes)
    }

    fn put_if_absent(&self, _key: &str, _bytes: &[u8]) -> Result<bool> {
        // Broken semantics: reports creation without storing or checking.
        Ok(true)
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.inner.get(key)
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.inner.delete(key)
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        self.inner.list(prefix)
    }
}

#[derive(Clone, Copy)]
enum FaultKind {
    FailPutContains(&'static str),
    FailPutKey(&'static str),
    PanicPutKey(&'static str),
    PanicPutContains(&'static str),
    FailDeleteStarts(&'static str),
}

struct FaultBackend {
    inner: LocalDirBackend,
    fault: Mutex<Option<FaultKind>>,
}

impl FaultBackend {
    fn new(inner: LocalDirBackend, fault: FaultKind) -> Self {
        Self {
            inner,
            fault: Mutex::new(Some(fault)),
        }
    }

    fn armed(&self, matches: impl Fn(FaultKind) -> bool) -> Option<FaultKind> {
        let mut guard = self.fault.lock().expect("fault mutex");
        match *guard {
            Some(kind) if matches(kind) => {
                *guard = None;
                Some(kind)
            }
            _ => None,
        }
    }
}

impl CloudBackend for FaultBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        if let Some(kind) = self.armed(|kind| match kind {
            FaultKind::FailPutContains(needle) => key.contains(needle),
            FaultKind::FailPutKey(exact) => key == exact,
            FaultKind::PanicPutKey(exact) => key == exact,
            FaultKind::PanicPutContains(needle) => key.contains(needle),
            FaultKind::FailDeleteStarts(_) => false,
        }) {
            match kind {
                FaultKind::FailPutContains(_) | FaultKind::FailPutKey(_) => {
                    return Err(anyhow!("injected put failure for `{key}`"));
                }
                FaultKind::PanicPutKey(_) | FaultKind::PanicPutContains(_) => {
                    panic!("injected crash during put of `{key}`");
                }
                FaultKind::FailDeleteStarts(_) => unreachable!("handled above"),
            }
        }
        self.inner.put(key, bytes)
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        self.inner.put_if_absent(key, bytes)
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.inner.get(key)
    }

    fn delete(&self, key: &str) -> Result<()> {
        if let Some(FaultKind::FailDeleteStarts(prefix)) = self.armed(|kind| match kind {
            FaultKind::FailDeleteStarts(prefix) => key.starts_with(prefix),
            _ => false,
        }) {
            return Err(anyhow!("injected delete failure for `{key}` ({prefix})"));
        }
        self.inner.delete(key)
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        self.inner.list(prefix)
    }
}

#[test]
fn rekey_prepare_failure_keeps_old_library_exactly_unchanged() {
    let fixture = rotation_fixture();
    let before = object_map(&fixture.backend);
    let fault = FaultBackend::new(
        fixture.backend.clone(),
        FaultKind::FailPutContains("/staged/"),
    );
    let error =
        rekey(&fault, &fixture.old_key, &fixture.new_key).expect_err("injected prepare failure");
    assert!(
        format!("{error:#}").contains("old key still decrypts"),
        "{error:#}"
    );
    assert_eq!(
        before,
        object_map(&fixture.backend),
        "failed preparation must clean staging and new-scope chunks"
    );
    assert!(keys_with_prefix(&fixture.backend, "_sivtr/rekey/").is_empty());
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_ok());
    assert_versions_readable(&fixture.backend, &fixture.old_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.old_key).expect("old studio readable");
}

#[test]
fn rekey_commit_failure_rolls_back_every_object_class() {
    for fault_kind in [
        FaultKind::FailPutKey("catalog.json.enc"),
        FaultKind::FailDeleteStarts(crate::studio::replica::PREFIX),
    ] {
        let fixture = rotation_fixture();
        let before_keys: BTreeSet<String> = object_map(&fixture.backend).into_keys().collect();
        let fault = FaultBackend::new(fixture.backend.clone(), fault_kind);
        let error =
            rekey(&fault, &fixture.old_key, &fixture.new_key).expect_err("injected commit failure");
        assert!(format!("{error:#}").contains("rolled back"), "{error:#}");
        let after = object_map(&fixture.backend);
        let after_keys: BTreeSet<String> = after.keys().cloned().collect();
        assert_eq!(
            before_keys, after_keys,
            "rollback must restore the original object key set"
        );
        assert!(keys_with_prefix(&fixture.backend, "_sivtr/rekey/").is_empty());
        assert!(read_catalog(&fixture.backend, &fixture.old_key).is_ok());
        assert!(read_catalog(&fixture.backend, &fixture.new_key).is_err());
        verify_remote(&fixture.backend, &fixture.old_key).expect("old key verifies after rollback");
        assert_versions_readable(&fixture.backend, &fixture.old_key, &fixture);
        for object_key in &before_keys {
            let (canonical_id, content_hash) = match super::versions::parse_version_key(object_key)
            {
                Ok(parsed) => parsed,
                Err(_) => continue,
            };
            assert!(load_version(
                &fixture.backend,
                &fixture.new_key,
                canonical_id,
                content_hash
            )
            .is_err());
        }
        assert_studio_readable_with_key(&fixture, &fixture.old_key)
            .expect("old studio readable after rollback");
        assert!(assert_studio_readable_with_key(&fixture, &fixture.new_key).is_err());
    }
}

#[test]
fn rekey_crash_during_commit_recovers_forward_with_new_key() {
    let fixture = rotation_fixture();
    let fault = FaultBackend::new(
        fixture.backend.clone(),
        FaultKind::PanicPutKey("catalog.json.enc"),
    );
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        let _ = rekey(&fault, &fixture.old_key, &fixture.new_key);
    }));
    assert!(crashed.is_err(), "injected crash should unwind");
    assert!(
        pending_rekey(&fixture.backend).expect("pending check"),
        "crash during commit must leave a recovery journal"
    );
    assert!(!keys_with_prefix(&fixture.backend, "_sivtr/rekey/").is_empty());

    // A retry discovers the committing journal and finishes under the new
    // key using the staged objects; old data stays readable afterwards.
    let outcome = rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
        .expect("resume interrupted rekey");
    assert!(outcome.recovered);
    assert_eq!(outcome.report.sessions, 2);
    assert_eq!(outcome.report.versions, 4);
    assert!(!pending_rekey(&fixture.backend).expect("pending after recovery"));
    assert!(keys_with_prefix(&fixture.backend, "_sivtr/rekey/").is_empty());
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_err());
    assert_eq!(
        read_catalog(&fixture.backend, &fixture.new_key)
            .expect("new catalog")
            .sessions
            .len(),
        2
    );
    verify_remote(&fixture.backend, &fixture.new_key).expect("verify new key");
    assert_versions_readable(&fixture.backend, &fixture.new_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.new_key).expect("new studio readable");
    assert!(matches!(
        recover_rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
            .expect("no pending recovery"),
        RekeyRecovery::None
    ));
}

#[test]
fn rekey_crash_during_prepare_discards_staging_and_keeps_old_readable() {
    let fixture = rotation_fixture();
    let fault = FaultBackend::new(
        fixture.backend.clone(),
        FaultKind::PanicPutContains("/staged/"),
    );
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        let _ = rekey(&fault, &fixture.old_key, &fixture.new_key);
    }));
    assert!(crashed.is_err(), "injected crash should unwind");
    assert!(pending_rekey(&fixture.backend).expect("pending check"));
    // Uncommitted preparation never touched old-key objects.
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_ok());
    assert_versions_readable(&fixture.backend, &fixture.old_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.old_key).expect("old studio readable");

    let outcome = rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
        .expect("discard interrupted preparation then rotate");
    assert!(!outcome.recovered);
    assert!(!pending_rekey(&fixture.backend).expect("pending after"));
    assert!(keys_with_prefix(&fixture.backend, "_sivtr/rekey/").is_empty());
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_err());
    verify_remote(&fixture.backend, &fixture.new_key).expect("verify new key");
    assert_versions_readable(&fixture.backend, &fixture.new_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.new_key).expect("new studio readable");
}

#[test]
fn drive_prune_versions_json_is_preview_gated_and_hidden_from_interactive() {
    let directory = tempfile::tempdir().expect("temporary backend");
    let backend = LocalDirBackend::new(directory.path().to_path_buf());
    let conn = in_memory();
    let key = [51_u8; 32];
    seed_attachment_session(&conn, "json", "json one", b"json attachment one");
    let (canonical_id, old_hash) = push_and_publish(&conn, &backend, &key, "claude", "json");
    let old_attachment_keys =
        version_attachment_chunk_keys(&backend, &key, &canonical_id, &old_hash);
    seed_attachment_session(&conn, "json", "json two", b"json attachment two");
    let (_, current_hash) = push_and_publish(&conn, &backend, &key, "claude", "json");
    let env = DriveEnv {
        backend: &backend,
        key,
        device_id: "test-device".to_string(),
        remote: "file://fixture".to_string(),
        account_attachments: Attachments::Include,
        excluded_sessions: BTreeSet::new(),
    };
    let before = object_map(&backend);
    let preview = drive_execute(
        &conn,
        &env,
        json!({
            "op":"drive_prune_versions",
            "session":"claude/json",
            "versions":[old_hash],
            "grace_hours":0
        }),
    )
    .expect("json preview");
    assert_eq!(preview["delete"].as_array().map_or(0, Vec::len), 1);
    assert_eq!(before, object_map(&backend), "preview must write nothing");
    let digest = preview["preview"].as_str().expect("preview digest");
    assert!(digest.len() == 64);

    let missing_preview = drive_execute(
        &conn,
        &env,
        json!({
            "op":"drive_prune_versions",
            "session":"claude/json",
            "versions":[old_hash],
            "grace_hours":0,
            "apply":true
        }),
    )
    .expect_err("apply without preview must fail");
    assert!(
        format!("{missing_preview:#}").contains("preview"),
        "{missing_preview:#}"
    );
    let preview_without_apply = drive_execute(
        &conn,
        &env,
        json!({
            "op":"drive_prune_versions",
            "session":"claude/json",
            "versions":[old_hash],
            "grace_hours":0,
            "preview":digest
        }),
    )
    .expect_err("preview without apply must fail");
    assert!(
        format!("{preview_without_apply:#}").contains("apply"),
        "{preview_without_apply:#}"
    );

    // Web/MCP interactive dispatch rejects the cleanup op.
    let interactive_error = crate::studio::interactive(
        &conn,
        json!({
            "op":"drive_prune_versions",
            "session":"claude/json",
            "versions":[old_hash],
            "grace_hours":0
        }),
    )
    .expect_err("interactive interface must reject cleanup");
    assert!(
        format!("{interactive_error:#}").contains("not available"),
        "{interactive_error:#}"
    );

    let applied = drive_execute(
        &conn,
        &env,
        json!({
            "op":"drive_prune_versions",
            "session":"claude/json",
            "versions":[old_hash],
            "grace_hours":0,
            "apply":true,
            "preview":digest
        }),
    )
    .expect("json apply");
    assert_eq!(applied["applied"].as_bool(), Some(true));
    assert_eq!(
        applied["deleted_versions"].as_array().map_or(0, Vec::len),
        1
    );
    assert!(applied["deleted_orphans"].as_array().map_or(0, Vec::len) >= old_attachment_keys.len());
    assert!(load_version(&backend, &key, &canonical_id, &old_hash).is_err());
    assert!(load_version(&backend, &key, &canonical_id, &current_hash).is_ok());
}

struct ConcurrentBackend {
    inner: LocalDirBackend,
    injected: Mutex<bool>,
}

impl CloudBackend for ConcurrentBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        if key.contains("/staged/") {
            let mut injected = self.injected.lock().expect("concurrent mutex");
            if !*injected {
                *injected = true;
                self.inner
                    .put("peers/concurrent-device.pub", &[66_u8; 32])?;
            }
        }
        self.inner.put(key, bytes)
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        self.inner.put_if_absent(key, bytes)
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.inner.get(key)
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.inner.delete(key)
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        self.inner.list(prefix)
    }
}

#[test]
fn rekey_refuses_concurrent_modification_and_honors_the_cloud_lock() {
    let fixture = rotation_fixture();
    let before = object_map(&fixture.backend);
    let concurrent = ConcurrentBackend {
        inner: fixture.backend.clone(),
        injected: Mutex::new(false),
    };
    let error = rekey(&concurrent, &fixture.old_key, &fixture.new_key)
        .expect_err("concurrent change must abort rekey");
    assert!(
        format!("{error:#}").contains("appeared during rekey"),
        "{error:#}"
    );
    let mut after = object_map(&fixture.backend);
    assert_eq!(
        after.remove("peers/concurrent-device.pub"),
        Some(vec![66_u8; 32]),
        "concurrent object must not be deleted by the aborted rotation"
    );
    assert_eq!(before, after, "aborted rotation must clean its own writes");
    assert!(keys_with_prefix(&fixture.backend, "_sivtr/rekey/").is_empty());
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_ok());
    assert_versions_readable(&fixture.backend, &fixture.old_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.old_key).expect("old studio readable");

    // The cloud lock excludes rotation while another writer holds it.
    let guard = acquire_cloud_lock(&fixture.backend).expect("hold cloud lock");
    let error = rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
        .expect_err("locked remote must refuse rekey");
    assert!(format!("{error:#}").contains("locked"), "{error:#}");
    drop(guard);
    assert!(fixture
        .backend
        .get("sync.lock")
        .expect("lock read")
        .is_none());
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_ok());
}

// ---------------------------------------------------------------------------
// Write mutex, stale-key refusal, rollback journal, and lease regressions
// ---------------------------------------------------------------------------

fn seed_studio_revision(conn: &Connection, session_id: &str, text: &str) -> String {
    let source = format!("claude/{session_id}");
    seed_native_text(conn, session_id, "claude", text);
    let captured = crate::studio::execute(conn, json!({"op":"capture","source":source}))
        .expect("capture studio revision");
    captured["revision"]
        .as_str()
        .expect("capture returned revision")
        .to_string()
}

fn unique_catalog_entry(
    backend: &dyn CloudBackend,
    key: &[u8; 32],
    provider: &str,
    session_id: &str,
) -> (String, u64, SessionEntry) {
    let catalog = read_catalog(backend, key).expect("catalog");
    let mut entry = catalog
        .sessions
        .iter()
        .find(|entry| entry.provider == provider && entry.session_id == session_id)
        .expect("catalog entry")
        .clone();
    entry.content_hash = "ef".repeat(32);
    (
        global_session_id_for(provider, session_id),
        catalog.generation,
        entry,
    )
}

struct OldWriterFixture {
    _directory: tempfile::TempDir,
    backend: LocalDirBackend,
    archive_conn: Connection,
    studio_conn: Connection,
    old_key: [u8; 32],
    new_key: [u8; 32],
}

fn old_writer_fixture() -> OldWriterFixture {
    let directory = tempfile::tempdir().expect("temporary backend");
    let backend = LocalDirBackend::new(directory.path().to_path_buf());
    let old_key = [51_u8; 32];
    let new_key = [52_u8; 32];
    let archive_conn = in_memory();
    seed_terminal(&archive_conn, "old-writer", "old writer payload");
    push_and_publish(&archive_conn, &backend, &old_key, "terminal", "old-writer");
    let studio_conn = in_memory();
    let env = replica_env(&backend, &old_key, true);
    let revision = seed_studio_revision(&studio_conn, "old-writer-studio", "frozen payload");
    crate::studio::execute(
        &studio_conn,
        json!({"op":"show","revision":revision,"name":"work"}),
    )
    .expect("name view");
    replica::execute_with_env(
        &studio_conn,
        &env,
        json!({"op":"replica_push","revisions":[revision],"confirm":true}),
    )
    .expect("seed replica");
    replica::execute_with_env(
        &studio_conn,
        &env,
        json!({"op":"replica_org_enable","enabled":true,"confirm":true}),
    )
    .expect("enable org sync");
    OldWriterFixture {
        _directory: directory,
        backend,
        archive_conn,
        studio_conn,
        old_key,
        new_key,
    }
}

#[test]
fn cloud_lock_excludes_version_replica_snapshot_and_org_writes_but_not_previews() {
    let fixture = rotation_fixture();
    let backend = &fixture.backend;
    let key = fixture.old_key;
    let env = replica_env(backend, &key, true);
    let guard = acquire_cloud_lock(backend).expect("hold cloud lock");

    let (canonical_id, generation, entry) =
        unique_catalog_entry(backend, &key, "terminal", "history");
    assert!(
        publish_version(
            backend,
            &key,
            "locked-device",
            &canonical_id,
            generation,
            &entry
        )
        .is_err(),
        "publish_version must take the shared cloud write lock"
    );

    let revision_one = seed_studio_revision(&fixture.studio_conn, "locked-studio-1", "one");
    assert!(
        replica::execute_with_env(
            &fixture.studio_conn,
            &env,
            json!({"op":"replica_push","revisions":[revision_one],"confirm":true})
        )
        .is_err(),
        "replica push must take the shared cloud write lock"
    );
    let revision_two = seed_studio_revision(&fixture.studio_conn, "locked-studio-2", "two");
    assert!(
        replica::execute_with_env(
            &fixture.studio_conn,
            &env,
            json!({"op":"replica_snapshot","revision":revision_two,"confirm":true})
        )
        .is_err(),
        "metadata snapshot save must take the shared cloud write lock"
    );
    crate::studio::execute(
        &fixture.studio_conn,
        json!({"op":"show","revision":revision_one,"name":"locked-view"}),
    )
    .expect("add local organization change");
    let org_error = replica::execute_with_env(
        &fixture.studio_conn,
        &env,
        json!({"op":"replica_org_push","confirm":true}),
    )
    .expect_err("organization push must take the shared cloud write lock");
    assert!(format!("{org_error:#}").contains("locked"), "{org_error:#}");

    // Read-only previews keep working and never write while the lock is held.
    let before_preview = object_map(backend);
    replica::execute_with_env(
        &fixture.studio_conn,
        &env,
        json!({"op":"replica_push","revisions":[revision_one]}),
    )
    .expect("replica preview");
    replica::execute_with_env(
        &fixture.studio_conn,
        &env,
        json!({"op":"replica_snapshot","revision":revision_two}),
    )
    .expect("snapshot preview");
    replica::execute_with_env(
        &fixture.studio_conn,
        &env,
        json!({"op":"replica_org_preview","direction":"sync"}),
    )
    .expect("organization preview");
    assert_eq!(
        before_preview,
        object_map(backend),
        "previews must stay read-only while the lock is held"
    );
    drop(guard);
}

#[test]
fn old_device_writes_after_rekey_are_rejected_without_mutating_new_library() {
    let fixture = old_writer_fixture();
    rekey(&fixture.backend, &fixture.old_key, &fixture.new_key).expect("rekey");
    let before = object_map(&fixture.backend);
    let old_env = replica_env(&fixture.backend, &fixture.old_key, true);

    let (canonical_id, generation, entry) =
        unique_catalog_entry(&fixture.backend, &fixture.new_key, "terminal", "old-writer");
    let version_error = publish_version(
        &fixture.backend,
        &fixture.old_key,
        "old-device",
        &canonical_id,
        generation,
        &entry,
    )
    .expect_err("old device version publish must fail after rekey");
    assert!(
        format!("{version_error:#}").contains("library key"),
        "{version_error:#}"
    );
    let revision = seed_studio_revision(&fixture.studio_conn, "old-writer-new", "after rekey");
    let replica_error = replica::execute_with_env(
        &fixture.studio_conn,
        &old_env,
        json!({"op":"replica_push","revisions":[revision],"confirm":true}),
    )
    .expect_err("old device replica push must fail after rekey");
    assert!(
        format!("{replica_error:#}").contains("library key"),
        "{replica_error:#}"
    );
    let snapshot_error = replica::execute_with_env(
        &fixture.studio_conn,
        &old_env,
        json!({"op":"replica_snapshot","revision":revision,"confirm":true}),
    )
    .expect_err("old device snapshot save must fail after rekey");
    assert!(
        format!("{snapshot_error:#}").contains("library key"),
        "{snapshot_error:#}"
    );
    let org_error = replica::execute_with_env(
        &fixture.studio_conn,
        &old_env,
        json!({"op":"replica_org_push","confirm":true}),
    )
    .expect_err("old device organization push must fail after rekey");
    assert!(
        format!("{org_error:#}").contains("library key"),
        "{org_error:#}"
    );
    let sync_error = sync_push_excluding_with(
        &fixture.archive_conn,
        &fixture.backend,
        &fixture.old_key,
        "old-device",
        &BTreeSet::new(),
        true,
    )
    .expect_err("old device cloud push must fail after rekey");
    assert!(
        format!("{sync_error:#}").contains("library key"),
        "{sync_error:#}"
    );

    assert_eq!(
        before,
        object_map(&fixture.backend),
        "old-key writes must not change the rotated remote"
    );
    verify_library_consistent(&fixture.backend, &fixture.new_key)
        .expect("new key verifies every object class");
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_err());
}

#[test]
fn rollback_rekey_catalog_failure_is_journaled_blocked_and_resumable() {
    let fixture = rotation_fixture();
    let outcome = rekey(&fixture.backend, &fixture.old_key, &fixture.new_key).expect("rekey");
    let previous = outcome
        .previous_catalog
        .as_deref()
        .expect("previous catalog");
    let fault = FaultBackend::new(
        fixture.backend.clone(),
        FaultKind::FailPutKey("catalog.json.enc"),
    );
    let error = rollback_rekey(&fault, &fixture.old_key, &fixture.new_key, Some(previous))
        .expect_err("injected rollback catalog failure");
    assert!(
        format!("{error:#}").contains("injected put failure"),
        "{error:#}"
    );
    assert!(
        pending_rekey(&fixture.backend).expect("pending check"),
        "failed rollback must leave a recovery journal"
    );
    assert!(read_catalog(&fixture.backend, &fixture.new_key).is_ok());
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_err());
    assert!(
        load_version(
            &fixture.backend,
            &fixture.old_key,
            &fixture.history,
            &fixture.history_old
        )
        .is_ok(),
        "rollback must have restored version objects before the catalog write failed"
    );
    assert!(load_version(
        &fixture.backend,
        &fixture.new_key,
        &fixture.history,
        &fixture.history_old
    )
    .is_err());

    let before = object_map(&fixture.backend);
    let (canonical_id, generation, entry) =
        unique_catalog_entry(&fixture.backend, &fixture.new_key, "terminal", "history");
    let pending_error = publish_version(
        &fixture.backend,
        &fixture.new_key,
        "device",
        &canonical_id,
        generation,
        &entry,
    )
    .expect_err("writes must be rejected while a rollback journal is pending");
    assert!(
        format!("{pending_error:#}").contains("rekey"),
        "{pending_error:#}"
    );
    assert_eq!(
        before,
        object_map(&fixture.backend),
        "rejected write must not mutate the mixed rollback state"
    );

    recover_rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
        .expect("resume rollback recovery");
    assert!(!pending_rekey(&fixture.backend).expect("pending after"));
    assert!(keys_with_prefix(&fixture.backend, "_sivtr/rekey/").is_empty());
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_ok());
    assert!(read_catalog(&fixture.backend, &fixture.new_key).is_err());
    verify_remote(&fixture.backend, &fixture.old_key).expect("old key verifies after rollback");
    assert_versions_readable(&fixture.backend, &fixture.old_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.old_key)
        .expect("old studio readable after rollback recovery");
}

#[test]
fn rollback_rekey_without_previous_catalog_restores_old_key_and_removes_catalog() {
    let directory = tempfile::tempdir().expect("temporary backend");
    let backend = LocalDirBackend::new(directory.path().to_path_buf());
    let studio_conn = in_memory();
    let old_key = [61_u8; 32];
    let new_key = [62_u8; 32];
    let revision = seed_studio_revision(&studio_conn, "no-catalog-studio", "frozen no catalog");
    let old_env = replica_env(&backend, &old_key, true);
    replica::execute_with_env(
        &studio_conn,
        &old_env,
        json!({"op":"replica_push","revisions":[revision],"confirm":true}),
    )
    .expect("seed replica without catalog");
    rekey(&backend, &old_key, &new_key).expect("rekey without previous catalog");
    assert!(read_catalog(&backend, &new_key).is_ok());
    rollback_rekey(&backend, &old_key, &new_key, None).expect("rollback missing catalog");
    assert!(backend
        .get("catalog.json.enc")
        .expect("catalog read")
        .is_none());
    assert!(!pending_rekey(&backend).expect("pending after rollback"));
    assert!(keys_with_prefix(&backend, "_sivtr/rekey/").is_empty());
    let new_env = replica_env(&backend, &new_key, true);
    replica::execute_with_env(&studio_conn, &old_env, json!({"op":"replica_list"}))
        .expect("old key reads replica after rollback");
    assert!(
        replica::execute_with_env(&studio_conn, &new_env, json!({"op":"replica_list"})).is_err()
    );
}

#[test]
fn expired_lease_and_pending_rekey_reject_writes_then_recover_forward() {
    let fixture = rotation_fixture();
    let fault = FaultBackend::new(
        fixture.backend.clone(),
        FaultKind::PanicPutKey("catalog.json.enc"),
    );
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        let _ = rekey(&fault, &fixture.old_key, &fixture.new_key);
    }));
    assert!(crashed.is_err(), "injected crash should unwind");
    assert!(pending_rekey(&fixture.backend).expect("pending check"));
    fixture
        .backend
        .put("sync.lock", br#"{"owner":"stale-device","expires_at":1}"#)
        .expect("seed expired lock");

    let before = object_map(&fixture.backend);
    let (canonical_id, generation, entry) =
        unique_catalog_entry(&fixture.backend, &fixture.old_key, "terminal", "history");
    let stale_error = publish_version(
        &fixture.backend,
        &fixture.old_key,
        "stale-device",
        &canonical_id,
        generation,
        &entry,
    )
    .expect_err("pending rekey must reject writes even with an expired lease");
    assert!(
        format!("{stale_error:#}").contains("rekey"),
        "{stale_error:#}"
    );
    let mut expected = object_map(&fixture.backend);
    expected.remove("sync.lock");
    let mut before = before;
    before.remove("sync.lock");
    assert_eq!(
        before, expected,
        "rejected stale write must not mutate the remote"
    );

    recover_rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
        .expect("recover steals an expired lock and finishes forward");
    assert!(!pending_rekey(&fixture.backend).expect("pending after"));
    assert!(fixture.backend.get("sync.lock").expect("lock").is_none());
    verify_library_consistent(&fixture.backend, &fixture.new_key).expect("new key full verify");
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_err());
    assert_versions_readable(&fixture.backend, &fixture.new_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.new_key).expect("new studio readable");
}

struct ExpiringLockBackend {
    inner: LocalDirBackend,
    fired: Mutex<bool>,
}

impl CloudBackend for ExpiringLockBackend {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        self.inner.put(key, bytes)?;
        if key.contains("/staged/") {
            let mut fired = self.fired.lock().expect("expiry mutex");
            if !*fired {
                *fired = true;
                if let Some(existing) = self.inner.get("sync.lock")? {
                    let mut record: serde_json::Value =
                        serde_json::from_slice(&existing).expect("lock record json");
                    record["expires_at"] = json!(1);
                    let payload = serde_json::to_vec(&record).expect("serialize expired lock");
                    self.inner.put("sync.lock", &payload)?;
                }
            }
        }
        Ok(())
    }

    fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
        self.inner.put_if_absent(key, bytes)
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        self.inner.get(key)
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.inner.delete(key)
    }

    fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        self.inner.list(prefix)
    }
}

#[test]
fn lock_expiry_mid_rekey_prevents_commit_and_leaves_recoverable_state() {
    let fixture = rotation_fixture();
    let expiring = ExpiringLockBackend {
        inner: fixture.backend.clone(),
        fired: Mutex::new(false),
    };
    let error = rekey(&expiring, &fixture.old_key, &fixture.new_key)
        .expect_err("expired lease must abort commit");
    assert!(
        format!("{error:#}").contains("lock") || format!("{error:#}").contains("lease"),
        "{error:#}"
    );
    assert!(read_catalog(&fixture.backend, &fixture.old_key).is_ok());
    assert!(read_catalog(&fixture.backend, &fixture.new_key).is_err());
    assert_versions_readable(&fixture.backend, &fixture.old_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.old_key).expect("old studio intact");
    assert!(pending_rekey(&fixture.backend).expect("pending check"));

    recover_rekey(&fixture.backend, &fixture.old_key, &fixture.new_key)
        .expect("recovery completes after expired lease");
    assert!(!pending_rekey(&fixture.backend).expect("pending after"));
    verify_library_consistent(&fixture.backend, &fixture.new_key).expect("new key full verify");
    assert_versions_readable(&fixture.backend, &fixture.new_key, &fixture);
    assert_studio_readable_with_key(&fixture, &fixture.new_key).expect("new studio readable");
}
