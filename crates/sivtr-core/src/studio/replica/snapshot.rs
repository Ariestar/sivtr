//! Optional private metadata for one frozen revision. Different annotations on
//! identical content create different snapshots; no mutable cloud head is needed.

use super::{cloud, store, PullRequest, PushRequest, ReplicaEnv};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PREFIX: &str = super::SNAPSHOT_PREFIX;
const MAX_BYTES: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    revision: String,
    #[serde(default)]
    confirm: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Restore {
    snapshot: String,
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    apply: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    revision: String,
    views: Vec<String>,
    checkpoints: Vec<String>,
    marks: Vec<Mark>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    index: u32,
    kind: String,
    label: String,
}

fn object_id(env: &ReplicaEnv<'_>, bytes: &[u8]) -> String {
    super::replica_object_id(&env.key, &crate::session::attachment_hash(bytes))
}

fn read(env: &ReplicaEnv<'_>, id: &str) -> Result<Snapshot> {
    ensure!(
        crate::studio::is_sha256_hex(id),
        "invalid metadata snapshot id"
    );
    let key = format!("{PREFIX}{id}.enc");
    let encrypted = env
        .backend
        .get(&key)?
        .context("metadata snapshot not found")?;
    ensure!(
        encrypted.len() <= MAX_BYTES + 1024,
        "oversized metadata snapshot"
    );
    let bytes = cloud::decrypt(&encrypted, &env.key, &key)?;
    ensure!(
        bytes.len() <= MAX_BYTES && object_id(env, &bytes) == id,
        "metadata snapshot mismatch"
    );
    serde_json::from_slice(&bytes).context("invalid metadata snapshot")
}

/// Validate one metadata snapshot object and return its plaintext bytes.
pub(crate) fn parse_snapshot_object_key(object_key: &str) -> Result<&str> {
    let name = object_key
        .strip_prefix(PREFIX)
        .context("invalid metadata object name")?;
    let id = name
        .strip_suffix(".enc")
        .context("invalid metadata object name")?;
    ensure!(
        crate::studio::is_sha256_hex(id),
        "invalid metadata snapshot id"
    );
    Ok(id)
}

pub(crate) fn decrypt_snapshot_bytes(
    key: &[u8; 32],
    object_key: &str,
    encrypted: &[u8],
) -> Result<Vec<u8>> {
    let id = parse_snapshot_object_key(object_key)?;
    ensure!(
        encrypted.len() <= MAX_BYTES + 1024,
        "oversized metadata snapshot"
    );
    let bytes = cloud::decrypt(encrypted, key, object_key)?;
    ensure!(bytes.len() <= MAX_BYTES, "oversized metadata snapshot");
    let derived = object_id_for(key, &bytes);
    ensure!(derived == id, "metadata snapshot mismatch");
    let _snapshot: Snapshot =
        serde_json::from_slice(&bytes).context("invalid metadata snapshot")?;
    Ok(bytes)
}

/// Derive the snapshot object key for one plaintext under `key`.
pub(crate) fn object_id_for(key: &[u8; 32], bytes: &[u8]) -> String {
    super::replica_object_id(key, &crate::session::attachment_hash(bytes))
}

/// Encrypt one verified snapshot plaintext under `key` at its derived key.
pub(crate) fn encrypt_snapshot_bytes(key: &[u8; 32], bytes: &[u8]) -> Result<(String, Vec<u8>)> {
    let id = object_id_for(key, bytes);
    let object_key = format!("{PREFIX}{id}.enc");
    let encrypted = cloud::encrypt(bytes, key, &object_key)
        .context("failed to encrypt the metadata snapshot")?;
    Ok((object_key, encrypted))
}

pub(super) fn save(conn: &Connection, env: &ReplicaEnv<'_>, request: Save) -> Result<Value> {
    let tx = conn.unchecked_transaction()?;
    let names = |sql: &str| -> Result<Vec<String>> {
        let mut statement = tx.prepare(sql)?;
        let rows = statement.query_map([&request.revision], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    };
    let snapshot=Snapshot{
        views:names("SELECT name FROM studio.heads JOIN studio.timeline USING(name,position) WHERE revision=?1 ORDER BY name")?,
        checkpoints:names("SELECT name FROM studio.checkpoints WHERE revision=?1 ORDER BY name")?,
        marks:serde_json::from_value(crate::studio::marks(&tx,&request.revision)?)?,
        revision:request.revision,
    };
    tx.commit()?;
    let bytes = serde_json::to_vec(&snapshot)?;
    ensure!(bytes.len() <= MAX_BYTES, "metadata exceeds 1 MiB");
    let id = object_id(env, &bytes);
    let key = format!("{PREFIX}{id}.enc");
    // The content is checked against local-only and attachment policy before
    // publishing any labels. A failed metadata write is safe to retry.
    let write_lock = if request.confirm {
        Some(cloud::acquire_library_write_lock(env.backend, &env.key, None)?.0)
    } else {
        None
    };
    let content = match &write_lock {
        Some(lock) => super::push_locked(
            conn,
            env,
            PushRequest {
                revisions: vec![snapshot.revision.clone()],
                confirm: request.confirm,
            },
            lock,
        )?,
        None => super::push(
            conn,
            env,
            PushRequest {
                revisions: vec![snapshot.revision.clone()],
                confirm: request.confirm,
            },
        )?,
    };
    if request.confirm {
        let lock = write_lock
            .as_ref()
            .context("confirmed metadata snapshot requires a cloud write lock")?;
        cloud::validate_library_write_locked(env.backend, &env.key, None)?;
        lock.ensure_held()?;
        let encrypted = cloud::encrypt(&bytes, &env.key, &key)?;
        lock.ensure_held()?;
        if !env.backend.put_if_absent(&key, &encrypted)? {
            read(env, &id)?;
        }
    }
    Ok(json!({"snapshot":id,"metadata":snapshot,"content":content,"confirmed":request.confirm}))
}

pub(super) fn list(env: &ReplicaEnv<'_>) -> Result<Value> {
    let mut snapshots = Vec::new();
    let mut objects = env.backend.list(PREFIX)?;
    objects.sort_by(|a, b| a.key.cmp(&b.key));
    for object in objects.iter().take(super::MAX_LIST_OBJECTS) {
        let id = object
            .key
            .strip_prefix(PREFIX)
            .and_then(|s| s.strip_suffix(".enc"))
            .context("invalid metadata object name")?;
        let data = read(env, id)?;
        snapshots.push(json!({"snapshot":id,"revision":data.revision,"views":data.views,"checkpoints":data.checkpoints,"marks":data.marks.len()}));
    }
    Ok(json!({"snapshots":snapshots,"truncated":objects.len()>super::MAX_LIST_OBJECTS}))
}

pub(super) fn restore(conn: &Connection, env: &ReplicaEnv<'_>, request: Restore) -> Result<Value> {
    let data = read(env, &request.snapshot)?;
    let revision = &data.revision;
    if !request.apply {
        return Ok(json!({"metadata":data,"applied":false}));
    }
    super::pull(
        conn,
        env,
        PullRequest {
            revisions: vec![revision.clone()],
        },
    )?;
    let count = store::items(conn, revision)?.len();
    let tx = conn.unchecked_transaction()?;
    let mut restored = 0;
    for (kind, names) in [("view", &data.views), ("checkpoint", &data.checkpoints)] {
        for original in names {
            let name = format!("{}{original}", request.prefix);
            ensure!(
                !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control),
                "invalid restored {kind} name"
            );
            let sql = if kind == "view" {
                "SELECT revision FROM studio.heads JOIN studio.timeline USING(name,position) WHERE name=?1"
            } else {
                "SELECT revision FROM studio.checkpoints WHERE name=?1"
            };
            let current: Option<String> = tx.query_row(sql, [&name], |r| r.get(0)).optional()?;
            if let Some(current) = current {
                ensure!(
                    current == *revision,
                    "{kind} `{name}` already points elsewhere; use a different prefix"
                );
                continue;
            }
            if kind == "view" {
                store::set_head(&tx, &name, None, Some(revision), "replica_restore")?;
            } else {
                tx.execute(
                    "INSERT INTO studio.checkpoints VALUES (?1,?2)",
                    params![name, revision],
                )?;
            }
            restored += 1;
        }
    }
    for mark in &data.marks {
        ensure!(
            mark.index > 0
                && mark.index as usize <= count
                && matches!(mark.kind.as_str(), "pin" | "comment" | "bookmark" | "fold"),
            "invalid snapshot annotation"
        );
        let changed = tx.execute(
            "INSERT INTO studio.marks VALUES (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
            params![revision, mark.index, mark.kind, mark.label],
        )?;
        if changed == 0 {
            let same: bool = tx.query_row(
                "SELECT label=?4 FROM studio.marks WHERE revision=?1 AND position=?2 AND kind=?3",
                params![revision, mark.index, mark.kind, mark.label],
                |r| r.get(0),
            )?;
            ensure!(
                same,
                "local annotation differs at {}; resolve it before restoring",
                mark.index
            );
        }
        restored += changed;
    }
    tx.commit().context("restore snapshot metadata")?;
    Ok(json!({"revision":revision,"applied":true,"restored":restored}))
}
