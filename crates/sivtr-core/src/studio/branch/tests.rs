use super::super::{execute, interactive, store};
use crate::archive::{schema, session_store, SessionOrigin};
use crate::record::MessageRole;
use crate::session::{attachment_hash, Session, SessionEvent, SessionId};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

fn seed_messages(conn: &Connection, id: &str, texts: &[&str]) -> String {
    let events = texts
        .iter()
        .enumerate()
        .map(|(index, text)| SessionEvent::Message {
            role: if index % 2 == 0 {
                MessageRole::User
            } else {
                MessageRole::Assistant
            },
            text: (*text).to_string(),
            at: None,
        })
        .collect();
    let mut session =
        Session::from_events(SessionId::new(id).expect("session id"), "claude", events);
    session.source_path = Some(format!("{id}.jsonl"));
    session_store::ingest(conn, &session, None, SessionOrigin::Native)
        .expect("seed session")
        .to_string()
}

fn seed_attached(conn: &Connection, id: &str, bytes: &[u8]) -> String {
    let hash = attachment_hash(bytes);
    let events = vec![
        SessionEvent::Message {
            role: MessageRole::User,
            text: "look at this".into(),
            at: None,
        },
        SessionEvent::Attachment {
            media_type: "image/png".into(),
            name: Some("shot.png".into()),
            at: None,
            hash: hash.clone(),
            bytes: bytes.len() as u64,
        },
    ];
    let mut session =
        Session::from_events(SessionId::new(id).expect("session id"), "claude", events);
    session.source_path = Some(format!("{id}.jsonl"));
    session.attachments.insert(hash, bytes.to_vec());
    session_store::ingest(conn, &session, None, SessionOrigin::Native)
        .expect("seed attached session")
        .to_string()
}

fn db() -> Connection {
    let conn = Connection::open_in_memory().expect("archive");
    schema::init_schema(&conn).expect("schema");
    seed_messages(&conn, "source", &["q1", "a1", "q2", "a2"]);
    execute(&conn, json!({"op": "branch_graph"})).expect("initialize lineage schema");
    conn
}

fn op(conn: &Connection, request: Value) -> Value {
    execute(conn, request.clone())
        .unwrap_or_else(|error| panic!("request {request} failed: {error:#}"))
}

fn capture(conn: &Connection, source: &str) -> String {
    op(conn, json!({"op": "capture", "source": source}))["revision"]
        .as_str()
        .expect("captured revision")
        .to_string()
}

fn count(conn: &Connection, sql: &str, parameter: Option<&str>) -> i64 {
    match parameter {
        Some(parameter) => conn
            .query_row(sql, [parameter], |row| row.get(0))
            .expect("count query"),
        None => conn
            .query_row(sql, [], |row| row.get(0))
            .expect("count query"),
    }
}

fn git_process(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=Sivtr Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0");
    command
}

fn git_ok(root: &Path, arguments: &[&str]) {
    let output = git_process(root)
        .args(arguments)
        .output()
        .expect("run fixture git");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_git_fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let temp = tempfile::TempDir::new().expect("temp dir");
    let repo = temp.path().join("repo");
    fs::create_dir(&repo).expect("repo dir");
    git_ok(&repo, &["init", "-q", "-b", "main"]);
    fs::write(repo.join("README.md"), b"hello\n").expect("initial file");
    git_ok(&repo, &["add", "-A"]);
    git_ok(&repo, &["commit", "-q", "-m", "init"]);
    (temp, repo)
}

#[test]
fn fork_persists_reverse_lineage_and_keeps_single_parent_archive_compat() {
    let conn = db();
    let source = seed_messages(&conn, "other", &["other-1", "other-2"]);
    let first = op(&conn, json!({"op": "capture", "source": "source"}));
    let revision = first["revision"].as_str().expect("revision").to_string();
    let first_source = first["items"][0]["source"]
        .as_str()
        .expect("source")
        .to_string();

    let single = op(&conn, json!({"op": "fork", "revision": revision}));
    let single_branch = single["session_id"]
        .as_str()
        .expect("branch id")
        .to_string();
    assert_eq!(single["sources"], json!([first_source]));
    assert_eq!(
        single["source_revisions"]
            .as_array()
            .expect("source revs")
            .len(),
        1
    );

    let (parent, relation): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT parent_global_id, relation FROM sessions WHERE global_id=?1",
            [&single_branch],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("archive lineage");
    assert_eq!(parent.as_deref(), Some(first_source.as_str()));
    assert_eq!(relation.as_deref(), Some("fork"));
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM studio.branches WHERE session=?1",
            Some(&single_branch)
        ),
        1
    );
    let edge_count: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_edges
             WHERE child_kind='branch' AND child_id=?1 AND parent_kind='revision'
               AND parent_id=?2 AND relation='fork'",
            rusqlite::params![single_branch, revision],
            |row| row.get(0),
        )
        .expect("lineage edge count");
    assert_eq!(edge_count, 1);
    let source_rows: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_sources WHERE owner_kind='branch' AND owner_id=?1",
            [&single_branch],
            |row| row.get(0),
        )
        .expect("branch sources");
    assert_eq!(source_rows, 1);
    let reverse_fork: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_edges
             WHERE child_kind='branch' AND child_id=?1 AND parent_kind='session'
               AND parent_id=?2 AND relation='fork'",
            rusqlite::params![single_branch, first_source],
            |row| row.get(0),
        )
        .expect("reverse parent lookup");
    assert_eq!(reverse_fork, 1);
    let second_single = op(&conn, json!({"op": "fork", "revision": revision}));
    let second_branch = second_single["session_id"]
        .as_str()
        .expect("second branch")
        .to_string();
    assert_ne!(second_branch, single_branch);
    let branch_compare = op(
        &conn,
        json!({
            "op": "branch_compare",
            "left": format!("branch:{single_branch}"),
            "right": format!("branch:{second_branch}")
        }),
    );
    assert_eq!(
        branch_compare["first_fork_point"],
        json!(format!("revision:{revision}"))
    );
    let graph_both = op(&conn, json!({"op": "branch_graph"}));
    for branch in [&single_branch, &second_branch] {
        assert!(graph_both["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .any(|node| {
                node["id"] == format!("branch:{branch}") && node["revision"] == json!(revision)
            }));
    }
    let policy: String = conn
        .query_row(
            "SELECT sync_mode FROM studio.studio_drive_policies WHERE canonical_id=?1",
            [&single_branch],
            |row| row.get(0),
        )
        .expect("branch policy");
    assert_eq!(policy, "local-only");

    let other_revision = capture(&conn, &source);
    let composed = op(
        &conn,
        json!({"op": "compose", "revisions": [revision, other_revision]}),
    );
    let composed_revision = composed["revision"].as_str().expect("composed").to_string();
    let multi = op(&conn, json!({"op": "fork", "revision": composed_revision}));
    let multi_branch = multi["session_id"]
        .as_str()
        .expect("multi branch")
        .to_string();
    assert_eq!(multi["sources"].as_array().expect("sources").len(), 2);
    let multi_parent: Option<String> = conn
        .query_row(
            "SELECT parent_global_id FROM sessions WHERE global_id=?1",
            [&multi_branch],
            |row| row.get(0),
        )
        .expect("multi archive lineage");
    assert_eq!(
        multi_parent, None,
        "multi-source fork has no single archive parent"
    );
    let multi_sources: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_sources WHERE owner_kind='branch' AND owner_id=?1",
            [&multi_branch],
            |row| row.get(0),
        )
        .expect("multi branch sources");
    assert_eq!(multi_sources, 2);
    let reverse: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_sources WHERE owner_kind='branch' AND owner_id=?1 AND source=?2",
            rusqlite::params![multi_branch, source],
            |row| row.get(0),
        )
        .expect("reverse lookup by source");
    assert_eq!(reverse, 1);

    let graph = op(&conn, json!({"op": "branch_graph", "branch": multi_branch}));
    let branch_node = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|node| node["id"] == format!("branch:{multi_branch}"))
        .expect("branch node");
    assert_eq!(branch_node["local_only"], json!(true));
    assert_eq!(branch_node["revision"], json!(composed_revision));
    assert_eq!(
        branch_node["sources"]
            .as_array()
            .expect("node sources")
            .len(),
        2
    );
    let has_revision_edge = graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .any(|edge| {
            edge["from"] == format!("revision:{composed_revision}")
                && edge["to"] == format!("branch:{multi_branch}")
                && edge["relation"] == "fork"
        });
    assert!(has_revision_edge, "{graph}");
    let compare = op(
        &conn,
        json!({
            "op": "branch_compare",
            "left": format!("branch:{multi_branch}"),
            "right": format!("revision:{composed_revision}")
        }),
    );
    assert_eq!(
        compare["first_fork_point"],
        json!(format!("revision:{composed_revision}"))
    );
    assert_eq!(compare["relationship"], json!("right_is_ancestor"));
}

#[test]
fn fork_preserves_attachments_and_rolls_back_lineage_on_failure() {
    let conn = db();
    let attached = seed_attached(&conn, "attached", b"png-bytes");
    let revision = capture(&conn, &attached);
    let branch = op(&conn, json!({"op": "fork", "revision": revision}));
    let branch_id = branch["session_id"].as_str().expect("branch id");
    let loaded =
        session_store::load_with_attachments(&conn, &SessionId::new(branch_id).expect("id"))
            .expect("load branch")
            .expect("branch session");
    let hash = attachment_hash(b"png-bytes");
    assert_eq!(
        loaded.attachments.get(&hash).map(Vec::as_slice),
        Some(&b"png-bytes"[..])
    );

    let fresh = db();
    let revision = capture(&fresh, "source");
    fresh
        .execute_batch(
            "CREATE TRIGGER studio.block_lineage BEFORE INSERT ON lineage_edges
             BEGIN SELECT RAISE(ABORT,'injected lineage failure'); END;",
        )
        .expect("install lineage trigger");
    let error = execute(&fresh, json!({"op": "fork", "revision": revision}))
        .expect_err("lineage insert must fail");
    assert!(
        format!("{error:#}").contains("record branch lineage"),
        "{error:#}"
    );
    assert_eq!(
        count(
            &fresh,
            "SELECT count(*) FROM sessions WHERE provider='acp'",
            None
        ),
        0
    );
    assert_eq!(
        count(&fresh, "SELECT count(*) FROM studio.branches", None),
        0
    );
    assert_eq!(
        count(&fresh, "SELECT count(*) FROM studio.lineage_edges", None),
        0
    );
    assert_eq!(
        count(
            &fresh,
            "SELECT count(*) FROM studio.studio_drive_policies",
            None
        ),
        0
    );
    fresh
        .execute_batch("DROP TRIGGER studio.block_lineage")
        .expect("drop trigger");
    let retried = op(&fresh, json!({"op": "fork", "revision": revision}));
    assert!(retried["session_id"].as_str().is_some());
}

#[test]
fn branch_merge_preview_cas_atomicity_and_provenance() {
    let conn = db();
    let base = capture(&conn, "source");
    let donor_source = seed_messages(&conn, "donor", &["donor-1", "donor-2"]);
    let donor = capture(&conn, &donor_source);
    op(
        &conn,
        json!({"op": "capture", "source": "source", "name": "work", "expected": null}),
    );
    let base_items = store::items(&conn, &base).expect("base items");
    let revisions_before = count(&conn, "SELECT count(*) FROM studio.revisions", None);
    let cells_before = count(&conn, "SELECT count(*) FROM studio.cells", None);
    let lineage_before = count(&conn, "SELECT count(*) FROM studio.lineage_edges", None);
    let reflog_before = count(&conn, "SELECT count(*) FROM studio.reflog", None);

    let preview = op(
        &conn,
        json!({
            "op": "branch_merge",
            "base": "view:work",
            "sources": [{"revision": donor, "turns": [1], "at": 2}],
            "name": "work",
            "expected": base,
            "preview": true
        }),
    );
    assert_eq!(preview["preview"], json!(true));
    assert_eq!(preview["applied"], json!(false));
    assert_eq!(preview["created"], json!(false));
    assert_eq!(preview["would_create_revision"], json!(true));
    assert_eq!(preview["revision_preexisting"], json!(false));
    let merged_revision = preview["revision"]
        .as_str()
        .expect("planned revision")
        .to_string();
    assert_ne!(merged_revision, base);
    let items = preview["items"].as_array().expect("merged items");
    assert_eq!(items.len(), base_items.len() + 1);
    assert_eq!(items[1]["source"], json!(donor_source));
    assert_eq!(items[1]["value"]["text"], json!("donor-1"));
    assert_eq!(preview["head"]["moved"], json!(false));
    assert_eq!(preview["head"]["would_move"], json!(true));
    assert_eq!(preview["head"]["previous"], json!(base));
    assert_eq!(preview["diff"]["added"], json!(1));
    assert_eq!(preview["sources"][0]["revision"], json!(donor));
    assert_eq!(preview["sources"][0]["count"], json!(1));
    let parent_ids: BTreeSet<String> = preview["lineage"]["parents"]
        .as_array()
        .expect("parents")
        .iter()
        .filter_map(|parent| parent["id"].as_str().map(str::to_string))
        .collect();
    assert!(parent_ids.contains(&base));
    assert!(parent_ids.contains(&donor));
    assert_eq!(preview["lineage"]["recorded"], json!(false));
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.revisions", None),
        revisions_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.cells", None),
        cells_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        lineage_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.reflog", None),
        reflog_before
    );
    assert_eq!(
        op(&conn, json!({"op": "views"}))[0]["revision"],
        json!(base)
    );

    let moved = op(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "mask", "index": 1, "path": "/text"}],
            "name": "work",
            "expected": base
        }),
    );
    let moved_revision = moved["revision"]
        .as_str()
        .expect("moved revision")
        .to_string();
    let revisions_after_move = count(&conn, "SELECT count(*) FROM studio.revisions", None);
    let cells_after_move = count(&conn, "SELECT count(*) FROM studio.cells", None);
    let lineage_after_move = count(&conn, "SELECT count(*) FROM studio.lineage_edges", None);
    let reflog_after_move = count(&conn, "SELECT count(*) FROM studio.reflog", None);
    let stale = execute(
        &conn,
        json!({
            "op": "branch_merge",
            "base": base,
            "sources": [{"revision": donor, "indices": [1], "at": 2}],
            "name": "work",
            "expected": base
        }),
    )
    .expect_err("stale CAS must fail");
    assert!(stale.to_string().contains("view conflict"), "{stale:#}");
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.revisions", None),
        revisions_after_move
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.cells", None),
        cells_after_move
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        lineage_after_move
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.reflog", None),
        reflog_after_move
    );
    assert_eq!(
        op(&conn, json!({"op": "views"}))[0]["revision"],
        json!(moved_revision)
    );

    let applied = op(
        &conn,
        json!({
            "op": "branch_merge",
            "base": base,
            "sources": [{"revision": donor, "indices": [1], "at": 2}],
            "name": "work",
            "expected": moved_revision
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["created"], json!(true));
    assert_eq!(applied["revision"], json!(merged_revision));
    assert_eq!(applied["head"]["moved"], json!(true));
    assert_eq!(applied["head"]["previous"], json!(moved_revision));
    assert_eq!(applied["lineage"]["recorded"], json!(true));
    assert_eq!(
        op(&conn, json!({"op": "views"}))[0]["revision"],
        json!(merged_revision)
    );
    let reflog = op(&conn, json!({"op": "history", "name": "work"}));
    assert_eq!(reflog[0]["op"], json!("branch_merge"));
    assert_eq!(reflog[0]["revision"], json!(merged_revision));
    assert_eq!(
        store::items(&conn, &base).expect("base unchanged"),
        base_items
    );
    let parent_rows: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_edges
             WHERE child_kind='revision' AND child_id=?1 AND relation='merge'",
            [&merged_revision],
            |row| row.get(0),
        )
        .expect("merge lineage rows");
    assert_eq!(parent_rows, 2);
    let merge_sources: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_sources WHERE owner_kind='revision' AND owner_id=?1",
            [&merged_revision],
            |row| row.get(0),
        )
        .expect("merge sources");
    assert_eq!(merge_sources, 2);
    let compare = op(
        &conn,
        json!({"op": "branch_compare", "left": base, "right": merged_revision}),
    );
    assert_eq!(
        compare["first_fork_point"],
        json!(format!("revision:{base}"))
    );
    assert_eq!(compare["relationship"], json!("left_is_ancestor"));
    assert_eq!(compare["diff"]["added"], json!(1));
    let diff_graph = op(
        &conn,
        json!({
            "op": "branch_graph",
            "revision": merged_revision,
            "include_diff": true
        }),
    );
    let merge_edge = diff_graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|edge| {
            edge["from"] == json!(format!("revision:{base}"))
                && edge["to"] == json!(format!("revision:{merged_revision}"))
                && edge["relation"] == json!("merge")
        })
        .expect("merge edge");
    assert_eq!(merge_edge["diff"]["added"], json!(1));
    assert_eq!(
        merge_edge["diff"]["changes"]
            .as_array()
            .expect("changes")
            .len(),
        4
    );

    let donor_branch_result = op(&conn, json!({"op": "fork", "revision": donor}));
    let donor_branch = donor_branch_result["session_id"]
        .as_str()
        .expect("donor branch")
        .to_string();
    let from_branch = op(
        &conn,
        json!({
            "op": "branch_merge",
            "base": base,
            "sources": [{"revision": format!("branch:{donor_branch}"), "indices": [2]}]
        }),
    );
    assert_eq!(from_branch["sources"][0]["resolved_as"], json!("branch"));
    assert_eq!(from_branch["sources"][0]["branch"], json!(donor_branch));
    let from_branch_revision = from_branch["revision"]
        .as_str()
        .expect("from branch revision")
        .to_string();
    let parent_ids: BTreeSet<String> = from_branch["lineage"]["parents"]
        .as_array()
        .expect("parents")
        .iter()
        .map(|parent| {
            format!(
                "{}:{}",
                parent["kind"].as_str().unwrap_or_default(),
                parent["id"].as_str().unwrap_or_default()
            )
        })
        .collect();
    assert!(parent_ids.contains(&format!("branch:{donor_branch}")));
    assert!(parent_ids.contains(&format!("revision:{donor}")));
    let branch_compare = op(
        &conn,
        json!({
            "op": "branch_compare",
            "left": format!("branch:{donor_branch}"),
            "right": from_branch_revision
        }),
    );
    assert_eq!(
        branch_compare["first_fork_point"],
        json!(format!("branch:{donor_branch}"))
    );

    let empty = op(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "keep", "indices": []}]
        }),
    );
    let empty_revision = empty["revision"].as_str().expect("empty revision");
    let lineage_before_dedupe = count(&conn, "SELECT count(*) FROM studio.lineage_edges", None);
    let deduped = op(
        &conn,
        json!({
            "op": "branch_merge",
            "base": empty_revision,
            "sources": [{"revision": donor, "indices": [1, 2]}]
        }),
    );
    assert_eq!(deduped["revision"], json!(donor));
    assert_eq!(deduped["created"], json!(false));
    assert_eq!(deduped["revision_preexisting"], json!(true));
    assert_eq!(deduped["lineage"]["recorded"], json!(false));
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        lineage_before_dedupe,
        "reusing immutable content must not rewrite its parent chain"
    );

    for invalid in [
        json!({"op": "branch_merge", "base": base, "sources": []}),
        json!({"op": "branch_merge", "base": base, "sources": [{"revision": donor, "indices": []}]}),
        json!({"op": "branch_merge", "base": base, "sources": [{"revision": donor, "indices": [9]}]}),
        json!({"op": "branch_merge", "base": base, "sources": [{"revision": donor, "indices": [1]}], "expected": base}),
        json!({"op": "branch_merge", "base": base, "sources": [{"revision": donor, "indices": [1]}], "extra": true}),
    ] {
        assert!(execute(&conn, invalid.clone()).is_err(), "{invalid}");
    }
}

#[test]
fn compare_handles_multi_parent_unrelated_and_cycles_duplicates() {
    let conn = db();
    let source_a = capture(&conn, "source");
    let session_b = seed_messages(&conn, "source-b", &["b1", "b2"]);
    let source_b = capture(&conn, &session_b);
    let session_c = seed_messages(&conn, "source-c", &["c1", "c2"]);
    let source_c = capture(&conn, &session_c);
    let merge_one = op(
        &conn,
        json!({
            "op": "branch_merge",
            "base": source_a,
            "sources": [{"revision": source_b, "indices": [1]}]
        }),
    )["revision"]
        .as_str()
        .expect("merge one")
        .to_string();
    let merge_two = op(
        &conn,
        json!({
            "op": "branch_merge",
            "base": source_a,
            "sources": [{"revision": source_b, "indices": [2]}]
        }),
    )["revision"]
        .as_str()
        .expect("merge two")
        .to_string();
    let compare = op(
        &conn,
        json!({"op": "branch_compare", "left": merge_one, "right": merge_two}),
    );
    assert_eq!(compare["relationship"], json!("diverged"));
    assert_eq!(compare["first_fork_point"], Value::Null);
    let forks: BTreeSet<String> = compare["first_fork_points"]
        .as_array()
        .expect("first fork points")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    assert_eq!(
        forks,
        BTreeSet::from([
            format!("revision:{source_a}"),
            format!("revision:{source_b}")
        ])
    );
    let common: BTreeSet<String> = compare["common_ancestors"]
        .as_array()
        .expect("common ancestors")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    assert!(common.contains(&format!("revision:{source_a}")));
    assert!(common.contains(&format!("revision:{source_b}")));
    assert!(!compare["diff"]["changes"]
        .as_array()
        .expect("diff changes")
        .is_empty());

    let unrelated = op(
        &conn,
        json!({"op": "branch_compare", "left": source_a, "right": source_c}),
    );
    assert_eq!(unrelated["relationship"], json!("unrelated"));
    assert_eq!(unrelated["common_ancestors"], json!([]));
    assert_eq!(unrelated["first_fork_point"], Value::Null);
    assert!(unrelated["diff"]["changes"].is_array());

    let same = op(
        &conn,
        json!({"op": "branch_compare", "left": source_a, "right": format!("revision:{source_a}")}),
    );
    assert_eq!(same["relationship"], json!("same"));
    assert_eq!(
        same["first_fork_point"],
        json!(format!("revision:{source_a}"))
    );

    let graph_focus = op(&conn, json!({"op": "branch_graph", "revision": source_a}));
    assert!(graph_focus["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .any(|node| node["id"] == format!("revision:{source_a}")));
    assert!(!graph_focus["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .any(|node| node["id"] == format!("revision:{source_c}")));
    assert!(execute(
        &conn,
        json!({"op": "branch_graph", "revision": source_a, "branch": "x"})
    )
    .is_err());

    conn.execute(
        "INSERT INTO studio.lineage_edges
            (child_kind, child_id, parent_kind, parent_id, relation, parent_revision, position)
         VALUES ('revision', ?1, 'revision', ?2, 'derive', ?2, 0)",
        rusqlite::params![source_a, source_b],
    )
    .expect("cycle edge one");
    conn.execute(
        "INSERT INTO studio.lineage_edges
            (child_kind, child_id, parent_kind, parent_id, relation, parent_revision, position)
         VALUES ('revision', ?1, 'revision', ?2, 'derive', ?2, 0)",
        rusqlite::params![source_b, source_a],
    )
    .expect("cycle edge two");
    conn.execute(
        "INSERT INTO studio.lineage_edges
            (child_kind, child_id, parent_kind, parent_id, relation, parent_revision, position)
         VALUES ('revision', ?1, 'revision', ?2, 'derive', ?2, 1)",
        rusqlite::params![source_a, source_b],
    )
    .expect("duplicate edge row");
    let cyclic = op(&conn, json!({"op": "branch_graph"}));
    assert!(!cyclic["cycles"].as_array().expect("cycles").is_empty());
    assert!(!cyclic["duplicates"]
        .as_array()
        .expect("duplicates")
        .is_empty());
    let cyclic_compare = op(
        &conn,
        json!({"op": "branch_compare", "left": source_a, "right": source_b}),
    );
    assert!(!cyclic_compare["cycles"]
        .as_array()
        .expect("cycles")
        .is_empty());
    assert!(!cyclic_compare["duplicates"]
        .as_array()
        .expect("duplicates")
        .is_empty());
}

#[test]
fn lineage_survives_archive_rebuild_and_detects_source_changes() {
    let directory = tempfile::tempdir().expect("home");
    let path = schema::db_path_in(directory.path());
    let conn = schema::open_at(&path).expect("open archive");
    let source = seed_messages(&conn, "source", &["old-1", "old-2"]);
    let revision = capture(&conn, "source");
    let branch = op(&conn, json!({"op": "fork", "revision": revision}));
    let branch_id = branch["session_id"].as_str().expect("branch").to_string();
    drop(conn);
    fs::remove_file(&path).expect("discard archive");

    let conn = schema::open_at(&path).expect("reopen fresh archive");
    let graph = op(&conn, json!({"op": "branch_graph"}));
    let branch_node = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|node| node["id"] == format!("branch:{branch_id}"))
        .expect("branch node persisted in studio.db");
    assert_eq!(branch_node["available"], json!(false));
    assert_eq!(branch_node["revision"], json!(revision));
    assert!(graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .any(|edge| {
            edge["from"] == format!("revision:{revision}")
                && edge["to"] == format!("branch:{branch_id}")
                && edge["relation"] == "fork"
        }));
    let compare_branch = op(
        &conn,
        json!({
            "op": "branch_compare",
            "left": format!("branch:{branch_id}"),
            "right": format!("revision:{revision}")
        }),
    );
    assert_eq!(
        compare_branch["first_fork_point"],
        json!(format!("revision:{revision}"))
    );

    seed_messages(&conn, "source", &["changed-1"]);
    let changed = capture(&conn, "source");
    assert_ne!(changed, revision);
    let changed_compare = op(
        &conn,
        json!({"op": "branch_compare", "left": revision, "right": changed}),
    );
    assert_eq!(changed_compare["source_changed"], json!(true));
    assert_eq!(changed_compare["relationship"], json!("diverged"));
    let common_sources = changed_compare["common_sources"]
        .as_array()
        .expect("common sources");
    assert_eq!(common_sources.len(), 1);
    assert_eq!(common_sources[0]["source"], json!(source));
    assert_eq!(common_sources[0]["snapshots_match"], json!(false));
    assert_eq!(
        changed_compare["first_fork_point"],
        json!(format!("session:{source}"))
    );
}

#[test]
fn legacy_rows_without_new_tables_remain_readable() {
    let conn = db();
    let revision = capture(&conn, "source");
    let source_canonical = op(&conn, json!({"op": "capture", "source": "source"}))["items"][0]
        ["source"]
        .as_str()
        .expect("source id")
        .to_string();
    let legacy_session = Session::from_events(
        SessionId::new("legacy-child").expect("id"),
        "acp",
        vec![SessionEvent::Message {
            role: MessageRole::User,
            text: "legacy".into(),
            at: None,
        }],
    );
    let child = session_store::ingest(&conn, &legacy_session, None, SessionOrigin::ArchiveFork)
        .expect("ingest legacy")
        .to_string();
    crate::archive::session_crud::set_lineage(
        &conn,
        &SessionId::new(child.clone()).expect("child id"),
        &SessionId::new(&source_canonical).expect("parent id"),
        "fork",
    )
    .expect("archive lineage");
    conn.execute(
        "INSERT INTO studio.branches(session,revision) VALUES (?1,?2)",
        rusqlite::params![child, revision],
    )
    .expect("legacy branch row");
    conn.execute_batch(
        "DROP TABLE studio.lineage_edges;
         DROP TABLE studio.lineage_sources;
         DROP TABLE studio.branch_workspace_links;",
    )
    .expect("simulate existing database");
    let graph = op(&conn, json!({"op": "branch_graph", "branch": child}));
    let branch_node = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|node| node["id"] == format!("branch:{child}"))
        .expect("legacy branch node");
    assert_eq!(branch_node["revision"], json!(revision));
    assert!(!branch_node["sources"]
        .as_array()
        .expect("sources")
        .is_empty());
    assert!(graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .any(|edge| {
            edge["from"] == format!("revision:{revision}")
                && edge["to"] == format!("branch:{child}")
                && edge["relation"] == "fork"
        }));
    assert!(graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .any(|edge| {
            edge["from"] == format!("session:{source_canonical}")
                && edge["to"] == format!("branch:{child}")
                && edge["relation"] == "fork"
        }));
    let compare = op(
        &conn,
        json!({
            "op": "branch_compare",
            "left": format!("branch:{child}"),
            "right": format!("revision:{revision}")
        }),
    );
    assert_eq!(
        compare["first_fork_point"],
        json!(format!("revision:{revision}"))
    );
}

#[test]
fn branch_merge_rolls_back_lineage_failure_and_checks_attachments() {
    let conn = db();
    let base = capture(&conn, "source");
    let attached = seed_attached(&conn, "attached", b"merge-bytes");
    let attached_revision = capture(&conn, &attached);
    let hash = attachment_hash(b"merge-bytes");
    conn.execute_batch(
        "CREATE TRIGGER studio.block_merge_lineage BEFORE INSERT ON lineage_edges
         BEGIN SELECT RAISE(ABORT,'injected merge lineage failure'); END;",
    )
    .expect("install merge trigger");
    let revisions_before = count(&conn, "SELECT count(*) FROM studio.revisions", None);
    let cells_before = count(&conn, "SELECT count(*) FROM studio.cells", None);
    let lineage_before = count(&conn, "SELECT count(*) FROM studio.lineage_edges", None);
    let error = execute(
        &conn,
        json!({
            "op": "branch_merge",
            "base": base,
            "sources": [{"revision": attached_revision, "indices": [1, 2]}],
            "name": "failed-merge",
            "expected": null
        }),
    )
    .expect_err("merge lineage failure must roll back");
    assert!(
        format!("{error:#}").contains("record merge lineage"),
        "{error:#}"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.revisions", None),
        revisions_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.cells", None),
        cells_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        lineage_before
    );
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM studio.heads WHERE name='failed-merge'",
            None
        ),
        0
    );
    conn.execute_batch("DROP TRIGGER studio.block_merge_lineage")
        .expect("drop trigger");

    conn.execute("DELETE FROM studio.blobs WHERE hash=?1", [&hash])
        .expect("remove attachment blob");
    let missing = execute(
        &conn,
        json!({
            "op": "branch_merge",
            "base": base,
            "sources": [{"revision": attached_revision, "indices": [1, 2]}]
        }),
    )
    .expect_err("missing attachment payload must fail");
    assert!(
        format!("{missing:#}").contains("revision attachment payload is missing"),
        "{missing:#}"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.revisions", None),
        revisions_before
    );

    store::put_blob(&conn, b"merge-bytes").expect("restore attachment blob");
    let merged = op(
        &conn,
        json!({
            "op": "branch_merge",
            "base": base,
            "sources": [{"revision": attached_revision, "indices": [1, 2]}],
            "name": "merged-attachment"
        }),
    );
    let merged_revision = merged["revision"].as_str().expect("merged revision");
    let refs: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.attachment_refs WHERE revision=?1 AND hash=?2",
            rusqlite::params![merged_revision, hash],
            |row| row.get(0),
        )
        .expect("merged attachment refs");
    assert_eq!(refs, 1);
    let forked = op(&conn, json!({"op": "fork", "revision": merged_revision}));
    let branch_id = forked["session_id"].as_str().expect("forked");
    let loaded =
        session_store::load_with_attachments(&conn, &SessionId::new(branch_id).expect("id"))
            .expect("load forked")
            .expect("forked session");
    assert_eq!(
        loaded.attachments.get(&hash).map(Vec::as_slice),
        Some(&b"merge-bytes"[..])
    );
}

#[test]
fn branch_merge_head_failure_rolls_back_revision_and_lineage() {
    let conn = db();
    let base = capture(&conn, "source");
    let donor_source = seed_messages(&conn, "donor", &["donor-1"]);
    let donor = capture(&conn, &donor_source);
    conn.execute_batch(
        "CREATE TRIGGER studio.block_head BEFORE INSERT ON timeline
         BEGIN SELECT RAISE(ABORT,'injected head failure'); END;",
    )
    .expect("install head trigger");
    let revisions_before = count(&conn, "SELECT count(*) FROM studio.revisions", None);
    let cells_before = count(&conn, "SELECT count(*) FROM studio.cells", None);
    let lineage_before = count(&conn, "SELECT count(*) FROM studio.lineage_edges", None);
    let error = execute(
        &conn,
        json!({
            "op": "branch_merge",
            "base": base,
            "sources": [{"revision": donor, "indices": [1]}],
            "name": "head-failure",
            "expected": null
        }),
    )
    .expect_err("head write failure must roll back the merge");
    assert!(
        format!("{error:#}").contains("injected head failure"),
        "{error:#}"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.revisions", None),
        revisions_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.cells", None),
        cells_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        lineage_before
    );
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM studio.heads WHERE name='head-failure'",
            None
        ),
        0
    );
    assert_eq!(count(&conn, "SELECT count(*) FROM studio.reflog", None), 0);
}

#[test]
fn branch_workspace_links_and_restores_explicitly() {
    let conn = db();
    let (temp, repo) = init_git_fixture();
    fs::write(repo.join("README.md"), b"changed\n").expect("modify file");
    fs::write(repo.join("notes.txt"), b"untracked\n").expect("write untracked");
    let base = capture(&conn, "source");
    let edited = op(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "mask", "index": 1, "path": "/text"}]
        }),
    )["revision"]
        .as_str()
        .expect("edited")
        .to_string();
    let branch = op(&conn, json!({"op": "fork", "revision": edited}));
    let branch_id = branch["session_id"].as_str().expect("branch").to_string();
    let workspace = op(
        &conn,
        json!({
            "op": "workspace_capture",
            "repo": repo.to_str().expect("repo path"),
            "revision": base,
            "label": "before refactor",
            "untracked": ["notes.txt"]
        }),
    );
    let checkpoint = workspace["checkpoint"]
        .as_str()
        .expect("checkpoint")
        .to_string();

    let linked = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "link",
            "checkpoint": checkpoint,
            "target": format!("branch:{branch_id}")
        }),
    );
    assert_eq!(linked["linked"], json!(true));
    assert_eq!(linked["created"], json!(true));
    assert_eq!(linked["target"]["kind"], json!("branch"));
    assert_eq!(linked["target"]["revision"], json!(edited));

    let by_branch = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "list",
            "target": format!("branch:{branch_id}")
        }),
    );
    assert_eq!(by_branch["count"], json!(1));
    assert_eq!(by_branch["links"][0]["checkpoint"], json!(checkpoint));
    assert_eq!(by_branch["links"][0]["label"], json!("before refactor"));
    let by_revision = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "list",
            "target": format!("revision:{base}")
        }),
    );
    assert_eq!(by_revision["count"], json!(1));
    assert_eq!(by_revision["links"][0]["source"], json!("capture_revision"));
    let all = op(&conn, json!({"op": "branch_workspace", "action": "list"}));
    assert_eq!(all["count"], json!(2));
    let base_branch = op(&conn, json!({"op": "fork", "revision": base}))["session_id"]
        .as_str()
        .expect("base branch")
        .to_string();
    let by_base_branch = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "list",
            "target": format!("branch:{base_branch}")
        }),
    );
    assert_eq!(by_base_branch["count"], json!(1));
    assert_eq!(by_base_branch["links"][0]["checkpoint"], json!(checkpoint));
    assert_eq!(
        by_base_branch["links"][0]["source"],
        json!("capture_revision")
    );

    let graph = op(&conn, json!({"op": "branch_graph", "branch": branch_id}));
    let branch_node = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|node| node["id"] == format!("branch:{branch_id}"))
        .expect("branch node");
    assert!(branch_node["workspace_checkpoints"]
        .as_array()
        .expect("workspace checkpoints")
        .iter()
        .any(|entry| entry["checkpoint"] == json!(checkpoint)));

    let unlinked = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "unlink",
            "checkpoint": checkpoint,
            "target": format!("branch:{branch_id}")
        }),
    );
    assert_eq!(unlinked["removed"], json!(1));
    assert_eq!(
        op(
            &conn,
            json!({"op": "branch_workspace", "action": "list", "target": format!("branch:{branch_id}")})
        )["count"],
        json!(0)
    );
    op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "link",
            "checkpoint": checkpoint,
            "target": format!("branch:{branch_id}")
        }),
    );
    let implicit_unlink = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "unlink",
            "checkpoint": checkpoint,
            "target": format!("revision:{base}")
        }),
    );
    assert_eq!(implicit_unlink["implicit_removed"], json!(1));
    assert!(execute(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "unlink",
            "checkpoint": checkpoint,
            "target": format!("revision:{base}")
        })
    )
    .is_err());

    let target = temp.path().join("restored");
    assert!(!target.exists());
    let preview = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "restore",
            "checkpoint": checkpoint,
            "target": target.to_str().expect("target"),
            "apply": false
        }),
    );
    assert_eq!(preview["applied"], json!(false));
    assert!(!target.exists());
    let applied = op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "restore",
            "checkpoint": checkpoint,
            "target": target.to_str().expect("target"),
            "apply": true
        }),
    );
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(
        fs::read(target.join("README.md")).expect("restored file"),
        b"changed\n"
    );
    assert_eq!(
        fs::read(target.join("notes.txt")).expect("restored untracked"),
        b"untracked\n"
    );
    assert!(!target.join(".git").exists());
    assert!(execute(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "restore",
            "checkpoint": checkpoint,
            "target": target.to_str().expect("target"),
            "apply": true
        })
    )
    .is_err());

    for invalid in [
        json!({"op": "branch_workspace", "action": "link", "checkpoint": "missing", "target": base}),
        json!({"op": "branch_workspace", "action": "link", "checkpoint": checkpoint, "target": "missing"}),
        json!({"op": "branch_workspace", "action": "list", "target": "missing"}),
        json!({"op": "branch_workspace", "action": "nope"}),
        json!({"op": "branch_workspace", "action": "list", "extra": true}),
    ] {
        assert!(execute(&conn, invalid.clone()).is_err(), "{invalid}");
    }
    assert!(interactive(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "restore",
            "checkpoint": checkpoint,
            "target": target.to_str().expect("target"),
            "apply": true
        })
    )
    .is_err());
    assert!(interactive(
        &conn,
        json!({"op": "branch_workspace", "action": "list", "checkpoint": checkpoint})
    )
    .is_ok());
    assert!(interactive(&conn, json!({"op": "branch_graph"})).is_ok());
    assert!(interactive(
        &conn,
        json!({"op": "branch_compare", "left": base, "right": edited})
    )
    .is_ok());
}

#[test]
fn derived_revisions_record_exact_parents_without_self_or_fake_edges() {
    let conn = db();
    let base = capture(&conn, "source");
    let donor_source = seed_messages(&conn, "donor", &["donor-1", "donor-2"]);
    let donor = capture(&conn, &donor_source);

    let edited = op(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "mask", "index": 1, "path": "/text"}]
        }),
    )["revision"]
        .as_str()
        .expect("edited")
        .to_string();
    assert_ne!(edited, base);
    let edit_edge = |child: &str, parent: &str| -> i64 {
        conn.query_row(
            "SELECT count(*) FROM studio.lineage_edges
             WHERE child_kind='revision' AND child_id=?1 AND parent_kind='revision'
               AND parent_id=?2 AND relation='edit'",
            rusqlite::params![child, parent],
            |row| row.get(0),
        )
        .expect("edit edge")
    };
    assert_eq!(edit_edge(&edited, &base), 1);
    let compare_edit = op(
        &conn,
        json!({"op": "branch_compare", "left": edited, "right": base}),
    );
    assert_eq!(
        compare_edit["first_fork_point"],
        json!(format!("revision:{base}"))
    );
    assert_eq!(compare_edit["relationship"], json!("right_is_ancestor"));

    let composed = op(&conn, json!({"op": "compose", "revisions": [base, donor]}))["revision"]
        .as_str()
        .expect("composed")
        .to_string();
    let compose_parents: BTreeSet<String> = conn
        .prepare(
            "SELECT parent_id FROM studio.lineage_edges
             WHERE child_kind='revision' AND child_id=?1 AND relation='compose'",
        )
        .expect("prepare compose parents")
        .query_map([&composed], |row| row.get(0))
        .expect("compose parents")
        .collect::<rusqlite::Result<_>>()
        .expect("collect compose parents");
    assert_eq!(
        compose_parents,
        BTreeSet::from([base.clone(), donor.clone()])
    );
    let compare_composed = op(
        &conn,
        json!({"op": "branch_compare", "left": composed, "right": donor}),
    );
    assert_eq!(
        compare_composed["first_fork_point"],
        json!(format!("revision:{donor}"))
    );

    let inserted = op(
        &conn,
        json!({"op": "insert", "revision": edited, "from": donor, "at": 2}),
    )["revision"]
        .as_str()
        .expect("inserted")
        .to_string();
    let insert_parents: BTreeSet<String> = conn
        .prepare(
            "SELECT parent_id FROM studio.lineage_edges
             WHERE child_kind='revision' AND child_id=?1 AND relation='insert'",
        )
        .expect("prepare insert parents")
        .query_map([&inserted], |row| row.get(0))
        .expect("insert parents")
        .collect::<rusqlite::Result<_>>()
        .expect("collect insert parents");
    assert_eq!(
        insert_parents,
        BTreeSet::from([edited.clone(), donor.clone()])
    );

    let split = op(&conn, json!({"op": "split", "revision": base, "at": 3}));
    for side in ["left", "right"] {
        let revision = split[side].as_str().expect("split revision");
        assert_ne!(revision, base);
        let split_edges: i64 = conn
            .query_row(
                "SELECT count(*) FROM studio.lineage_edges
                 WHERE child_kind='revision' AND child_id=?1 AND parent_kind='revision'
                   AND parent_id=?2 AND relation='split'",
                rusqlite::params![revision, base],
                |row| row.get(0),
            )
            .expect("split edge");
        assert_eq!(split_edges, 1, "{side} split edge");
    }

    let unioned = op(
        &conn,
        json!({"op": "set", "left": edited, "right": donor, "operation": "union"}),
    )["revision"]
        .as_str()
        .expect("union")
        .to_string();
    let set_parents: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.lineage_edges
             WHERE child_kind='revision' AND child_id=?1 AND relation='union'",
            [&unioned],
            |row| row.get(0),
        )
        .expect("set parents");
    assert_eq!(set_parents, 2);

    let edges_before_noop = count(&conn, "SELECT count(*) FROM studio.lineage_edges", None);
    let noop = op(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "keep", "indices": [1, 2, 3, 4]}]
        }),
    )["revision"]
        .as_str()
        .expect("noop revision")
        .to_string();
    assert_eq!(
        noop, base,
        "no-op edit returns the existing immutable content"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        edges_before_noop,
        "no-op edit must not add a self edge"
    );

    let restored = op(
        &conn,
        json!({
            "op": "edit",
            "revision": edited,
            "edits": [{"action": "replace", "index": 1, "path": "/text", "value": "q1"}]
        }),
    )["revision"]
        .as_str()
        .expect("restored revision")
        .to_string();
    assert_eq!(
        restored, base,
        "editing back to existing content reuses its hash"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        edges_before_noop,
        "reusing existing content must not rewrite its parent chain or add a fake edge"
    );
    let self_edges = count(
        &conn,
        "SELECT count(*) FROM studio.lineage_edges WHERE child_id=parent_id",
        None,
    );
    assert_eq!(self_edges, 0);

    let graph = op(&conn, json!({"op": "branch_graph", "include_diff": true}));
    assert_eq!(graph["cycles"], json!([]));
    assert!(graph["duplicates"]
        .as_array()
        .expect("duplicates")
        .is_empty());
    let edit_edge = graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|edge| {
            edge["from"] == json!(format!("revision:{base}"))
                && edge["to"] == json!(format!("revision:{edited}"))
                && edge["relation"] == json!("edit")
        })
        .expect("edit graph edge");
    assert_eq!(edit_edge["diff"]["changed"], json!(1));
    assert_eq!(
        edit_edge["diff"]["changes"]
            .as_array()
            .expect("edit changes")
            .len(),
        1
    );
}

#[test]
fn derived_revision_rolls_back_when_lineage_insert_fails() {
    let conn = db();
    let base = capture(&conn, "source");
    let revisions_before = count(&conn, "SELECT count(*) FROM studio.revisions", None);
    let cells_before = count(&conn, "SELECT count(*) FROM studio.cells", None);
    let lineage_before = count(&conn, "SELECT count(*) FROM studio.lineage_edges", None);
    conn.execute_batch(
        "CREATE TRIGGER studio.block_derived_lineage BEFORE INSERT ON lineage_edges
         BEGIN SELECT RAISE(ABORT,'injected derived lineage failure'); END;",
    )
    .expect("install derived lineage trigger");
    let error = execute(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "mask", "index": 1, "path": "/text"}]
        }),
    )
    .expect_err("derived lineage failure must roll back the revision");
    assert!(
        format!("{error:#}").contains("record derived revision lineage"),
        "{error:#}"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.revisions", None),
        revisions_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.cells", None),
        cells_before
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM studio.lineage_edges", None),
        lineage_before
    );
    conn.execute_batch("DROP TRIGGER studio.block_derived_lineage")
        .expect("drop derived lineage trigger");
    let retried = op(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "mask", "index": 1, "path": "/text"}]
        }),
    );
    assert_ne!(retried["revision"], json!(base));
}

#[test]
fn studio_fork_graph_reports_one_revision_edge_and_no_duplicates() {
    let conn = db();
    let base = capture(&conn, "source");
    let forked = op(&conn, json!({"op": "fork", "revision": base}));
    let branch = forked["session_id"].as_str().expect("branch id");
    let graph = op(&conn, json!({"op": "branch_graph", "branch": branch}));
    assert!(
        graph["duplicates"]
            .as_array()
            .expect("duplicates")
            .is_empty(),
        "{graph}"
    );
    let revision_edges = graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .filter(|edge| {
            edge["from"] == json!(format!("revision:{base}"))
                && edge["to"] == json!(format!("branch:{branch}"))
                && edge["relation"] == json!("fork")
        })
        .count();
    assert_eq!(revision_edges, 1);
}

#[test]
fn interactive_branch_workspace_list_uses_safe_projection_and_keeps_cli_paths() {
    let conn = db();
    let (_temp, repo) = init_git_fixture();
    let base = capture(&conn, "source");
    let branch = op(&conn, json!({"op": "fork", "revision": base}));
    let branch_id = branch["session_id"].as_str().expect("branch").to_string();
    let repo_text = repo.to_string_lossy().into_owned();
    let workspace = op(
        &conn,
        json!({
            "op": "workspace_capture",
            "repo": repo_text,
            "revision": base,
            "label": "before refactor"
        }),
    );
    let repo_text = workspace["repo"]
        .as_str()
        .expect("workspace repository path")
        .to_string();
    let checkpoint = workspace["checkpoint"]
        .as_str()
        .expect("checkpoint")
        .to_string();
    op(
        &conn,
        json!({
            "op": "branch_workspace",
            "action": "link",
            "checkpoint": checkpoint,
            "target": format!("branch:{branch_id}")
        }),
    );
    let list_request = json!({
        "op": "branch_workspace",
        "action": "list",
        "target": format!("branch:{branch_id}")
    });
    let cli = op(&conn, list_request.clone());
    assert_eq!(cli["links"][0]["repo"], json!(repo_text));

    let interactive_list = interactive(&conn, list_request.clone()).expect("interactive list");
    assert_eq!(
        interactive_list["links"][0]["checkpoint"],
        json!(checkpoint)
    );
    assert_eq!(
        interactive_list["links"][0]["target"]["kind"],
        json!("branch")
    );
    assert_eq!(
        interactive_list["links"][0]["label"],
        json!("before refactor")
    );
    assert!(interactive_list["links"][0].get("repo").is_none());
    assert!(!interactive_list.to_string().contains(&repo_text));
    assert!(!interactive_list.to_string().contains("repo"));

    let all = interactive(&conn, json!({"op": "branch_workspace", "action": "list"}))
        .expect("interactive list all");
    assert!(!all.to_string().contains(&repo_text));

    let web_list = crate::studio::web::execute(&conn, list_request).expect("web list");
    assert!(web_list["links"][0].get("repo").is_none());
    assert!(!web_list.to_string().contains(&repo_text));

    let graph = interactive(&conn, json!({"op": "branch_graph", "branch": branch_id}))
        .expect("interactive graph");
    assert!(!graph.to_string().contains(&repo_text));
    let branch_node = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|node| node["id"] == format!("branch:{branch_id}"))
        .expect("branch node");
    assert!(branch_node["workspace_checkpoints"]
        .as_array()
        .expect("workspace checkpoints")
        .iter()
        .any(|entry| entry["checkpoint"] == json!(checkpoint)));
    assert!(!branch_node.to_string().contains(&repo_text));
}
