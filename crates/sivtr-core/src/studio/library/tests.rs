//! Behavioral tests for L01/L02: default filtering, bulk atomicity, undo,
//! smart conditions, rule conflicts, multi-membership, and validation.

use std::path::Path;

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::archive::ops::{session_list_filtered_with_conn, SessionListFilter};
use crate::archive::store::{self, LibraryVisibility, SessionUpsert};
use crate::archive::web::{self, WebSessionQuery};

use super::execute;

fn setup() -> Connection {
    let conn = Connection::open_in_memory().expect("open in-memory archive");
    crate::archive::schema::init_schema(&conn).expect("init archive schema");
    conn
}

fn call(conn: &Connection, request: Value) -> Value {
    execute(conn, request).expect("library request should succeed")
}

fn failure(conn: &Connection, request: Value) -> String {
    format!(
        "{:#}",
        execute(conn, request).expect_err("library request should fail")
    )
}

fn number(value: &Value) -> u64 {
    value.as_u64().expect("expected an unsigned number")
}

fn numbers(value: &Value) -> Vec<u64> {
    value
        .as_array()
        .expect("expected an array")
        .iter()
        .map(number)
        .collect()
}

fn seed(
    conn: &Connection,
    provider: &str,
    session: &str,
    cwd: &str,
    records: usize,
    ended_at: Option<&str>,
    cloud_backed: bool,
) -> String {
    let mut records: Vec<crate::record::WorkRecord> = (1..=records)
        .map(|index| crate::test_fixtures::terminal_record(session, index, "cmd", "out"))
        .collect();
    if let Some(ended_at) = ended_at {
        for record in &mut records {
            record.time.ended_at = Some(ended_at.to_string());
        }
    }
    store::upsert_session(
        conn,
        &SessionUpsert {
            provider,
            session_id: session,
            source_path: Path::new(&format!("/repo/{provider}/{session}.jsonl")),
            cwd: Some(cwd),
            workspace_key: "repo-key",
            title: Some(session),
            stamp: (1, 0, 0),
            fingerprint: 0,
            records: &records,
            usage_events: &[],
        },
    )
    .expect("seed session");
    if cloud_backed {
        let global_id = crate::record::global_session_id_for(provider, session);
        conn.execute(
            "UPDATE sessions SET cloud_backed = 1 WHERE global_id = ?1",
            [global_id.as_str()],
        )
        .expect("mark the session cloud backed");
    }
    format!("{provider}/{session}")
}

fn default_list(conn: &Connection) -> Vec<crate::archive::ops::SessionListEntry> {
    session_list_filtered_with_conn(
        conn,
        SessionListFilter {
            limit: 50,
            ..SessionListFilter::default()
        },
    )
    .expect("list sessions with the default filter")
}

#[test]
fn bulk_archive_is_hidden_by_default_and_undo_restores_every_session() {
    let conn = setup();
    for session in ["alpha", "beta", "gamma"] {
        seed(&conn, "terminal", session, "/repo", 1, None, false);
    }

    let archived = call(
        &conn,
        json!({
            "op": "library_archive",
            "sessions": ["terminal/alpha", "terminal/beta"],
        }),
    );
    assert_eq!(archived["changed"].as_array().expect("changed").len(), 2);
    let audit = archived["audit"].as_i64().expect("audit id");
    assert!(audit > 0);

    let visible = default_list(&conn);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].session_id, "gamma");
    let web_page = web::sessions(&conn, &WebSessionQuery::default()).expect("web sessions");
    assert_eq!(web_page.total, 1);
    assert_eq!(web_page.workspaces.len(), 1);
    assert_eq!(web_page.providers.len(), 1);

    let archived_page = call(&conn, json!({ "op": "library_list", "state": "archived" }));
    assert_eq!(number(&archived_page["total"]), 2);
    assert_eq!(number(&archived_page["counts"]["active"]), 1);
    assert_eq!(number(&archived_page["counts"]["archived"]), 2);

    let browse = store::list_workspace_sessions(&conn, &["terminal"], None, None)
        .expect("list workspace sessions");
    assert_eq!(browse.len(), 1, "the browse source hides archived sessions");
    let (recent, _) = store::list_recent_records(
        &conn,
        &["terminal"],
        None,
        &crate::search::RecordWindow::new(10),
        store::BlobMode::Light,
    )
    .expect("list recent records");
    assert_eq!(
        recent.len(),
        1,
        "the recency window hides archived sessions"
    );

    let undone = call(&conn, json!({ "op": "library_undo", "id": audit }));
    assert_eq!(undone["restored"].as_array().expect("restored").len(), 2);
    assert_eq!(default_list(&conn).len(), 3);
    let web_page = web::sessions(&conn, &WebSessionQuery::default()).expect("web sessions");
    assert_eq!(web_page.total, 3);

    let history = call(&conn, json!({ "op": "library_history" }));
    let entry = &history["entries"].as_array().expect("history")[0];
    assert_eq!(entry["op"], "archive");
    assert!(entry["undone_at"].is_string());
}

#[test]
fn bulk_state_change_is_atomic_and_offload_is_not_a_library_state() {
    let conn = setup();
    seed(&conn, "terminal", "alpha", "/repo", 1, None, false);

    let error = failure(
        &conn,
        json!({
            "op": "library_trash",
            "sessions": ["terminal/alpha", "terminal/missing"],
        }),
    );
    assert!(error.contains("was not found"), "{error}");
    let listed = call(&conn, json!({ "op": "library_list" }));
    assert_eq!(number(&listed["total"]), 1, "a failed batch must not write");

    conn.execute(
        "INSERT INTO offloaded_sessions (provider, session_id, source_path, title, size_bytes)
         VALUES ('terminal', 'cloudy', '/repo/cloudy.jsonl', 'cloudy', 10)",
        [],
    )
    .expect("seed offloaded tombstone");
    let error = failure(
        &conn,
        json!({ "op": "library_archive", "sessions": ["terminal/cloudy"] }),
    );
    assert!(error.contains("offloaded"), "{error}");

    seed(&conn, "terminal", "gone", "/repo", 1, None, false);
    store::ignore_session(&conn, "terminal", "gone", "/repo/gone.jsonl", (1, 0, 0), 0)
        .expect("ignore session");
    store::delete_local_session(&conn, "terminal", "gone").expect("delete local row");
    let error = failure(
        &conn,
        json!({ "op": "library_archive", "sessions": ["terminal/gone"] }),
    );
    assert!(error.contains("ignored"), "{error}");

    let error = failure(
        &conn,
        json!({ "op": "library_purge", "sessions": ["terminal/alpha"] }),
    );
    assert!(error.contains("reversible"), "{error}");
}

#[test]
fn trash_restore_and_undo_conflicts_keep_the_newer_state() {
    let conn = setup();
    seed(&conn, "terminal", "alpha", "/repo", 1, None, false);

    let archived = call(
        &conn,
        json!({ "op": "library_archive", "sessions": ["terminal/alpha"] }),
    );
    let archive_audit = archived["audit"].as_i64().expect("archive audit");
    let trashed = call(
        &conn,
        json!({ "op": "library_trash", "sessions": ["terminal/alpha"] }),
    );
    assert_eq!(trashed["state"], "trashed");

    let error = failure(&conn, json!({ "op": "library_undo", "id": archive_audit }));
    assert!(error.contains("expected `archived`"), "{error}");
    let trash_page = call(&conn, json!({ "op": "library_list", "state": "trashed" }));
    assert_eq!(number(&trash_page["total"]), 1, "a conflict must not write");

    let restored = call(
        &conn,
        json!({ "op": "library_restore", "sessions": ["terminal/alpha"] }),
    );
    assert_eq!(restored["state"], "active");
    let active = call(&conn, json!({ "op": "library_list", "state": "active" }));
    assert_eq!(number(&active["total"]), 1);
    let trashed = call(&conn, json!({ "op": "library_list", "state": "trashed" }));
    assert_eq!(number(&trashed["total"]), 0);

    let error = failure(&conn, json!({ "op": "library_undo", "id": archive_audit }));
    assert!(error.contains("expected `trashed`") || error.contains("expected `archived`"));
    let error = failure(&conn, json!({ "op": "library_undo", "id": 9999 }));
    assert!(error.contains("was not found"), "{error}");
}

/// The ranked-query cache keys on the postings revision, so a library state
/// change must move that revision or the cache would keep serving the hidden
/// session. The filler window and raw record reads must follow the same rule.
#[test]
fn ranked_search_filters_library_states_and_invalidates_its_cache() {
    let conn = setup();
    for session in ["alpha", "beta", "gamma"] {
        seed(&conn, "terminal", session, "/repo", 1, None, false);
    }
    let reference = |session: &str| crate::record::WorkRef::terminal(session, 1).to_string();
    let ranked = || {
        crate::search::indexed::rank(&conn, &["terminal"], None, "out", 10)
            .expect("rank terminal records")
            .into_iter()
            .map(|hit| hit.reference.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ranked().len(),
        3,
        "an untouched library keeps every session"
    );

    let archive_audit = call(
        &conn,
        json!({ "op": "library_archive", "sessions": ["terminal/alpha"] }),
    )["audit"]
        .as_i64()
        .expect("archive audit id");
    let after_archive = ranked();
    assert!(
        !after_archive.contains(&reference("alpha")),
        "a warm ranked cache must not outlive the archive state"
    );
    assert!(after_archive.contains(&reference("beta")));

    call(
        &conn,
        json!({ "op": "library_trash", "sessions": ["terminal/beta"] }),
    );
    let after_trash = ranked();
    assert!(!after_trash.contains(&reference("beta")));
    assert_eq!(after_trash.len(), 1, "trash is hidden like archive");
    let filler = store::list_scope_record_ids(
        &conn,
        &["terminal"],
        None,
        10,
        &std::collections::HashSet::new(),
    )
    .expect("list the relevance filler");
    assert_eq!(filler.len(), 1, "filler pages follow the same visibility");
    let raw = store::load_records_by_key(&conn, "terminal", "beta", store::BlobMode::Full)
        .expect("read raw records")
        .expect("a trashed session keeps its records");
    assert_eq!(raw.len(), 1, "library states never delete raw data");

    call(&conn, json!({ "op": "library_undo", "id": archive_audit }));
    let restored = ranked();
    assert!(
        restored.contains(&reference("alpha")),
        "restore must invalidate the cached exclusion"
    );
    assert_eq!(restored.len(), 2);
}

/// Web search and its page offsets default to the active view; archived and
/// trashed sessions stay reachable only through an explicit library state.
#[test]
fn web_session_search_and_pages_hide_library_states() {
    let conn = setup();
    for session in ["alpha", "beta", "gamma"] {
        seed(&conn, "terminal", session, "/repo", 1, None, false);
    }
    call(
        &conn,
        json!({ "op": "library_archive", "sessions": ["terminal/alpha"] }),
    );
    call(
        &conn,
        json!({ "op": "library_trash", "sessions": ["terminal/beta"] }),
    );

    let search = |state: Option<LibraryVisibility>| {
        web::sessions(
            &conn,
            &WebSessionQuery {
                query: Some("alpha".into()),
                state,
                ..WebSessionQuery::default()
            },
        )
        .expect("search the web session listing")
    };
    assert_eq!(search(None).total, 0, "archived is not a default match");
    assert_eq!(search(Some(LibraryVisibility::Archived)).total, 1);

    let first = web::sessions(
        &conn,
        &WebSessionQuery {
            limit: 1,
            ..WebSessionQuery::default()
        },
    )
    .expect("first web page");
    assert_eq!(first.total, 1);
    assert_eq!(first.rows[0].session_id, "gamma");
    let second = web::sessions(
        &conn,
        &WebSessionQuery {
            offset: 1,
            limit: 1,
            ..WebSessionQuery::default()
        },
    )
    .expect("second web page");
    assert!(
        second.rows.is_empty(),
        "hidden sessions must not reappear through an offset"
    );
}

#[test]
fn library_list_accepts_each_state_and_clears_an_empty_query() {
    let conn = setup();
    for session in ["alpha", "beta", "gamma"] {
        seed(&conn, "terminal", session, "/repo", 1, None, false);
    }
    call(
        &conn,
        json!({ "op": "library_archive", "sessions": ["terminal/alpha"] }),
    );
    call(
        &conn,
        json!({ "op": "library_trash", "sessions": ["terminal/beta"] }),
    );

    let active = call(
        &conn,
        json!({ "op": "library_list", "state": "active", "query": "gamma" }),
    );
    assert_eq!(number(&active["total"]), 1);
    assert_eq!(active["items"][0]["session_id"], "gamma");
    let archived = call(&conn, json!({ "op": "library_list", "state": "archived" }));
    assert_eq!(number(&archived["total"]), 1);
    assert_eq!(archived["items"][0]["session_id"], "alpha");
    assert_eq!(archived["items"][0]["state"], "archived");
    let trashed = call(&conn, json!({ "op": "library_list", "state": "trashed" }));
    assert_eq!(number(&trashed["total"]), 1);
    assert_eq!(trashed["items"][0]["session_id"], "beta");
    assert_eq!(trashed["items"][0]["state"], "trashed");
    let all = call(&conn, json!({ "op": "library_list", "state": "all" }));
    assert_eq!(number(&all["total"]), 3);

    // Clearing the search box sends an empty query and must list everything
    // in the selected state instead of failing validation.
    let cleared = call(
        &conn,
        json!({ "op": "library_list", "state": "all", "query": "   " }),
    );
    assert_eq!(number(&cleared["total"]), 3);
    let cleared_active = call(
        &conn,
        json!({ "op": "library_list", "state": "active", "query": "" }),
    );
    assert_eq!(number(&cleared_active["total"]), 1);
    assert_eq!(cleared_active["items"][0]["session_id"], "gamma");
}

#[test]
fn smart_conditions_are_anded_and_exclusions_explain_conflicts() {
    let conn = setup();
    seed(
        &conn,
        "terminal",
        "alpha",
        "/Repo",
        3,
        Some("2026-01-02T10:00:00Z"),
        true,
    );
    seed(
        &conn,
        "terminal",
        "beta",
        "/Repo",
        1,
        Some("2026-01-02T10:00:00Z"),
        true,
    );
    seed(
        &conn,
        "codex",
        "gamma",
        "/Other",
        3,
        Some("2026-01-02T10:00:00Z"),
        false,
    );
    store::add_session_tag(&conn, "terminal", "alpha", "review").expect("tag alpha");
    store::add_session_tag(&conn, "codex", "gamma", "secret").expect("tag gamma");

    let created = call(
        &conn,
        json!({
            "op": "collection_create",
            "name": "Research",
            "rules": [
                { "effect": "include", "field": "provider", "op": "eq", "value": "terminal" },
                { "effect": "include", "field": "workspace", "op": "eq", "value": "/Repo" },
                { "effect": "include", "field": "record_count", "op": "gte", "value": 2 },
                { "effect": "include", "field": "sync", "op": "eq", "value": "cloud" },
                { "effect": "include", "field": "date", "op": "after", "value": "2026-01-01" },
                { "effect": "include", "field": "tag", "op": "has", "value": "review" },
                { "effect": "exclude", "field": "tag", "op": "has", "value": "secret" }
            ]
        }),
    );
    let id = created["collection"]["id"].as_str().expect("collection id");
    assert_eq!(
        created["collection"]["rules"]
            .as_array()
            .expect("rules")
            .len(),
        7
    );

    let members = call(
        &conn,
        json!({ "op": "collection_members", "collection": "research" }),
    );
    assert_eq!(number(&members["total"]), 1, "{members}");
    assert_eq!(members["items"][0]["session"], "terminal/alpha");

    let beta = call(
        &conn,
        json!({ "op": "collection_explain", "collection": id, "session": "terminal/beta" }),
    );
    assert_eq!(beta["membership"]["member"], false);
    assert_eq!(
        numbers(&beta["membership"]["matched_includes"]),
        vec![0, 1, 3, 4]
    );
    assert_eq!(
        numbers(&beta["membership"]["unmatched_includes"]),
        vec![2, 5]
    );
    assert!(
        beta["membership"]["reason"]
            .as_str()
            .expect("reason")
            .contains("not all include rules matched"),
        "{beta}"
    );

    call(
        &conn,
        json!({
            "op": "collection_add",
            "collection": id,
            "sessions": ["codex/gamma"],
        }),
    );
    let gamma = call(
        &conn,
        json!({ "op": "collection_explain", "collection": id, "session": "codex/gamma" }),
    );
    assert_eq!(gamma["membership"]["explicit"], true);
    assert_eq!(gamma["membership"]["member"], false);
    assert_eq!(numbers(&gamma["membership"]["matched_excludes"]), vec![6]);
    assert!(
        gamma["membership"]["reason"]
            .as_str()
            .expect("reason")
            .contains("excluded the session"),
        "{gamma}"
    );

    let filtered = call(
        &conn,
        json!({ "op": "library_list", "collection": "Research" }),
    );
    assert_eq!(number(&filtered["total"]), 1);
    assert_eq!(filtered["items"][0]["session"], "terminal/alpha");
    assert_eq!(filtered["items"][0]["collections"][0], "Research");
}

#[test]
fn explicit_membership_is_shared_across_multiple_collections() {
    let conn = setup();
    seed(&conn, "terminal", "alpha", "/repo", 1, None, false);
    for name in ["One", "Two"] {
        call(&conn, json!({ "op": "collection_create", "name": name }));
    }
    for name in ["One", "Two"] {
        let added = call(
            &conn,
            json!({
                "op": "collection_add",
                "collection": name,
                "sessions": ["terminal/alpha"],
            }),
        );
        assert_eq!(number(&added["added"]), 1);
    }

    let memberships = call(
        &conn,
        json!({ "op": "collection_for_session", "session": "terminal/alpha" }),
    );
    let collections = memberships["collections"].as_array().expect("collections");
    assert_eq!(collections.len(), 2);
    assert!(collections
        .iter()
        .all(|collection| collection["membership"]["member"] == true));

    let listed = call(&conn, json!({ "op": "library_list" }));
    let names = listed["items"][0]["collections"]
        .as_array()
        .expect("collection names");
    assert_eq!(names.len(), 2);

    call(
        &conn,
        json!({
            "op": "collection_remove",
            "collection": "One",
            "sessions": ["terminal/alpha"],
        }),
    );
    let memberships = call(
        &conn,
        json!({ "op": "collection_for_session", "session": "terminal/alpha" }),
    );
    let collections = memberships["collections"].as_array().expect("collections");
    let one = collections
        .iter()
        .find(|collection| collection["name"] == "One")
        .expect("One");
    let two = collections
        .iter()
        .find(|collection| collection["name"] == "Two")
        .expect("Two");
    assert_eq!(one["membership"]["member"], false);
    assert_eq!(two["membership"]["member"], true);
}

#[test]
fn requests_reject_unknown_operations_fields_and_out_of_range_values() {
    let conn = setup();
    seed(&conn, "terminal", "alpha", "/repo", 1, None, false);

    let error = failure(&conn, json!({ "op": "library_unknown" }));
    assert!(error.contains("unknown studio library op"), "{error}");

    let error = failure(
        &conn,
        json!({
            "op": "library_archive",
            "sessions": ["terminal/alpha"],
            "extra": true,
        }),
    );
    assert!(
        error.contains("invalid `library_archive` request"),
        "{error}"
    );

    let error = failure(&conn, json!({ "op": "library_archive", "sessions": [] }));
    assert!(error.contains("at least one"), "{error}");

    let error = failure(&conn, json!({ "op": "library_list", "state": "deleted" }));
    assert!(error.contains("invalid `library_list` request"), "{error}");

    let error = failure(&conn, json!({ "op": "library_list", "limit": 1001 }));
    assert!(error.contains("at most 1000"), "{error}");

    let error = failure(
        &conn,
        json!({
            "op": "collection_create",
            "name": "Bad",
            "rules": [{ "field": "provider", "op": "has", "value": "terminal" }],
        }),
    );
    assert!(error.contains("does not support op"), "{error}");

    let error = failure(
        &conn,
        json!({
            "op": "collection_create",
            "name": "Global",
            "rules": [{
                "field": "provider",
                "op": "eq",
                "value": "terminal",
                "scope": "global"
            }],
        }),
    );
    assert!(
        error.contains("invalid `collection_create` request"),
        "{error}"
    );

    let error = failure(
        &conn,
        json!({
            "op": "collection_create",
            "name": "Offloaded",
            "rules": [{ "field": "sync", "op": "eq", "value": "offloaded" }],
        }),
    );
    assert!(error.contains("offloaded"), "{error}");

    let error = failure(&conn, json!({ "op": "library_offload" }));
    assert!(error.contains("cloud operation"), "{error}");
    let error = failure(&conn, json!({ "op": "library_ignore" }));
    assert!(error.contains("forget"), "{error}");
}

#[test]
fn retention_skips_archived_and_trashed_sessions() {
    let conn = setup();
    seed(
        &conn,
        "terminal",
        "old",
        "/repo",
        1,
        Some("2020-01-01T00:00:00Z"),
        false,
    );
    call(
        &conn,
        json!({ "op": "library_archive", "sessions": ["terminal/old"] }),
    );
    let report = crate::archive::ops::session_prune_with_conn(&conn, 1, true, false)
        .expect("prune old sessions");
    assert_eq!(report.candidates, 0);
    assert_eq!(report.removed, 0);
    assert!(
        store::session_row_by_key(&conn, "terminal", "old")
            .expect("read archived row")
            .is_some(),
        "retention must not forget an archived session"
    );
}

#[test]
fn read_only_connections_can_list_without_creating_tables() {
    let directory = tempfile::tempdir().expect("create temp dir");
    let path = directory.path().join("archive.db");
    {
        let conn = Connection::open(&path).expect("open file archive");
        crate::archive::schema::init_schema(&conn).expect("init archive schema");
        seed(&conn, "terminal", "alpha", "/repo", 1, None, false);
        call(
            &conn,
            json!({ "op": "library_trash", "sessions": ["terminal/alpha"] }),
        );
    }
    let conn = crate::archive::schema::open_read_only_at(&path).expect("open read-only archive");
    let active = call(&conn, json!({ "op": "library_list" }));
    assert_eq!(number(&active["total"]), 0);
    let trashed = call(&conn, json!({ "op": "library_list", "state": "trashed" }));
    assert_eq!(number(&trashed["total"]), 1);
    let collections = call(&conn, json!({ "op": "collection_list" }));
    assert!(collections["collections"]
        .as_array()
        .expect("collections")
        .is_empty());
    assert!(
        execute(
            &conn,
            json!({ "op": "library_restore", "sessions": ["terminal/alpha"] })
        )
        .is_err(),
        "a read-only connection must not write a library state"
    );
}

#[test]
fn collection_update_replaces_rules_atomically() {
    let conn = setup();
    seed(&conn, "terminal", "alpha", "/repo", 1, None, false);
    seed(&conn, "codex", "beta", "/repo", 1, None, false);
    call(
        &conn,
        json!({
            "op": "collection_create",
            "name": "Providers",
            "rules": [{ "field": "provider", "op": "eq", "value": "terminal" }],
        }),
    );
    let members = call(
        &conn,
        json!({ "op": "collection_members", "collection": "Providers" }),
    );
    assert_eq!(number(&members["total"]), 1);
    assert_eq!(members["items"][0]["session"], "terminal/alpha");

    let updated = call(
        &conn,
        json!({
            "op": "collection_update",
            "collection": "Providers",
            "rules": [{ "field": "provider", "op": "eq", "value": "codex" }],
        }),
    );
    assert_eq!(updated["collection"]["rules"][0]["value"], "codex");
    let members = call(
        &conn,
        json!({ "op": "collection_members", "collection": "Providers" }),
    );
    assert_eq!(number(&members["total"]), 1);
    assert_eq!(members["items"][0]["session"], "codex/beta");

    let error = failure(
        &conn,
        json!({
            "op": "collection_update",
            "collection": "Providers",
            "rules": [{ "field": "provider", "op": "has", "value": "codex" }],
        }),
    );
    assert!(error.contains("does not support op"), "{error}");
    let members = call(
        &conn,
        json!({ "op": "collection_members", "collection": "Providers" }),
    );
    assert_eq!(members["items"][0]["session"], "codex/beta");
}

#[test]
fn collection_names_are_unique_and_deletion_removes_memberships() {
    let conn = setup();
    seed(&conn, "terminal", "alpha", "/repo", 1, None, false);
    call(
        &conn,
        json!({ "op": "collection_create", "name": "Research" }),
    );
    let error = failure(
        &conn,
        json!({ "op": "collection_create", "name": " research " }),
    );
    assert!(error.contains("already in use"), "{error}");

    call(
        &conn,
        json!({
            "op": "collection_add",
            "collection": "Research",
            "sessions": ["terminal/alpha"],
        }),
    );
    let deleted = call(
        &conn,
        json!({ "op": "collection_delete", "collection": "Research" }),
    );
    assert_eq!(deleted["deleted"], true);
    let listed = call(&conn, json!({ "op": "collection_list" }));
    assert!(listed["collections"]
        .as_array()
        .expect("collections")
        .is_empty());
    let orphaned: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM studio_collection_sessions",
            [],
            |row| row.get(0),
        )
        .expect("count memberships");
    assert_eq!(orphaned, 0);
}
