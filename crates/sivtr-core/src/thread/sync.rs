//! Encrypted Thread graph replication over the existing cloud backend.
//!
//! Sync replicates Thread metadata (without bindings/leases/local paths),
//! Version DAG manifests, Turn envelopes, content cells, attachment blobs,
//! labels/annotations and tombstones. Head updates are fast-forward/CAS only:
//! offline divergence forks the local work into a separate Thread so no side is
//! ever overwritten by last-writer-wins.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{bail, ensure, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::cloud::{self, CloudBackend, LocalDirBackend};

use super::model::*;
use super::ops::{optional_bool, optional_str};
use super::store;

const THREAD_SYNC_SCHEMA: u32 = 1;
pub const CATALOG_KEY: &str = "thread/v1/catalog.enc";
const VERSION_PREFIX: &str = "thread/v1/version/";
const TURN_PREFIX: &str = "thread/v1/turn/";
const CELL_PREFIX: &str = "thread/v1/cell/";
const BLOB_PREFIX: &str = "thread/v1/blob/";
const MAX_CATALOG_BYTES: usize = 64 * 1024 * 1024;

/// Backend/key/device context for one Thread sync request.
pub struct ThreadSyncEnv<'a> {
    pub backend: &'a dyn CloudBackend,
    pub key: [u8; 32],
    pub device_id: String,
    pub remote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RemoteThread {
    id: String,
    space_id: String,
    title: String,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    forked_from: Option<ForkOrigin>,
    head_version: String,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    policy: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SyncCatalog {
    schema_version: u32,
    #[serde(default)]
    generation: u64,
    #[serde(default)]
    device_id: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    spaces: BTreeMap<String, Space>,
    #[serde(default)]
    threads: BTreeMap<String, RemoteThread>,
    #[serde(default)]
    version_labels: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    version_annotations: BTreeMap<String, Vec<VersionAnnotation>>,
    #[serde(default)]
    tombstones: BTreeMap<String, String>,
    /// Raw catalog bytes observed when this snapshot was read; used for CAS
    /// on the next write and never serialized.
    #[serde(skip)]
    raw: Option<Vec<u8>>,
}

impl Default for SyncCatalog {
    fn default() -> Self {
        Self {
            schema_version: THREAD_SYNC_SCHEMA,
            generation: 0,
            device_id: String::new(),
            created_at: String::new(),
            spaces: BTreeMap::new(),
            threads: BTreeMap::new(),
            version_labels: BTreeMap::new(),
            version_annotations: BTreeMap::new(),
            tombstones: BTreeMap::new(),
            raw: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RemoteTurn {
    turn_id: String,
    content_hash: String,
    created_at: String,
    manifest: TurnManifest,
}

fn read_catalog(env: &ThreadSyncEnv<'_>) -> Result<SyncCatalog> {
    let Some(envelope) = env.backend.get(CATALOG_KEY)? else {
        return Ok(SyncCatalog::default());
    };
    let plaintext = cloud::decrypt(&envelope, &env.key, CATALOG_KEY)
        .context("thread sync catalog cannot be decrypted with this library key")?;
    ensure!(
        plaintext.len() <= MAX_CATALOG_BYTES,
        "thread sync catalog exceeds size limit"
    );
    let mut catalog: SyncCatalog =
        serde_json::from_slice(&plaintext).context("decode thread sync catalog")?;
    ensure!(
        catalog.schema_version == THREAD_SYNC_SCHEMA,
        "unsupported thread sync catalog schema version {}",
        catalog.schema_version
    );
    catalog.raw = Some(envelope);
    Ok(catalog)
}

fn write_catalog(env: &ThreadSyncEnv<'_>, catalog: &SyncCatalog) -> Result<()> {
    let plaintext = serde_json::to_vec(catalog).context("encode thread sync catalog")?;
    ensure!(
        plaintext.len() <= MAX_CATALOG_BYTES,
        "thread sync catalog exceeds size limit"
    );
    let envelope = cloud::encrypt(&plaintext, &env.key, CATALOG_KEY)?;
    let written = env
        .backend
        .put_if_unchanged(CATALOG_KEY, catalog.raw.as_deref(), &envelope)
        .context("write thread sync catalog")?;
    ensure!(
        written,
        "thread sync catalog changed concurrently; retry the sync"
    );
    Ok(())
}

fn validate_sha(value: &str, label: &str) -> Result<()> {
    ensure!(
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "invalid {label} `{value}`"
    );
    Ok(())
}

fn put_encrypted(env: &ThreadSyncEnv<'_>, key: &str, plaintext: &[u8]) -> Result<()> {
    let envelope = cloud::encrypt(plaintext, &env.key, key)?;
    if !env.backend.put_if_absent(key, &envelope)? {
        let existing = env
            .backend
            .get(key)?
            .with_context(|| format!("remote object `{key}` disappeared"))?;
        let bytes = cloud::decrypt(&existing, &env.key, key)
            .with_context(|| format!("remote object `{key}` cannot be decrypted"))?;
        ensure!(
            bytes == plaintext,
            "remote object `{key}` exists with different content"
        );
    }
    Ok(())
}

fn get_encrypted(env: &ThreadSyncEnv<'_>, key: &str) -> Result<Option<Vec<u8>>> {
    let Some(envelope) = env.backend.get(key)? else {
        return Ok(None);
    };
    let bytes = cloud::decrypt(&envelope, &env.key, key)
        .with_context(|| format!("remote object `{key}` cannot be decrypted"))?;
    Ok(Some(bytes))
}

fn get_required(env: &ThreadSyncEnv<'_>, key: &str) -> Result<Vec<u8>> {
    get_encrypted(env, key)?.with_context(|| format!("remote thread graph is missing `{key}`"))
}

fn version_key(version_id: &str) -> String {
    format!("{VERSION_PREFIX}{version_id}.enc")
}

fn turn_key(turn_id: &str) -> String {
    format!("{TURN_PREFIX}{turn_id}.enc")
}

fn cell_key(hash: &str) -> String {
    format!("{CELL_PREFIX}{hash}.enc")
}

fn blob_key(hash: &str) -> String {
    format!("{BLOB_PREFIX}{hash}.enc")
}

fn remote_thread_from_local(thread: &Thread) -> RemoteThread {
    RemoteThread {
        id: thread.id.clone(),
        space_id: thread.space_id.clone(),
        title: thread.title.clone(),
        labels: thread.labels.clone(),
        tags: thread.tags.clone(),
        project: thread.project.clone(),
        forked_from: thread.forked_from.clone(),
        head_version: thread.head_version.clone(),
        archived: thread.archived,
        deleted: thread.deleted,
        policy: thread.policy.as_str().to_string(),
        updated_at: thread.updated_at.clone(),
    }
}

fn thread_from_remote(remote: &RemoteThread, sync_state: SyncState) -> Result<Thread> {
    Ok(Thread {
        id: remote.id.clone(),
        space_id: remote.space_id.clone(),
        head_version: remote.head_version.clone(),
        title: remote.title.clone(),
        labels: remote.labels.clone(),
        tags: remote.tags.clone(),
        project: remote.project.clone(),
        workspace_key: String::new(),
        forked_from: remote.forked_from.clone(),
        binding: None,
        archived: remote.archived,
        deleted: remote.deleted,
        policy: ReplicationPolicy::parse(&remote.policy)?,
        sync_state,
        created_by: "sync".to_string(),
        created_at: remote.updated_at.clone(),
        updated_at: remote.updated_at.clone(),
    })
}

fn merge_labels(catalog: &mut SyncCatalog, version_id: &str, labels: &[String]) {
    let entry = catalog
        .version_labels
        .entry(version_id.to_string())
        .or_default();
    for label in labels {
        if !entry.contains(label) {
            entry.push(label.clone());
        }
    }
    entry.sort();
}

fn merge_annotations(
    catalog: &mut SyncCatalog,
    version_id: &str,
    annotations: &[VersionAnnotation],
) {
    let entry = catalog
        .version_annotations
        .entry(version_id.to_string())
        .or_default();
    for annotation in annotations {
        if !entry.contains(annotation) {
            entry.push(annotation.clone());
        }
    }
    entry.sort_by(|left, right| {
        left.position
            .cmp(&right.position)
            .then_with(|| left.kind.cmp(&right.kind))
    });
}

fn attachment_hashes_from_cell(bytes: &[u8]) -> Result<Vec<String>> {
    let value: Value = serde_json::from_slice(bytes).context("decode turn cell")?;
    let Some(object) = value.as_object() else {
        return Ok(Vec::new());
    };
    if object.get("kind").and_then(Value::as_str) != Some("attachment") {
        return Ok(Vec::new());
    }
    let mut hashes = Vec::new();
    if let Some(hash) = object.get("hash").and_then(Value::as_str) {
        hashes.push(hash.to_string());
    }
    Ok(hashes)
}

#[derive(Default)]
struct PushCounts {
    versions: usize,
    turns: usize,
    cells: usize,
    blobs: usize,
}

fn push_version_graph(
    conn: &Connection,
    env: &ThreadSyncEnv<'_>,
    catalog: &mut SyncCatalog,
    head_version: &str,
) -> Result<PushCounts> {
    let mut counts = PushCounts::default();
    let mut stack = vec![head_version.to_string()];
    let mut seen_versions = BTreeSet::new();
    let mut seen_turns = BTreeSet::new();
    let mut seen_cells = BTreeSet::new();
    let mut seen_blobs = BTreeSet::new();
    while let Some(version_id) = stack.pop() {
        if !seen_versions.insert(version_id.clone()) {
            continue;
        }
        validate_sha(&version_id, "version id")?;
        ensure!(
            store::version_exists(conn, &version_id)?,
            "local version `{version_id}` is missing"
        );
        let bytes = store::version_manifest_bytes(conn, &version_id)?;
        put_encrypted(env, &version_key(&version_id), &bytes)?;
        counts.versions += 1;
        let version = store::read_version(conn, &version_id)?;
        merge_labels(catalog, &version_id, &version.labels);
        merge_annotations(catalog, &version_id, &version.annotations);
        for parent in &version.parents {
            if !seen_versions.contains(parent) {
                stack.push(parent.clone());
            }
        }
        for turn_id in &version.turns {
            validate_id_for_sync(turn_id, "turn id")?;
            if !seen_turns.insert(turn_id.clone()) {
                continue;
            }
            let (manifest_bytes, created_at) = store::turn_manifest_bytes(conn, turn_id)?;
            let manifest: TurnManifest =
                serde_json::from_slice(&manifest_bytes).context("decode local turn manifest")?;
            let content_hash = store::hash_bytes(&manifest_bytes);
            let wrapper = RemoteTurn {
                turn_id: turn_id.clone(),
                content_hash,
                created_at,
                manifest,
            };
            let plaintext = serde_json::to_vec(&wrapper).context("encode remote turn")?;
            put_encrypted(env, &turn_key(turn_id), &plaintext)?;
            counts.turns += 1;
            for item in &wrapper.manifest.body {
                validate_sha(&item.cell, "cell hash")?;
                if seen_cells.insert(item.cell.clone()) {
                    let cell = crate::studio::store::cell_payload(conn, &item.cell)?;
                    put_encrypted(env, &cell_key(&item.cell), &cell)?;
                    counts.cells += 1;
                    for hash in attachment_hashes_from_cell(&cell)? {
                        validate_sha(&hash, "attachment hash")?;
                        if seen_blobs.insert(hash.clone()) {
                            let data = crate::studio::store::blob(conn, &hash)?;
                            put_encrypted(env, &blob_key(&hash), &data)?;
                            counts.blobs += 1;
                        }
                    }
                }
            }
        }
    }
    Ok(counts)
}

fn validate_id_for_sync(value: &str, label: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && !value
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '/' || c == '\\'),
        "invalid {label} `{value}`"
    );
    Ok(())
}

fn ensure_space_available(
    conn: &Connection,
    catalog: &SyncCatalog,
    space_id: &str,
) -> Result<Option<Space>> {
    if let Some(space) = store::get_space_optional(conn, space_id)? {
        return Ok(Some(space));
    }
    if space_id == DEFAULT_SPACE_ID {
        return Ok(Some(store::ensure_default_space(conn)?));
    }
    if let Some(remote_space) = catalog.spaces.get(space_id) {
        let space = Space {
            id: remote_space.id.clone(),
            name: remote_space.name.clone(),
            kind: remote_space.kind,
            policy: remote_space.policy,
            team_group: remote_space.team_group.clone(),
            created_at: remote_space.created_at.clone(),
        };
        store::insert_space(conn, &space)?;
        return Ok(Some(space));
    }
    if let Some(group) = space_id.strip_prefix("team:") {
        return Ok(Some(store::ensure_group_space(conn, group)?));
    }
    Ok(None)
}

fn update_local_sync(
    conn: &Connection,
    thread_id: &str,
    sync_state: SyncState,
    remote_head: &str,
) -> Result<()> {
    store::update_thread_state(conn, thread_id, None, None, Some(sync_state))?;
    store::set_remote_head(conn, thread_id, remote_head)?;
    Ok(())
}

type DownloadedVersion = (String, Vec<u8>, Vec<String>, Vec<VersionAnnotation>);

struct DownloadedGraph {
    versions: Vec<DownloadedVersion>,
    turns: Vec<RemoteTurn>,
    cells: BTreeMap<String, Vec<u8>>,
    blobs: BTreeMap<String, Vec<u8>>,
}

fn download_graph(
    env: &ThreadSyncEnv<'_>,
    catalog: &SyncCatalog,
    head_version: &str,
) -> Result<DownloadedGraph> {
    let mut graph = DownloadedGraph {
        versions: Vec::new(),
        turns: Vec::new(),
        cells: BTreeMap::new(),
        blobs: BTreeMap::new(),
    };
    let mut stack = vec![head_version.to_string()];
    let mut seen_versions = BTreeSet::new();
    let mut seen_turns = BTreeSet::new();
    while let Some(version_id) = stack.pop() {
        if !seen_versions.insert(version_id.clone()) {
            continue;
        }
        validate_sha(&version_id, "version id")?;
        let bytes = get_required(env, &version_key(&version_id))?;
        ensure!(
            store::hash_bytes(&bytes) == version_id,
            "remote version `{version_id}` manifest hash mismatch"
        );
        let manifest: VersionManifest =
            serde_json::from_slice(&bytes).context("decode remote version manifest")?;
        ensure!(
            manifest.schema_version == THREAD_SCHEMA_VERSION,
            "unsupported remote version schema {}",
            manifest.schema_version
        );
        let labels = catalog
            .version_labels
            .get(&version_id)
            .cloned()
            .unwrap_or_default();
        let annotations = catalog
            .version_annotations
            .get(&version_id)
            .cloned()
            .unwrap_or_default();
        for parent in &manifest.parents {
            if !seen_versions.contains(parent) {
                stack.push(parent.clone());
            }
        }
        for turn_id in &manifest.turns {
            validate_id_for_sync(turn_id, "turn id")?;
            if !seen_turns.insert(turn_id.clone()) {
                continue;
            }
            let plaintext = get_required(env, &turn_key(turn_id))?;
            let wrapper: RemoteTurn =
                serde_json::from_slice(&plaintext).context("decode remote turn")?;
            ensure!(
                wrapper.turn_id == *turn_id,
                "remote turn key `{turn_id}` contains turn `{}`",
                wrapper.turn_id
            );
            let manifest_bytes =
                serde_json::to_vec(&wrapper.manifest).context("canonicalize remote turn")?;
            ensure!(
                store::hash_bytes(&manifest_bytes) == wrapper.content_hash,
                "remote turn `{turn_id}` content hash mismatch"
            );
            for item in &wrapper.manifest.body {
                validate_sha(&item.cell, "cell hash")?;
                if !graph.cells.contains_key(&item.cell) {
                    let cell = get_required(env, &cell_key(&item.cell))?;
                    ensure!(
                        store::hash_bytes(&cell) == item.cell,
                        "remote cell `{}` hash mismatch",
                        item.cell
                    );
                    for hash in attachment_hashes_from_cell(&cell)? {
                        validate_sha(&hash, "attachment hash")?;
                        if let std::collections::btree_map::Entry::Vacant(slot) =
                            graph.blobs.entry(hash.clone())
                        {
                            let data = get_required(env, &blob_key(&hash))?;
                            ensure!(
                                store::hash_bytes(&data) == hash,
                                "remote attachment `{hash}` hash mismatch"
                            );
                            slot.insert(data);
                        }
                    }
                    graph.cells.insert(item.cell.clone(), cell);
                }
            }
            graph.turns.push(wrapper);
        }
        graph
            .versions
            .push((version_id, bytes, labels, annotations));
    }
    Ok(graph)
}

fn apply_graph(conn: &Connection, graph: &DownloadedGraph) -> Result<()> {
    let tx = conn
        .unchecked_transaction()
        .context("begin remote thread graph apply")?;
    for (hash, bytes) in &graph.cells {
        crate::studio::store::put_cell_bytes(&tx, hash, bytes)?;
    }
    for (hash, data) in &graph.blobs {
        let stored = crate::studio::store::put_blob(&tx, data)?;
        ensure!(
            stored == *hash,
            "attachment `{hash}` content mismatch while applying remote graph"
        );
    }
    for turn in &graph.turns {
        let manifest_bytes =
            serde_json::to_vec(&turn.manifest).context("canonicalize remote turn")?;
        store::insert_turn_raw(
            &tx,
            &turn.turn_id,
            &turn.content_hash,
            &manifest_bytes,
            &turn.created_at,
        )?;
        // Verify body cells exist and hash-check.
        let _ = store::read_turn(&tx, &turn.turn_id)?;
    }
    for (version_id, bytes, labels, annotations) in &graph.versions {
        store::insert_version_raw(&tx, version_id, bytes, labels, annotations)?;
    }
    tx.commit().context("commit remote thread graph apply")?;
    Ok(())
}

fn ensure_remote_version_local(
    conn: &Connection,
    env: &ThreadSyncEnv<'_>,
    catalog: &SyncCatalog,
    version_id: &str,
) -> Result<()> {
    if store::version_exists(conn, version_id)? {
        return Ok(());
    }
    let graph = download_graph(env, catalog, version_id)?;
    apply_graph(conn, &graph)?;
    Ok(())
}

fn merge_local_version_labels(conn: &Connection, catalog: &SyncCatalog) -> Result<()> {
    for (version_id, labels) in &catalog.version_labels {
        if !store::version_exists(conn, version_id)? {
            continue;
        }
        for label in labels {
            store::add_version_label(conn, version_id, label)?;
        }
    }
    for (version_id, annotations) in &catalog.version_annotations {
        if !store::version_exists(conn, version_id)? {
            continue;
        }
        for annotation in annotations {
            conn.execute(
                "INSERT OR REPLACE INTO studio.thread_version_annotations(version_id,position,kind,label) VALUES (?1,?2,?3,?4)",
                rusqlite::params![
                    version_id,
                    i64::try_from(annotation.position)?,
                    annotation.kind,
                    annotation.label
                ],
            )?;
        }
    }
    Ok(())
}

fn sync_push_with_lock(
    conn: &Connection,
    env: &ThreadSyncEnv<'_>,
    catalog: &mut SyncCatalog,
) -> Result<(Vec<Value>, PushCounts)> {
    let (_, threads) =
        store::list_threads_query(conn, None, true, true, None, 0, 0, None, None, None)?;
    let mut report = Vec::new();
    let mut counts = PushCounts::default();
    let mut changed = false;
    for thread in threads {
        let space = store::get_space(conn, &thread.space_id)?;
        if !thread_sync_allowed(&thread, &space) {
            report.push(json!({
                "thread": thread.id,
                "status": "skipped",
                "reason": "local-only",
            }));
            continue;
        }
        catalog.spaces.insert(space.id.clone(), space.clone());
        let remote = catalog.threads.get(&thread.id).cloned();
        let Some(remote) = remote else {
            let pushed = push_version_graph(conn, env, catalog, &thread.head_version)?;
            add_counts(&mut counts, &pushed);
            let mut entry = remote_thread_from_local(&thread);
            entry.updated_at = store::now();
            catalog.threads.insert(thread.id.clone(), entry);
            if thread.deleted {
                catalog.tombstones.insert(thread.id.clone(), store::now());
            } else {
                catalog.tombstones.remove(&thread.id);
            }
            changed = true;
            update_local_sync(conn, &thread.id, SyncState::Synced, &thread.head_version)?;
            report.push(json!({
                "thread": thread.id,
                "status": "created",
                "remote_head": thread.head_version,
            }));
            continue;
        };
        if remote.head_version != thread.head_version {
            // Ensure both heads' manifests are available locally before deciding.
            ensure_remote_version_local(conn, env, catalog, &remote.head_version)?;
            if thread.deleted || remote.deleted {
                // Tombstones still replicate metadata/graph, but never rewrite a
                // remote head via LWW.
            }
        }
        let remote_head = remote.head_version.clone();
        if remote_head == thread.head_version {
            let pushed = push_version_graph(conn, env, catalog, &thread.head_version)?;
            add_counts(&mut counts, &pushed);
            let mut entry = remote_thread_from_local(&thread);
            // Keep labels/tags as a union so concurrent offline metadata edits
            // are not silently discarded.
            for label in &remote.labels {
                if !entry.labels.contains(label) {
                    entry.labels.push(label.clone());
                }
            }
            entry.updated_at = store::now();
            catalog.threads.insert(thread.id.clone(), entry);
            if thread.deleted {
                catalog.tombstones.insert(thread.id.clone(), store::now());
            } else {
                catalog.tombstones.remove(&thread.id);
            }
            changed = true;
            update_local_sync(conn, &thread.id, SyncState::Synced, &thread.head_version)?;
            report.push(json!({
                "thread": thread.id,
                "status": "unchanged",
                "remote_head": thread.head_version,
            }));
            continue;
        }
        let remote_is_ancestor = store::is_ancestor(conn, &remote_head, &thread.head_version)?;
        if remote_is_ancestor {
            let pushed = push_version_graph(conn, env, catalog, &thread.head_version)?;
            add_counts(&mut counts, &pushed);
            let mut entry = remote_thread_from_local(&thread);
            entry.updated_at = store::now();
            catalog.threads.insert(thread.id.clone(), entry);
            if thread.deleted {
                catalog.tombstones.insert(thread.id.clone(), store::now());
            } else {
                catalog.tombstones.remove(&thread.id);
            }
            changed = true;
            update_local_sync(conn, &thread.id, SyncState::Synced, &thread.head_version)?;
            report.push(json!({
                "thread": thread.id,
                "status": "fast_forwarded",
                "previous_remote_head": remote_head,
                "remote_head": thread.head_version,
            }));
            continue;
        }
        let local_is_ancestor = store::is_ancestor(conn, &thread.head_version, &remote_head)?;
        if local_is_ancestor {
            // Remote is ahead; pulling fast-forwards. Never touch remote head.
            report.push(json!({
                "thread": thread.id,
                "status": "behind",
                "local_head": thread.head_version,
                "remote_head": remote_head,
            }));
            continue;
        }
        // Diverged: preserve local work as a fork Thread and move the main
        // Thread onto the remote canonical head. Never LWW.
        let remote_graph = download_graph(env, catalog, &remote_head)?;
        apply_graph(conn, &remote_graph)?;
        let fork_id = store::new_id();
        let fork_version_history = store::reachable_versions(conn, &thread.head_version)?;
        let tx = conn.unchecked_transaction()?;
        let mut fork = Thread {
            id: fork_id.clone(),
            space_id: thread.space_id.clone(),
            head_version: thread.head_version.clone(),
            title: format!("{} (fork)", thread.title),
            labels: thread.labels.clone(),
            tags: thread.tags.clone(),
            project: thread.project.clone(),
            workspace_key: thread.workspace_key.clone(),
            forked_from: Some(ForkOrigin {
                thread_id: thread.id.clone(),
                version_id: thread.head_version.clone(),
            }),
            binding: None,
            archived: false,
            deleted: false,
            policy: thread.policy,
            sync_state: SyncState::Synced,
            created_by: "sync".to_string(),
            created_at: store::now(),
            updated_at: store::now(),
        };
        store::insert_thread(&tx, &fork)?;
        for version in fork_version_history.iter().rev() {
            store::add_history(&tx, &fork_id, &version.id)?;
        }
        let updated_original = store::swap_head(
            &tx,
            &thread.id,
            Some(&thread.head_version),
            &remote_head,
            true,
            SyncState::Synced,
        )?;
        if let Some(remote_space) = catalog.spaces.get(&remote.space_id) {
            let _ = remote_space;
        }
        let remote_metadata = thread_from_remote(&remote, SyncState::Synced)?;
        let _ = store::update_thread_metadata(
            &tx,
            &updated_original.id,
            Some(&remote_metadata.title),
            Some(&remote_metadata.labels),
            Some(&remote_metadata.tags),
            None,
        )?;
        store::update_thread_state(
            &tx,
            &updated_original.id,
            Some(remote.archived),
            Some(remote.deleted),
            Some(SyncState::Synced),
        )?;
        store::set_remote_head(&tx, &thread.id, &remote_head)?;
        tx.commit().context("commit divergence fork")?;
        let pushed_fork = push_version_graph(conn, env, catalog, &fork.head_version)?;
        add_counts(&mut counts, &pushed_fork);
        let mut fork_entry = remote_thread_from_local(&fork);
        fork_entry.updated_at = store::now();
        catalog.threads.insert(fork_id.clone(), fork_entry);
        let fork_now = fork_id.clone();
        fork.sync_state = SyncState::Synced;
        store::update_thread_state(conn, &fork_id, None, None, Some(SyncState::Synced))?;
        store::set_remote_head(conn, &fork_id, &fork.head_version)?;
        changed = true;
        report.push(json!({
            "thread": thread.id,
            "status": "diverged",
            "local_head": thread.head_version,
            "remote_head": remote_head,
            "fork_thread": fork_now,
            "merge_candidate": {
                "thread_id": fork_id,
                "parents": [remote_head, thread.head_version],
            },
        }));
    }
    let _ = changed;
    Ok((report, counts))
}

fn add_counts(total: &mut PushCounts, add: &PushCounts) {
    total.versions += add.versions;
    total.turns += add.turns;
    total.cells += add.cells;
    total.blobs += add.blobs;
}

/// Push local cloud-backed Threads to the remote backend with fast-forward/CAS.
pub fn push(conn: &Connection, env: &ThreadSyncEnv<'_>) -> Result<Value> {
    super::migrate::migrate_once(conn)?;
    let lock = cloud::acquire_cloud_lock(env.backend)?;
    lock.ensure_held()?;
    let mut catalog = read_catalog(env)?;
    merge_local_version_labels(conn, &catalog)?;
    let (threads, counts) = sync_push_with_lock(conn, env, &mut catalog)?;
    lock.ensure_held()?;
    catalog.schema_version = THREAD_SYNC_SCHEMA;
    catalog.generation = catalog.generation.saturating_add(1);
    catalog.device_id = env.device_id.clone();
    catalog.created_at = if catalog.created_at.is_empty() {
        store::now()
    } else {
        catalog.created_at.clone()
    };
    write_catalog(env, &catalog)?;
    Ok(json!({
        "direction": "push",
        "remote": env.remote,
        "generation": catalog.generation,
        "threads": threads,
        "objects": {
            "versions": counts.versions,
            "turns": counts.turns,
            "cells": counts.cells,
            "blobs": counts.blobs,
        },
    }))
}

fn insert_remote_thread_local(
    conn: &Connection,
    catalog: &SyncCatalog,
    remote: &RemoteThread,
) -> Result<Thread> {
    let space = ensure_space_available(conn, catalog, &remote.space_id)?.ok_or_else(|| {
        super::model::error(
            ThreadErrorCode::InvalidRequest,
            format!(
                "remote thread `{}` references unknown space `{}`",
                remote.id, remote.space_id
            ),
        )
    })?;
    let mut thread = thread_from_remote(remote, SyncState::Synced)?;
    if space.policy == SpacePolicy::LocalOnly && thread.policy != ReplicationPolicy::CloudBacked {
        return Err(super::model::error(
            ThreadErrorCode::ForbiddenScope,
            format!(
                "space `{}` is local-only; refusing to import remote thread `{}`",
                space.id, remote.id
            ),
        ));
    }
    thread.space_id = space.id;
    store::insert_thread(conn, &thread)?;
    Ok(thread)
}

/// Pull remote Thread changes: fast-forward when possible, fork local divergence.
pub fn pull(conn: &Connection, env: &ThreadSyncEnv<'_>) -> Result<Value> {
    super::migrate::migrate_once(conn)?;
    let catalog = read_catalog(env)?;
    merge_local_version_labels(conn, &catalog)?;
    let mut report = Vec::new();
    let mut added = 0usize;
    let mut fast_forwarded = 0usize;
    let mut forked = 0usize;
    for (thread_id, remote) in &catalog.threads {
        let local = store::get_thread_optional(conn, thread_id)?;
        if let Some(local) = &local {
            let space = store::get_space(conn, &local.space_id)?;
            if !thread_sync_allowed(local, &space) {
                report.push(json!({
                    "thread": thread_id,
                    "status": "skipped",
                    "reason": "local-only",
                }));
                continue;
            }
        }
        let Some(local) = local else {
            // Local-only space cannot receive remote content.
            if let Some(space) = catalog.spaces.get(&remote.space_id) {
                let explicit_cloud = ReplicationPolicy::parse(&remote.policy)
                    .is_ok_and(|policy| policy == ReplicationPolicy::CloudBacked);
                if space.policy == SpacePolicy::LocalOnly && !explicit_cloud {
                    report.push(json!({
                        "thread": thread_id,
                        "status": "skipped",
                        "reason": "local-only-space",
                    }));
                    continue;
                }
            }
            let graph = download_graph(env, &catalog, &remote.head_version)?;
            apply_graph(conn, &graph)?;
            let thread = insert_remote_thread_local(conn, &catalog, remote)?;
            let history = store::reachable_versions(conn, &remote.head_version)?;
            for version in history.iter().rev() {
                store::add_history(conn, &thread.id, &version.id)?;
            }
            store::set_remote_head(conn, &thread.id, &remote.head_version)?;
            added += 1;
            report.push(json!({
                "thread": thread.id,
                "status": "added",
                "head_version": remote.head_version,
            }));
            continue;
        };
        if remote.head_version == local.head_version {
            merge_local_version_labels(conn, &catalog)?;
            store::update_thread_state(
                conn,
                &local.id,
                Some(remote.archived),
                Some(remote.deleted),
                Some(SyncState::Synced),
            )?;
            store::set_remote_head(conn, &local.id, &remote.head_version)?;
            report.push(json!({
                "thread": local.id,
                "status": "unchanged",
                "head_version": local.head_version,
            }));
            continue;
        }
        let graph = download_graph(env, &catalog, &remote.head_version)?;
        apply_graph(conn, &graph)?;
        let remote_is_descendant =
            store::is_ancestor(conn, &local.head_version, &remote.head_version)?;
        if remote_is_descendant {
            let tx = conn.unchecked_transaction()?;
            let updated = store::swap_head(
                &tx,
                &local.id,
                Some(&local.head_version),
                &remote.head_version,
                true,
                SyncState::Synced,
            )?;
            let remote_metadata = thread_from_remote(remote, SyncState::Synced)?;
            store::update_thread_metadata(
                &tx,
                &updated.id,
                Some(&remote_metadata.title),
                Some(&remote_metadata.labels),
                Some(&remote_metadata.tags),
                None,
            )?;
            store::update_thread_state(
                &tx,
                &updated.id,
                Some(remote.archived),
                Some(remote.deleted),
                Some(SyncState::Synced),
            )?;
            store::set_remote_head(&tx, &updated.id, &remote.head_version)?;
            tx.commit().context("commit fast-forward pull")?;
            fast_forwarded += 1;
            report.push(json!({
                "thread": local.id,
                "status": "fast_forwarded",
                "previous_head": local.head_version,
                "head_version": remote.head_version,
            }));
            continue;
        }
        let local_is_descendant =
            store::is_ancestor(conn, &remote.head_version, &local.head_version)?;
        if local_is_descendant {
            store::update_thread_state(conn, &local.id, None, None, Some(SyncState::Pending))?;
            report.push(json!({
                "thread": local.id,
                "status": "ahead",
                "local_head": local.head_version,
                "remote_head": remote.head_version,
            }));
            continue;
        }
        // Diverged: local Thread fast-forwards to the cloud canonical head and
        // local work is preserved in a new fork Thread. Nothing is overwritten.
        let fork_id = store::new_id();
        let tx = conn.unchecked_transaction()?;
        let mut fork = Thread {
            id: fork_id.clone(),
            space_id: local.space_id.clone(),
            head_version: local.head_version.clone(),
            title: format!("{} (local fork)", local.title),
            labels: local.labels.clone(),
            tags: local.tags.clone(),
            project: local.project.clone(),
            workspace_key: local.workspace_key.clone(),
            forked_from: Some(ForkOrigin {
                thread_id: local.id.clone(),
                version_id: local.head_version.clone(),
            }),
            binding: None,
            archived: false,
            deleted: false,
            policy: local.policy,
            sync_state: SyncState::Pending,
            created_by: "sync".to_string(),
            created_at: store::now(),
            updated_at: store::now(),
        };
        store::insert_thread(&tx, &fork)?;
        let history = store::reachable_versions(&tx, &local.head_version)?;
        for version in history.iter().rev() {
            store::add_history(&tx, &fork_id, &version.id)?;
        }
        let updated = store::swap_head(
            &tx,
            &local.id,
            Some(&local.head_version),
            &remote.head_version,
            true,
            SyncState::Synced,
        )?;
        let remote_metadata = thread_from_remote(remote, SyncState::Synced)?;
        store::update_thread_metadata(
            &tx,
            &updated.id,
            Some(&remote_metadata.title),
            Some(&remote_metadata.labels),
            Some(&remote_metadata.tags),
            None,
        )?;
        store::update_thread_state(
            &tx,
            &updated.id,
            Some(remote.archived),
            Some(remote.deleted),
            Some(SyncState::Synced),
        )?;
        store::set_remote_head(&tx, &updated.id, &remote.head_version)?;
        tx.commit().context("commit divergence fork pull")?;
        fork.binding = None;
        forked += 1;
        report.push(json!({
            "thread": local.id,
            "status": "diverged",
            "local_head": local.head_version,
            "remote_head": remote.head_version,
            "fork_thread": fork_id,
            "merge_candidate": {
                "thread_id": fork_id,
                "parents": [remote.head_version, local.head_version],
            },
        }));
    }
    Ok(json!({
        "direction": "pull",
        "remote": env.remote,
        "generation": catalog.generation,
        "added": added,
        "fast_forwarded": fast_forwarded,
        "forked": forked,
        "threads": report,
    }))
}

/// Entry point for request envelopes. `execute` can only build a `file://`
/// backend from `cloud.toml`; cloud adapters call [`execute_with_env`].
pub fn execute(conn: &Connection, request: &Value) -> Result<Value> {
    let fields = request
        .as_object()
        .context("thread sync request must be a JSON object")?;
    let direction = optional_str(fields, "direction")?
        .or(optional_str(fields, "action")?)
        .unwrap_or_else(|| "both".to_string());
    let settings = cloud::load_settings()?.context(
        "cloud sync is not initialized; run `sivtr sync init` or call thread sync with a backend",
    )?;
    let path = settings.remote.strip_prefix("file://").with_context(|| {
        "thread sync core execute only builds a file:// backend; use the cloud adapter for other remotes"
    })?;
    ensure!(!path.is_empty(), "cloud remote `file://` has no path");
    let backend = LocalDirBackend::new(PathBuf::from(path));
    let env = ThreadSyncEnv {
        backend: &backend,
        key: cloud::load_library_key(&settings.key_file)?,
        device_id: cloud::device_id()?,
        remote: settings.remote.clone(),
    };
    execute_with_env(conn, &env, &direction)
}

pub fn execute_with_env(
    conn: &Connection,
    env: &ThreadSyncEnv<'_>,
    direction: &str,
) -> Result<Value> {
    match direction {
        "push" => push(conn, env),
        "pull" => pull(conn, env),
        "both" | "sync" => {
            let pulled = pull(conn, env)?;
            let pushed = push(conn, env)?;
            Ok(json!({"direction": "both", "pull": pulled, "push": pushed}))
        }
        "status" => {
            let catalog = read_catalog(env)?;
            Ok(json!({
                "remote": env.remote,
                "generation": catalog.generation,
                "threads": catalog.threads.len(),
                "tombstones": catalog.tombstones.len(),
            }))
        }
        other => {
            bail!("unknown thread sync direction `{other}`; expected push, pull, both, or status")
        }
    }
}

/// Run one restricted request against a cloud adapter's backend.
pub fn request_direction(request: &Value) -> Result<String> {
    let fields = request
        .as_object()
        .context("thread sync request must be a JSON object")?;
    let _ = optional_bool(fields, "dry_run", false)?;
    Ok(optional_str(fields, "direction")?
        .or(optional_str(fields, "action")?)
        .unwrap_or_else(|| "both".to_string()))
}
