//! Persistence helpers for cross-device library organization sync.
//!
//! The cross-device merge engine lives in `studio::replica::org`; this module
//! keeps the SQLite details and validation inside the library so applying a
//! remote collection uses the same name, description, and rule checks as the
//! local `collection_*` operations.

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use super::collections::{validate_description, validate_name, validate_rules_for_sync};
use super::state::{set_state, state_of};
use super::{ensure_schema, schema_ready};
use crate::archive::store::{self, LibraryState};

pub(crate) struct OrgCollection {
    pub id: String,
    pub name: String,
    pub description: String,
    pub rules: Vec<Value>,
    pub members: Vec<String>,
}

pub(crate) struct OrgLibrarySnapshot {
    pub states: Vec<(String, String)>,
    pub collections: Vec<OrgCollection>,
}

pub(crate) struct ValidatedCollection {
    pub name: String,
    pub description: String,
    pub rules_payloads: Vec<String>,
    pub rules_values: Vec<Value>,
}

pub(crate) enum CollectionApply {
    Applied(bool),
    NameCollision {
        existing_id: String,
        existing_name: String,
    },
}

pub(crate) fn snapshot(conn: &Connection) -> Result<OrgLibrarySnapshot> {
    if !schema_ready(conn)? {
        return Ok(OrgLibrarySnapshot {
            states: Vec::new(),
            collections: Vec::new(),
        });
    }
    let states = {
        let mut stmt = conn
            .prepare("SELECT session_id, state FROM studio_library_state ORDER BY session_id")
            .context("failed to prepare the library state snapshot")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .context("failed to read the library state snapshot")?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("failed to read a library state snapshot row")?
    };
    let ids = {
        let mut stmt = conn
            .prepare("SELECT id FROM studio_collections ORDER BY id")
            .context("failed to prepare the collection snapshot")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .context("failed to read the collection snapshot")?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("failed to read a collection snapshot row")?
    };
    let mut collections = Vec::with_capacity(ids.len());
    for id in ids {
        let (name, description): (String, String) = conn
            .query_row(
                "SELECT name, description FROM studio_collections WHERE id = ?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .with_context(|| format!("collection `{id}` disappeared during snapshot"))?;
        let rules =
            {
                let mut stmt = conn
                    .prepare(
                        "SELECT payload FROM studio_collection_rules
                     WHERE collection_id = ?1 ORDER BY position",
                    )
                    .context("failed to prepare the collection rule snapshot")?;
                let rows = stmt
                    .query_map([&id], |row| row.get::<_, String>(0))
                    .context("failed to read the collection rule snapshot")?;
                let mut rules = Vec::new();
                for payload in rows {
                    let payload =
                        payload.with_context(|| format!("failed to read a rule for `{id}`"))?;
                    rules.push(serde_json::from_str::<Value>(&payload).with_context(|| {
                        format!("collection `{id}` holds an invalid stored rule")
                    })?);
                }
                rules
            };
        let members = {
            let mut stmt = conn
                .prepare(
                    "SELECT session_id FROM studio_collection_sessions
                     WHERE collection_id = ?1 ORDER BY session_id",
                )
                .context("failed to prepare the collection member snapshot")?;
            let rows = stmt
                .query_map([&id], |row| row.get::<_, String>(0))
                .context("failed to read the collection member snapshot")?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .with_context(|| format!("failed to read members of collection `{id}`"))?
        };
        collections.push(OrgCollection {
            id,
            name,
            description,
            rules,
            members,
        });
    }
    Ok(OrgLibrarySnapshot {
        states,
        collections,
    })
}

pub(crate) fn validate_collection(
    name: &str,
    description: &str,
    rules: &[Value],
) -> Result<ValidatedCollection> {
    let name = validate_name(name)?;
    let description = validate_description(description.to_string())?;
    let rules_payloads = validate_rules_for_sync(rules)?;
    let rules_values = rules_payloads
        .iter()
        .map(|payload| {
            serde_json::from_str::<Value>(payload)
                .context("canonical collection rule did not round-trip as JSON")
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ValidatedCollection {
        name,
        description,
        rules_payloads,
        rules_values,
    })
}

fn replace_rules(conn: &Connection, id: &str, payloads: &[String]) -> Result<()> {
    conn.execute(
        "DELETE FROM studio_collection_rules WHERE collection_id = ?1",
        [id],
    )
    .context("failed to replace collection rules")?;
    for (position, payload) in payloads.iter().enumerate() {
        conn.execute(
            "INSERT INTO studio_collection_rules (collection_id, position, payload)
             VALUES (?1, ?2, ?3)",
            params![id, position as i64, payload],
        )
        .context("failed to store a collection rule")?;
    }
    Ok(())
}

pub(crate) fn apply_collection(
    conn: &Connection,
    id: &str,
    name: &str,
    description: &str,
    rules: &[Value],
) -> Result<CollectionApply> {
    ensure_schema(conn)?;
    let validated = validate_collection(name, description, rules)?;
    let name_key = validated.name.to_lowercase();
    let collision: Option<(String, String)> = conn
        .query_row(
            "SELECT id, name FROM studio_collections WHERE name_key = ?1 AND id <> ?2",
            params![name_key.as_str(), id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .context("failed to check collection name uniqueness")?;
    if let Some((existing_id, existing_name)) = collision {
        return Ok(CollectionApply::NameCollision {
            existing_id,
            existing_name,
        });
    }
    let existing: Option<(String, String)> = conn
        .query_row(
            "SELECT name, description FROM studio_collections WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .context("failed to read the existing collection")?;
    match existing {
        Some((old_name, old_description)) => {
            let old_payloads = {
                let mut stmt = conn
                    .prepare(
                        "SELECT payload FROM studio_collection_rules
                         WHERE collection_id = ?1 ORDER BY position",
                    )
                    .context("failed to prepare the stored collection rules")?;
                let rows = stmt
                    .query_map([id], |row| row.get::<_, String>(0))
                    .context("failed to read the stored collection rules")?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            if old_name == validated.name
                && old_description == validated.description
                && old_payloads == validated.rules_payloads
            {
                return Ok(CollectionApply::Applied(false));
            }
            conn.execute(
                "UPDATE studio_collections
                 SET name = ?2, name_key = ?3, description = ?4,
                     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE id = ?1",
                params![
                    id,
                    validated.name.as_str(),
                    name_key.as_str(),
                    validated.description.as_str()
                ],
            )
            .context("failed to update the synced collection")?;
            replace_rules(conn, id, &validated.rules_payloads)?;
            Ok(CollectionApply::Applied(true))
        }
        None => {
            conn.execute(
                "INSERT INTO studio_collections (id, name, name_key, description)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    id,
                    validated.name.as_str(),
                    name_key.as_str(),
                    validated.description.as_str()
                ],
            )
            .context("failed to insert the synced collection")?;
            replace_rules(conn, id, &validated.rules_payloads)?;
            Ok(CollectionApply::Applied(true))
        }
    }
}

pub(crate) fn delete_collection(conn: &Connection, id: &str) -> Result<bool> {
    ensure_schema(conn)?;
    conn.execute(
        "DELETE FROM studio_collection_rules WHERE collection_id = ?1",
        [id],
    )
    .context("failed to delete the synced collection rules")?;
    conn.execute(
        "DELETE FROM studio_collection_sessions WHERE collection_id = ?1",
        [id],
    )
    .context("failed to delete the synced collection memberships")?;
    let removed = conn
        .execute("DELETE FROM studio_collections WHERE id = ?1", [id])
        .context("failed to delete the synced collection")?;
    Ok(removed > 0)
}

pub(crate) fn collection_exists(conn: &Connection, id: &str) -> Result<bool> {
    if !schema_ready(conn)? {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM studio_collections WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )
    .context("failed to check whether a collection exists")
}

pub(crate) fn apply_member(
    conn: &Connection,
    collection_id: &str,
    session_id: &str,
    add: bool,
) -> Result<bool> {
    ensure_schema(conn)?;
    if add {
        if !collection_exists(conn, collection_id)? {
            return Ok(false);
        }
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO studio_collection_sessions
                 (collection_id, session_id) VALUES (?1, ?2)",
                params![collection_id, session_id],
            )
            .context("failed to add a synced collection member")?;
        Ok(changed > 0)
    } else {
        let changed = conn
            .execute(
                "DELETE FROM studio_collection_sessions
                 WHERE collection_id = ?1 AND session_id = ?2",
                params![collection_id, session_id],
            )
            .context("failed to remove a synced collection member")?;
        Ok(changed > 0)
    }
}

pub(crate) fn apply_state(
    conn: &Connection,
    session_id: &str,
    state: Option<&str>,
) -> Result<bool> {
    ensure_schema(conn)?;
    let target = match state {
        None | Some("active") => LibraryState::Active,
        Some("archived") => LibraryState::Archived,
        Some("trashed") => LibraryState::Trashed,
        Some(other) => bail!("unknown library state `{other}`; expected archived or trashed"),
    };
    let current = state_of(conn, session_id)?;
    if current == target {
        return Ok(false);
    }
    set_state(conn, session_id, target)?;
    if store::session_row_by_global_id(conn, session_id)?.is_some() {
        store::bump_search_revision_for_global_id(conn, session_id)?;
    }
    Ok(true)
}
