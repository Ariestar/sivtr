use super::{execute, interactive, store};
use crate::archive::{schema, session_store, SessionOrigin};
use crate::record::MessageRole;
use crate::session::{attachment_hash, Session, SessionEvent, SessionId};
use rusqlite::Connection;
use serde_json::{json, Value};

fn seed(conn: &Connection, text: &str) -> String {
    let mut s = Session::from_events(
        SessionId::new("demo").expect("id"),
        "claude",
        vec![
            SessionEvent::Message {
                role: MessageRole::User,
                text: text.into(),
                at: None,
            },
            SessionEvent::Message {
                role: MessageRole::Assistant,
                text: "answer".into(),
                at: None,
            },
        ],
    );
    s.source_path = Some("demo.jsonl".into());
    session_store::ingest(conn, &s, None, SessionOrigin::Native)
        .expect("seed demo")
        .to_string()
}
fn db() -> Connection {
    let db = Connection::open_in_memory().expect("archive");
    schema::init_schema(&db).expect("schema");
    seed(&db, "question");
    db
}
fn op(c: &Connection, q: Value) -> Value {
    execute(c, q).expect("valid studio request")
}

#[test]
fn frozen_history_survives_reingest_and_rebuilding_the_cache() {
    let dir = tempfile::tempdir().expect("home");
    let path = schema::db_path_in(dir.path());
    let c = schema::open_at(&path).expect("open");
    let id = seed(&c, "old");
    let first = op(&c, json!({"op":"capture","source":id,"name":"work"}));
    seed(&c, "new");
    let now = op(&c, json!({"op":"capture","source":"claude/demo"}));
    assert_ne!(first["revision"], now["revision"]);
    drop(c);
    std::fs::remove_file(&path).expect("discard derived archive");
    let c = schema::open_at(&path).expect("fresh archive");
    let views = op(&c, json!({"op":"views"}));
    let restored = op(&c, json!({"op":"show","revision":views[0]["revision"]}));
    assert_eq!(restored, first);
}

#[test]
fn view_cas_undo_redo_and_checkpoint_do_not_mutate_the_source() {
    let c = db();
    let first = op(
        &c,
        json!({"op":"capture","source":"claude/demo","name":"work"}),
    );
    let base = &first["revision"];
    op(
        &c,
        json!({"op":"checkpoint","revision":base,"name":"start"}),
    );
    let edit = json!({"op":"edit","revision":base,"edits":[{"action":"mask","index":1,"path":"/text"}],"name":"work","expected":base});
    let second = op(&c, edit.clone());
    assert_eq!(second["items"][0]["value"]["text"], "[masked]");
    assert!(execute(&c, edit).is_err());
    assert_eq!(
        op(
            &c,
            json!({"op":"undo","name":"work","expected":second["revision"]})
        ),
        first
    );
    assert_eq!(
        op(&c, json!({"op":"redo","name":"work","expected":base})),
        second
    );
    assert_eq!(
        op(
            &c,
            json!({"op":"restore","checkpoint":"start","name":"branch"})
        ),
        first
    );
    assert_eq!(
        op(&c, json!({"op":"capture","source":"claude/demo"})),
        first
    );
    assert_eq!(
        op(&c, json!({"op":"history","name":"work"}))
            .as_array()
            .expect("reflog")
            .len(),
        4
    );
    let child = op(&c, json!({"op":"fork","revision":second["revision"]}));
    assert_eq!(
        op(&c, json!({"op":"capture","source":child["session_id"]}))["items"][0]["value"]["text"],
        "[masked]"
    );
}

#[test]
fn selected_parts_do_not_disclose_siblings_and_repetitions_are_explicit() {
    let c = db();
    let src = op(&c, json!({"op":"capture","source":"claude/demo"}));
    let id = src["items"][0]["source"].as_str().expect("id");
    let piece = op(
        &c,
        json!({"op":"selection","refs":[format!("session/{id}/1/p1")]}),
    );
    assert!(piece.to_string().contains("question"));
    assert!(!piece.to_string().contains("answer"));
    let twice = op(
        &c,
        json!({"op":"compose","revisions":[piece["revision"],piece["revision"]]}),
    );
    assert_eq!(twice["items"].as_array().expect("items").len(), 2);
    op(
        &c,
        json!({"op":"mark","revision":twice["revision"],"kind":"pin","index":2,"label":"reuse"}),
    );
    assert_eq!(
        op(&c, json!({"op":"pinned","revision":twice["revision"]})),
        piece
    );
    assert!(execute(
        &c,
        json!({"op":"selection","refs":[format!("other:session/{id}/1")]})
    )
    .is_err());
}

#[test]
fn orphan_collection_never_breaks_a_frozen_version() {
    let c = db();
    let first = op(&c, json!({"op":"capture","source":"claude/demo"}));
    let image = op(
        &c,
        json!({"op":"attachment_attach","revision":first["revision"],"data":"YWJj","media_type":"image/png"}),
    );
    let hash = attachment_hash(b"abc");
    let twice = op(
        &c,
        json!({"op":"compose","revisions":[image["revision"],image["revision"]]}),
    );
    assert_eq!(
        op(&c, json!({"op":"attachment_refs","hash":hash}))["count"],
        3
    );
    let orphan = store::put_blob(&c, b"orphan").expect("orphan");
    c.execute("UPDATE studio.blobs SET touched=0", [])
        .expect("age blobs");
    assert_eq!(op(&c, json!({"op":"attachment_gc"}))["count"], 1);
    assert!(store::blob(&c, &orphan).is_ok());
    op(&c, json!({"op":"attachment_gc","apply":true}));
    assert!(store::blob(&c, &orphan).is_err());
    assert_eq!(store::blob(&c, &hash).expect("retained blob"), b"abc");
    let branch = op(&c, json!({"op":"fork","revision":twice["revision"]}));
    assert_ne!(branch["session_id"], first["items"][0]["source"]);
}

#[test]
fn interactive_clients_cannot_execute_or_publish() {
    let c = db();
    for op in [
        "continue",
        "retry",
        "replica_push",
        "share_snapshot",
        "workspace_restore",
        "attachment_gc",
    ] {
        let e = interactive(&c, json!({"op":op})).expect_err("restricted operation");
        assert!(e.to_string().contains("not available"));
    }
}
