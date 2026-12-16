use super::{edit::Item, execute, store};
use crate::archive::session_log::StoredAttachment;
use crate::archive::{schema, session_log, session_store, SessionOrigin};
use crate::record::MessageRole;
use crate::session::{attachment_hash, Session, SessionEvent, SessionId};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn seed_events(conn: &Connection, id: &str, events: Vec<SessionEvent>) -> String {
    let mut session =
        Session::from_events(SessionId::new(id).expect("session id"), "claude", events);
    session.source_path = Some(format!("{id}.jsonl"));
    session_store::ingest(conn, &session, None, SessionOrigin::Native)
        .expect("seed session")
        .to_string()
}

fn db() -> Connection {
    let conn = Connection::open_in_memory().expect("archive");
    schema::init_schema(&conn).expect("schema");
    seed_events(
        &conn,
        "demo",
        vec![
            SessionEvent::Message {
                role: MessageRole::User,
                text: "question".into(),
                at: None,
            },
            SessionEvent::Message {
                role: MessageRole::Assistant,
                text: "answer".into(),
                at: None,
            },
        ],
    );
    conn
}

fn op(conn: &Connection, request: Value) -> Value {
    execute(conn, request).expect("valid studio request")
}

#[test]
fn fork_rolls_back_child_and_reservation_when_provenance_fails() {
    let conn = db();
    let captured = op(&conn, json!({"op": "capture", "source": "claude/demo"}));
    let revision = captured["revision"].as_str().expect("revision");
    conn.execute_batch(
        "CREATE TRIGGER studio.block_branch BEFORE INSERT ON branches
         BEGIN SELECT RAISE(ABORT,'injected provenance failure'); END;",
    )
    .expect("install provenance failure trigger");

    let error = execute(&conn, json!({"op": "fork", "revision": revision}))
        .expect_err("provenance insert must fail");
    assert!(
        format!("{error:#}").contains("record branch provenance"),
        "{error:#}"
    );
    let children: i64 = conn
        .query_row(
            "SELECT count(*) FROM sessions WHERE provider='acp'",
            [],
            |r| r.get(0),
        )
        .expect("count children");
    assert_eq!(children, 0, "failed fork leaves no visible child");
    let policies: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.studio_drive_policies",
            [],
            |r| r.get(0),
        )
        .expect("count policies");
    assert_eq!(policies, 0, "failed fork releases its reservation");
    conn.execute_batch("DROP TRIGGER studio.block_branch")
        .expect("remove trigger");

    let retried = op(&conn, json!({"op": "fork", "revision": revision}));
    let child = retried["session_id"].as_str().expect("child id");
    let mode: String = conn
        .query_row(
            "SELECT sync_mode FROM studio.studio_drive_policies WHERE canonical_id=?1",
            [child],
            |r| r.get(0),
        )
        .expect("reserved child policy");
    assert_eq!(mode, "local-only");
}

#[test]
fn fork_rolls_back_policy_reservation_when_ingest_fails() {
    let conn = db();
    let captured = op(&conn, json!({"op": "capture", "source": "claude/demo"}));
    let revision = captured["revision"].as_str().expect("revision");
    conn.execute_batch(
        "CREATE TRIGGER block_fork BEFORE INSERT ON sessions
         WHEN NEW.provider='acp'
         BEGIN SELECT RAISE(ABORT,'injected fork ingest failure'); END;",
    )
    .expect("install failure trigger");

    let error =
        execute(&conn, json!({"op": "fork", "revision": revision})).expect_err("ingest must fail");
    assert!(
        format!("{error:#}").contains("injected fork ingest failure"),
        "{error:#}"
    );
    let children: i64 = conn
        .query_row(
            "SELECT count(*) FROM sessions WHERE provider='acp'",
            [],
            |r| r.get(0),
        )
        .expect("count children");
    assert_eq!(children, 0);
    let policies: i64 = conn
        .query_row(
            "SELECT count(*) FROM studio.studio_drive_policies",
            [],
            |r| r.get(0),
        )
        .expect("count policies");
    assert_eq!(policies, 0, "failed ingest releases the reservation");
}

#[test]
fn selection_uses_part_sequence_numbers() {
    let conn = Connection::open_in_memory().expect("archive");
    schema::init_schema(&conn).expect("schema");
    let mut record = crate::test_fixtures::terminal_record("parts", 1, "parts", "unused");
    record.parts = vec![
        crate::test_fixtures::message_part(2, MessageRole::User, "part-two"),
        crate::test_fixtures::message_part(3, MessageRole::Assistant, "part-three"),
    ];
    let session =
        Session::from_records(SessionId::new("parts").expect("id"), "claude", vec![record]);
    let canonical = session_store::ingest(&conn, &session, None, SessionOrigin::Import)
        .expect("seed captured")
        .to_string();
    let selected = op(
        &conn,
        json!({"op": "selection", "refs": [format!("session/{canonical}/1/p2")]}),
    );
    let part = &selected["items"][0]["value"]["parts"][0];
    assert_eq!(part["seq"], 2, "p2 must resolve by WorkPart.seq");
    let text = selected.to_string();
    assert!(text.contains("part-two"), "{text}");
    assert!(!text.contains("part-three"), "{text}");

    let missing = execute(
        &conn,
        json!({"op": "selection", "refs": [format!("session/{canonical}/1/p1")]}),
    )
    .expect_err("a missing sequence number must not select another part");
    assert!(
        missing.to_string().contains("missing selected part"),
        "{missing}"
    );
}

#[test]
fn expected_metadata_is_rejected_on_operations_without_a_view_head() {
    let conn = db();
    let captured = op(&conn, json!({"op": "capture", "source": "claude/demo"}));
    let revision = captured["revision"].as_str().expect("revision");
    for request in [
        json!({"op": "checkpoint", "revision": revision, "name": "start", "expected": "stale"}),
        json!({"op": "split", "revision": revision, "at": 1, "name": "part", "expected": "stale"}),
        json!({"op": "views", "name": "part", "expected": "stale"}),
        json!({"op": "history", "name": "part", "expected": "stale"}),
        json!({"op": "checkpoints", "name": "part", "expected": "stale"}),
        json!({"op": "fork", "revision": revision, "name": "part", "expected": "stale"}),
        json!({"op": "inspect", "revision": revision, "name": "part", "expected": "stale"}),
        json!({"op": "diff", "left": revision, "right": revision, "name": "part", "expected": "stale"}),
        json!({"op": "mark", "revision": revision, "index": 1, "kind": "pin", "name": "part", "expected": "stale"}),
        json!({"op": "marks", "revision": revision, "name": "part", "expected": "stale"}),
    ] {
        let error = execute(&conn, request.clone()).expect_err("expected must be rejected");
        assert!(error.to_string().contains("expected"), "{request}: {error}");
    }
    let checkpoints: i64 = conn
        .query_row("SELECT count(*) FROM studio.checkpoints", [], |r| r.get(0))
        .expect("checkpoints");
    assert_eq!(checkpoints, 0, "rejected checkpoint must not be created");
    let branches: i64 = conn
        .query_row("SELECT count(*) FROM studio.branches", [], |r| r.get(0))
        .expect("branches");
    assert_eq!(branches, 0);

    op(
        &conn,
        json!({"op": "checkpoint", "revision": revision, "name": "start"}),
    );
    let history = op(&conn, json!({"op": "history", "name": "start"}));
    assert!(history.as_array().is_some_and(|items| items.is_empty()));
}

#[test]
fn edited_items_must_stay_typed_events_or_records() {
    let conn = db();
    let captured = op(&conn, json!({"op": "capture", "source": "claude/demo"}));
    let revision = captured["revision"].as_str().expect("revision");
    let error = execute(
        &conn,
        json!({
            "op": "edit",
            "revision": revision,
            "edits": [{"action": "replace", "index": 1, "path": "/text", "value": 42}]
        }),
    )
    .expect_err("non-string message text must be rejected");
    assert!(
        format!("{error:#}").contains("typed event schema"),
        "{error:#}"
    );

    let plan = seed_events(
        &conn,
        "plan",
        vec![SessionEvent::Plan {
            items: vec!["one".into(), "two".into()],
        }],
    );
    let captured_plan = op(&conn, json!({"op": "capture", "source": plan}));
    let plan_revision = captured_plan["revision"].as_str().expect("revision");
    let error = execute(
        &conn,
        json!({
            "op": "edit",
            "revision": plan_revision,
            "edits": [{"action": "mask", "index": 1, "path": "/items"}]
        }),
    )
    .expect_err("plan items must stay an array");
    assert!(
        format!("{error:#}").contains("typed event schema"),
        "{error:#}"
    );
    let replaced = op(
        &conn,
        json!({
            "op": "edit",
            "revision": plan_revision,
            "edits": [{"action": "replace", "index": 1, "path": "/items/0", "value": "redacted"}]
        }),
    );
    assert_eq!(replaced["items"][0]["value"]["items"][0], "redacted");
}

#[test]
fn undo_verifies_the_target_revision_before_moving_the_head() {
    let conn = db();
    let first = op(
        &conn,
        json!({"op": "capture", "source": "claude/demo", "name": "work"}),
    );
    let base = first["revision"].as_str().expect("base revision");
    let second = op(
        &conn,
        json!({
            "op": "edit",
            "revision": base,
            "edits": [{"action": "mask", "index": 1, "path": "/text"}],
            "name": "work",
            "expected": base
        }),
    );
    let second_revision = second["revision"].as_str().expect("second revision");
    let cell = attachment_hash(
        &serde_json::to_vec(&first["items"][0]["value"]).expect("serialize base cell"),
    );
    let removed = conn
        .execute("DELETE FROM studio.cells WHERE hash=?1", [&cell])
        .expect("remove target cell");
    assert_eq!(removed, 1, "target cell must exist before deletion");
    let history_before: i64 = conn
        .query_row("SELECT count(*) FROM studio.reflog", [], |r| r.get(0))
        .expect("reflog count");

    let error = execute(
        &conn,
        json!({"op": "undo", "name": "work", "expected": second_revision}),
    )
    .expect_err("cannot load target revision");
    assert!(
        error.to_string().contains("missing revision cell"),
        "{error:#}"
    );
    let views = op(&conn, json!({"op": "views"}));
    assert_eq!(views[0]["revision"], second_revision, "head must not move");
    let history_after: i64 = conn
        .query_row("SELECT count(*) FROM studio.reflog", [], |r| r.get(0))
        .expect("reflog count");
    assert_eq!(
        history_after, history_before,
        "failed undo writes no reflog"
    );
}

#[test]
fn init_retries_schema_creation_when_already_attached() {
    let conn = Connection::open_in_memory().expect("archive");
    conn.execute("ATTACH DATABASE ':memory:' AS studio", [])
        .expect("pre-attach");
    store::init(&conn).expect("retry creates missing tables");
    let items = vec![Item {
        source: "demo".into(),
        revision: "origin".into(),
        index: 1,
        kind: "event".into(),
        record_ref: None,
        value: json!({"kind": "message", "role": "user", "text": "hello", "at": null}),
    }];
    let revision = store::save(&conn, &items).expect("revision store is usable");
    assert_eq!(store::items(&conn, &revision).expect("load"), items);
}

#[test]
fn capture_and_whole_selection_share_attachment_snapshot_identity() {
    let conn = Connection::open_in_memory().expect("archive");
    schema::init_schema(&conn).expect("schema");
    let mut record = crate::test_fixtures::terminal_record("identity", 1, "identity", "unused");
    record.parts = vec![
        crate::test_fixtures::message_part(1, MessageRole::User, "first"),
        crate::test_fixtures::message_part(2, MessageRole::Assistant, "second"),
    ];
    let session = Session::from_records(
        SessionId::new("identity").expect("id"),
        "claude",
        vec![record],
    );
    let canonical = session_store::ingest(&conn, &session, None, SessionOrigin::Import)
        .expect("seed captured")
        .to_string();
    let row: i64 = conn
        .query_row(
            "SELECT id FROM sessions WHERE global_id=?1",
            [canonical.as_str()],
            |r| r.get(0),
        )
        .expect("session row");
    let attachment = |data: &[u8], name: &str| StoredAttachment {
        hash: attachment_hash(data),
        media_type: "image/png".into(),
        name: Some(name.into()),
        at: None,
        data: data.to_vec(),
    };
    session_log::replace_session_attachments(&conn, row, &[attachment(b"first", "a.png")])
        .expect("attach a");

    let whole_ref = format!("session/{canonical}/1");
    let captured = op(&conn, json!({"op": "capture", "source": canonical}));
    let whole = op(
        &conn,
        json!({"op": "selection", "refs": [whole_ref.clone()]}),
    );
    let captured_revision = captured["revision"].as_str().expect("capture").to_owned();
    let whole_revision = whole["revision"].as_str().expect("selection").to_owned();
    let snapshot_revision = whole["items"][0]["revision"]
        .as_str()
        .expect("snapshot")
        .to_owned();
    assert_eq!(whole["items"][0]["kind"], "record");
    assert_eq!(whole["items"][0]["record_ref"], whole_ref.as_str());
    assert_eq!(whole["items"][0]["value"]["work_ref"], whole_ref.as_str());
    assert_eq!(
        whole["items"][0]["revision"], captured["items"][0]["revision"],
        "whole selection shares the captured snapshot identity"
    );

    let intersect = op(
        &conn,
        json!({
            "op": "set",
            "left": &captured_revision,
            "right": &whole_revision,
            "operation": "intersect"
        }),
    );
    let items = intersect["items"].as_array().expect("items");
    assert_eq!(items.len(), 1, "capture and whole selection intersect");
    assert_eq!(items[0]["record_ref"], whole_ref.as_str());
    assert_eq!(items[0]["value"]["work_ref"], whole_ref.as_str());

    let union = op(
        &conn,
        json!({
            "op": "set",
            "left": &captured_revision,
            "right": &whole_revision,
            "operation": "union"
        }),
    );
    let items = union["items"].as_array().expect("items");
    assert_eq!(
        items.len(),
        2,
        "the record deduplicates and the attachment remains"
    );
    assert_eq!(
        items.iter().filter(|item| item["kind"] == "record").count(),
        1
    );
    let hashes: Vec<&str> = items
        .iter()
        .filter_map(|item| item["value"]["hash"].as_str())
        .collect();
    assert_eq!(hashes, vec![attachment_hash(b"first").as_str()]);

    let part_ref = format!("session/{canonical}/1/p2");
    let part = op(&conn, json!({"op": "selection", "refs": [&part_ref]}));
    let part_revision = part["revision"].as_str().expect("part").to_owned();
    assert_eq!(part["items"][0]["record_ref"], part_ref.as_str());
    assert_eq!(part["items"][0]["value"]["work_ref"], part_ref.as_str());
    assert_eq!(part["items"][0]["revision"], snapshot_revision.as_str());
    assert_eq!(
        part["items"][0]["value"]["parts"]
            .as_array()
            .expect("parts")
            .len(),
        1
    );
    assert_eq!(part["items"][0]["value"]["parts"][0]["seq"], 2);
    let part_intersect = op(
        &conn,
        json!({
            "op": "set",
            "left": &captured_revision,
            "right": &part_revision,
            "operation": "intersect"
        }),
    );
    assert!(part_intersect["items"]
        .as_array()
        .expect("items")
        .is_empty());
    let part_union = op(
        &conn,
        json!({
            "op": "set",
            "left": &captured_revision,
            "right": &part_revision,
            "operation": "union"
        }),
    );
    assert_eq!(
        part_union["items"].as_array().expect("items").len(),
        3,
        "part selections keep a distinct record_ref from the whole record"
    );

    session_log::replace_session_attachments(&conn, row, &[attachment(b"second", "b.png")])
        .expect("attach b");
    let captured_after = op(&conn, json!({"op": "capture", "source": canonical}));
    let whole_after = op(&conn, json!({"op": "selection", "refs": [&whole_ref]}));
    assert_ne!(captured_after["revision"], captured_revision.as_str());
    assert_ne!(
        whole_after["items"][0]["revision"],
        snapshot_revision.as_str(),
        "replacing attachment links changes the selection snapshot identity"
    );
    assert_eq!(
        captured_after["items"][0]["revision"],
        whole_after["items"][0]["revision"]
    );
    let captured_after_revision = captured_after["revision"]
        .as_str()
        .expect("capture after")
        .to_owned();
    let whole_after_revision = whole_after["revision"]
        .as_str()
        .expect("selection after")
        .to_owned();
    let intersect_after = op(
        &conn,
        json!({
            "op": "set",
            "left": &captured_after_revision,
            "right": &whole_after_revision,
            "operation": "intersect"
        }),
    );
    assert_eq!(
        intersect_after["items"].as_array().expect("items").len(),
        1,
        "identity stays unified after attachment replacement"
    );
}

#[test]
fn capture_identity_tracks_replaced_attachment_links() {
    let conn = Connection::open_in_memory().expect("archive");
    schema::init_schema(&conn).expect("schema");
    let record = crate::test_fixtures::terminal_record("captured", 1, "captured", "body");
    let session = Session::from_records(
        SessionId::new("captured").expect("id"),
        "claude",
        vec![record],
    );
    let canonical = session_store::ingest(&conn, &session, None, SessionOrigin::Import)
        .expect("seed captured")
        .to_string();
    let row: i64 = conn
        .query_row(
            "SELECT id FROM sessions WHERE global_id=?1",
            [canonical.as_str()],
            |r| r.get(0),
        )
        .expect("session row");
    let attachment = |data: &[u8], name: &str| StoredAttachment {
        hash: attachment_hash(data),
        media_type: "image/png".into(),
        name: Some(name.into()),
        at: None,
        data: data.to_vec(),
    };
    session_log::replace_session_attachments(&conn, row, &[attachment(b"first", "a.png")])
        .expect("attach a");
    let first = op(&conn, json!({"op": "capture", "source": canonical}));
    session_log::replace_session_attachments(&conn, row, &[attachment(b"second", "b.png")])
        .expect("attach b");
    let second = op(&conn, json!({"op": "capture", "source": canonical}));
    assert_ne!(
        first["revision"], second["revision"],
        "replacing attachment links changes the source snapshot identity"
    );
    let merged = op(
        &conn,
        json!({
            "op": "set",
            "left": first["revision"],
            "right": second["revision"],
            "operation": "union"
        }),
    );
    let items = merged["items"].as_array().expect("items");
    assert_eq!(
        items.len(),
        4,
        "both synthesized attachments remain distinct"
    );
    let hashes: Vec<&str> = items
        .iter()
        .filter_map(|item| item["value"]["hash"].as_str())
        .collect();
    assert!(hashes.contains(&attachment_hash(b"first").as_str()));
    assert!(hashes.contains(&attachment_hash(b"second").as_str()));
}

#[test]
fn selection_reads_body_and_attachments_from_one_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("archive.db");
    let conn = schema::open_at(&path).expect("archive");
    let record = crate::test_fixtures::terminal_record("snapshot", 1, "snapshot", "old-output");
    let session = Session::from_records(
        SessionId::new("snapshot").expect("id"),
        "claude",
        vec![record],
    );
    let canonical = session_store::ingest(&conn, &session, None, SessionOrigin::Import)
        .expect("seed session")
        .to_string();
    let row: i64 = conn
        .query_row(
            "SELECT id FROM sessions WHERE global_id=?1",
            [canonical.as_str()],
            |r| r.get(0),
        )
        .expect("session row");
    let attachment = |data: &[u8], name: &str| StoredAttachment {
        hash: attachment_hash(data),
        media_type: "image/png".into(),
        name: Some(name.into()),
        at: None,
        data: data.to_vec(),
    };
    session_log::replace_session_attachments(&conn, row, &[attachment(b"old-bytes", "old.png")])
        .expect("attach old");
    let old = session_store::load(&conn, &SessionId::new(&canonical).expect("id"))
        .expect("load old")
        .expect("old session");
    let expected = store::snapshot_revision(&conn, row, &old.body).expect("old revision");

    let new_bytes = b"new-bytes".to_vec();
    let new_hash = attachment_hash(&new_bytes);
    let mut replacement = Session::from_events(
        SessionId::new("snapshot").expect("id"),
        "claude",
        vec![
            SessionEvent::Message {
                role: MessageRole::User,
                text: "new-body".into(),
                at: None,
            },
            SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("new.png".into()),
                at: None,
                hash: new_hash.clone(),
                bytes: new_bytes.len() as u64,
            },
        ],
    );
    replacement.attachments.insert(new_hash, new_bytes);
    let writer = schema::open_at(&path).expect("writer archive");
    let fired = Arc::new(AtomicBool::new(false));
    let fired_in = Arc::clone(&fired);
    conn.create_scalar_function(
        "sivtr_test_replace_snapshot",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8,
        move |context| {
            let id: i64 = context.get(0)?;
            if !fired_in.swap(true, Ordering::SeqCst) {
                session_store::ingest(&writer, &replacement, None, SessionOrigin::Import).map_err(
                    |error| {
                        rusqlite::Error::UserFunctionError(Box::new(std::io::Error::other(
                            format!("{error:#}"),
                        )))
                    },
                )?;
            }
            Ok(id)
        },
    )
    .expect("register snapshot replacement");
    conn.execute_batch(
        "CREATE TEMP VIEW sessions AS
         SELECT sivtr_test_replace_snapshot(id) AS id, global_id FROM main.sessions;",
    )
    .expect("shadow sessions read");

    let selected = op(
        &conn,
        json!({"op": "selection", "refs": [format!("session/{canonical}/1")]}),
    );
    assert!(
        fired.load(Ordering::SeqCst),
        "the concurrent replacement must run while selection holds its snapshot"
    );
    assert_eq!(
        selected["items"][0]["revision"], expected,
        "selection must hash the body and attachment descriptors from one snapshot"
    );
    let value = selected["items"][0]["value"].to_string();
    assert!(value.contains("old-output"), "{value}");
    assert!(!value.contains("new-body"), "{value}");
    let current = session_log::load(&conn, &SessionId::new(&canonical).expect("id"))
        .expect("reload")
        .expect("current session");
    assert!(
        matches!(current.body, crate::session::SessionBody::Events { .. }),
        "the concurrent replacement committed"
    );
}
