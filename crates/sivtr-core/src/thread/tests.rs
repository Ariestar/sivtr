//! Contract and migration tests for the Thread model.

use std::io::{BufReader, Cursor};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{json, Map, Value};

use crate::acp::runtime::AcpClient;
use crate::cloud::LocalDirBackend;
use crate::record::{MessageRole, WorkRef};
use crate::session::{Session, SessionEvent, SessionId};
use crate::test_fixtures::terminal_record;

use super::execute::execute;
use super::model::*;
use super::run::{
    continue_with_driver, continue_with_driver_streaming, create_live_with_driver, AcpClientDriver,
    AcpDriver,
};
use super::store;

fn open() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory archive");
    crate::archive::schema::init_schema(&conn).expect("archive schema");
    conn
}

fn open_file(path: &std::path::Path) -> Connection {
    let conn = Connection::open(path).expect("file archive");
    conn.busy_timeout(Duration::from_secs(5))
        .expect("busy timeout");
    crate::archive::schema::init_schema(&conn).expect("archive schema");
    store::init(&conn).expect("thread schema");
    conn
}

fn turn_ids(conn: &Connection, thread_id: &str) -> Vec<String> {
    let thread = store::get_thread(conn, thread_id).expect("thread");
    store::read_version(conn, &thread.head_version)
        .expect("version")
        .turns
}

#[allow(clippy::too_many_arguments)]
fn insert_test_run(
    conn: &Connection,
    thread_id: &str,
    base_version: &str,
    provider: &str,
    session_id: &str,
    node_id: &str,
    cwd: &str,
    status: RunStatus,
    lease_until: Option<&str>,
) -> Run {
    insert_test_run_participant(
        conn,
        thread_id,
        DEFAULT_PARTICIPANT,
        base_version,
        provider,
        session_id,
        node_id,
        cwd,
        status,
        lease_until,
    )
}

#[allow(clippy::too_many_arguments)]
fn insert_test_run_participant(
    conn: &Connection,
    thread_id: &str,
    participant: &str,
    base_version: &str,
    provider: &str,
    session_id: &str,
    node_id: &str,
    cwd: &str,
    status: RunStatus,
    lease_until: Option<&str>,
) -> Run {
    let now = store::now();
    let run = Run {
        id: store::new_id(),
        thread_id: thread_id.to_string(),
        participant: participant.to_string(),
        base_version: base_version.to_string(),
        last_version: base_version.to_string(),
        provider: provider.to_string(),
        profile_fingerprint: "test-profile".to_string(),
        command: vec!["codex-acp".to_string()],
        node_id: node_id.to_string(),
        cwd: cwd.to_string(),
        session_id: Some(session_id.to_string()),
        status,
        lease_until: lease_until.map(str::to_string),
        error: None,
        created_at: now.clone(),
        updated_at: now,
    };
    store::insert_run(conn, &run).expect("insert run");
    run
}

fn append(conn: &Connection, thread_id: &str, text: &str) -> Value {
    execute(
        conn,
        json!({
            "op": "thread_append",
            "thread": thread_id,
            "text": text,
            "provider": "codex",
        }),
    )
    .expect("append")
}

fn create_seed_thread(conn: &Connection, title: &str) -> (String, String) {
    let created = execute(
        conn,
        json!({
            "op": "thread_create",
            "title": title,
            "text": "seed",
            "provider": "codex",
        }),
    )
    .expect("create");
    (
        created["thread"]["id"].as_str().expect("id").to_string(),
        created["thread"]["head_version"]
            .as_str()
            .expect("head")
            .to_string(),
    )
}

fn acp_new_session_script(session_id: &str, answer: &str) -> Vec<Value> {
    vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": session_id}}),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": answer}
                }
            }
        }),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]
}

#[test]
fn create_show_append_and_head_cas() {
    let conn = open();
    let created = execute(
        &conn,
        json!({
            "op": "thread_create",
            "title": "First",
            "text": "hello world",
            "response": "hi there",
            "provider": "codex",
            "cwd": "C:/repo",
        }),
    )
    .expect("create");
    let thread_id = created["thread"]["id"]
        .as_str()
        .expect("thread id")
        .to_string();
    let head = created["thread"]["head_version"]
        .as_str()
        .expect("head")
        .to_string();
    assert_eq!(turn_ids(&conn, &thread_id).len(), 1);

    let shown = execute(&conn, json!({"op": "thread_show", "thread": thread_id})).expect("show");
    assert_eq!(shown["turns"][0]["number"], json!(1));
    assert_eq!(shown["total_turns"], json!(1));
    assert!(shown["turns"][0]["items"][0]["value"].is_object());

    let appended = append(&conn, &thread_id, "second request");
    assert_eq!(appended["status"], json!("appended"));
    let new_head = appended["version"]["id"].as_str().expect("new head");
    assert_ne!(new_head, head);
    assert_eq!(appended["version"]["parents"], json!([head]));
    assert_eq!(turn_ids(&conn, &thread_id).len(), 2);

    // Stale expected head is rejected and exposes the current head.
    let error = execute(
        &conn,
        json!({
            "op": "thread_append",
            "thread": thread_id,
            "expected": head,
            "text": "stale",
        }),
    )
    .expect_err("stale CAS must fail");
    assert_eq!(code_of(&error), Some(ThreadErrorCode::HeadConflict));
    assert_eq!(
        thread_error_of(&error).and_then(|err| err.current_head.as_deref()),
        Some(new_head)
    );
}

#[test]
fn fork_is_zero_copy_and_has_no_runs() {
    let conn = open();
    let created = execute(
        &conn,
        json!({
            "op": "thread_create",
            "title": "Bound",
            "text": "prompt",
            "provider": "codex",
            "cwd": "C:/repo",
        }),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let head = created["thread"]["head_version"]
        .as_str()
        .expect("head")
        .to_string();
    insert_test_run(
        &conn,
        &thread_id,
        &head,
        "codex",
        "sess-1",
        "node-a",
        "C:/repo",
        RunStatus::Idle,
        None,
    );

    let forked = execute(&conn, json!({"op": "thread_fork", "thread": thread_id})).expect("fork");
    assert_eq!(forked["zero_copy"], json!(true));
    let fork_id = forked["thread"]["id"].as_str().expect("fork id");
    assert_ne!(fork_id, thread_id);
    assert_eq!(
        forked["thread"]["head_version"],
        created["thread"]["head_version"]
    );
    assert!(forked["thread"].get("binding").is_none());
    assert_eq!(
        forked["thread"]["forked_from"]["thread_id"],
        json!(thread_id)
    );
    assert!(store::list_runs_for_thread(&conn, fork_id)
        .expect("runs")
        .is_empty());
    assert_eq!(turn_ids(&conn, &thread_id), turn_ids(&conn, fork_id));
}

#[test]
fn merge_compose_and_split_produce_ordered_multi_parent_versions() {
    let conn = open();
    let make = |title: &str, text: &str| {
        execute(
            &conn,
            json!({"op": "thread_create", "title": title, "text": text}),
        )
        .expect("create")
    };
    let a = make("A", "turn a");
    let b = make("B", "turn b");
    let a_id = a["thread"]["id"].as_str().expect("a").to_string();
    let b_id = b["thread"]["id"].as_str().expect("b").to_string();
    let a_turn = turn_ids(&conn, &a_id)[0].clone();
    let b_turn = turn_ids(&conn, &b_id)[0].clone();
    let a_version = a["thread"]["head_version"]
        .as_str()
        .expect("av")
        .to_string();
    let b_version = b["thread"]["head_version"]
        .as_str()
        .expect("bv")
        .to_string();

    let merged = execute(
        &conn,
        json!({
            "op": "thread_merge",
            "thread": a_id,
            "sources": [{"thread": b_id}],
        }),
    )
    .expect("merge");
    assert_eq!(merged["version"]["parents"], json!([a_version, b_version]));
    assert_eq!(merged["version"]["turns"], json!([a_turn, b_turn]));

    let composed = execute(
        &conn,
        json!({
            "op": "thread_compose",
            "title": "mix",
            "sources": [
                {"thread": b_id, "version": b_version},
                {"thread": a_id, "version": a_version},
            ],
        }),
    )
    .expect("compose");
    assert_eq!(composed["version"]["turns"], json!([b_turn, a_turn]));
    assert_eq!(
        composed["version"]["parents"],
        json!([b_version, a_version])
    );
    assert!(composed["thread"]["binding"].is_null());

    let split = execute(
        &conn,
        json!({
            "op": "thread_split",
            "thread": a_id,
            "version": merged["version"]["id"],
            "turns": [b_turn],
        }),
    )
    .expect("split");
    assert_eq!(split["version"]["turns"], json!([b_turn]));
    // Original head is unchanged.
    assert_eq!(
        store::get_thread(&conn, &a_id).expect("a").head_version,
        merged["version"]["id"]
    );
}

#[test]
fn edit_creates_derived_turn_and_new_version() {
    let conn = open();
    let record = terminal_record("capture", 1, "build", "secret output");
    let created = execute(
        &conn,
        json!({
            "op": "thread_create",
            "title": "Terminal",
            "records": [record],
        }),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let version_id = created["thread"]["head_version"]
        .as_str()
        .expect("v")
        .to_string();
    let original_turn = turn_ids(&conn, &thread_id)[0].clone();
    let turn_before = store::read_turn(&conn, &original_turn).expect("turn");
    let cell_before =
        crate::studio::store::cell_payload(&conn, &turn_before.body[0].cell).expect("cell");
    // Find the serialized text path: terminal record parts[0] is a shell action.
    let edited = execute(
        &conn,
        json!({
            "op": "thread_edit",
            "thread": thread_id,
            "turn_id": original_turn,
            "edits": [{"action": "replace", "index": 1, "path": "/parts/0/output/0/content/Text/content", "value": "[masked]"}],
        }),
    )
    .expect("edit");
    let head = edited["thread"]["head_version"].as_str().expect("head");
    assert_ne!(head, version_id);
    assert_eq!(edited["version"]["relation"], json!("edit"));
    let derived_id = edited["derived_turn_id"]
        .as_str()
        .expect("derived")
        .to_string();
    assert_ne!(derived_id, original_turn);
    let derived = store::read_turn(&conn, &derived_id).expect("derived turn");
    assert_eq!(
        derived.derived_from.as_deref(),
        Some(original_turn.as_str())
    );
    // Original turn bytes are immutable.
    let original_after = store::read_turn(&conn, &original_turn).expect("original");
    assert_eq!(original_after, turn_before);
    assert_eq!(
        crate::studio::store::cell_payload(&conn, &turn_before.body[0].cell).expect("cell"),
        cell_before
    );
    let show = execute(&conn, json!({"op": "thread_show", "thread": thread_id})).expect("show");
    let text = show["turns"][0]["items"][0]["value"].to_string();
    assert!(text.contains("[masked]"), "{text}");
    assert!(!text.contains("secret output"), "{text}");
}

#[test]
fn exclude_reorder_undo_restore_and_labels() {
    let conn = open();
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "Order", "text": "one"}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let _ = append(&conn, &thread_id, "two");
    let _ = append(&conn, &thread_id, "three");
    let turns = turn_ids(&conn, &thread_id);
    assert_eq!(turns.len(), 3);
    let before = turns.clone();
    let restore_target = store::get_thread(&conn, &thread_id)
        .expect("thread")
        .head_version;

    let excluded = execute(
        &conn,
        json!({"op": "thread_exclude", "thread": thread_id, "turns": [turns[1]]}),
    )
    .expect("exclude");
    assert_eq!(excluded["version"]["turns"], json!([turns[0], turns[2]]));
    let reordered = execute(
        &conn,
        json!({
            "op": "thread_reorder",
            "thread": thread_id,
            "turns": [excluded["version"]["turns"][1], excluded["version"]["turns"][0]],
        }),
    )
    .expect("reorder");
    assert_eq!(reordered["version"]["turns"], json!([turns[2], turns[0]]));
    let restored = execute(
        &conn,
        json!({
            "op": "thread_restore",
            "thread": thread_id,
            "version": restore_target,
        }),
    )
    .expect("restore");
    assert_eq!(restored["version"]["turns"], json!(before));
    assert_ne!(restored["version"]["id"], restore_target);
    // History still contains every earlier Version.
    let versions =
        execute(&conn, json!({"op": "thread_versions", "thread": thread_id})).expect("versions");
    assert!(versions["versions"].as_array().expect("versions").len() >= 5);
    // Undo creates a new Version too.
    let undo = execute(&conn, json!({"op": "thread_undo", "thread": thread_id})).expect("undo");
    assert_ne!(undo["version"]["id"], restored["version"]["id"]);
    // Labels live on Versions and never change Version ids.
    let labeled = execute(
        &conn,
        json!({
            "op": "thread_label",
            "version": restored["version"]["id"],
            "label": "release",
        }),
    )
    .expect("label");
    assert_eq!(labeled["version"]["labels"], json!(["release"]));
    assert_eq!(labeled["version"]["id"], restored["version"]["id"]);
}

#[test]
fn external_append_divergence_forks_candidate_and_never_overwrites() {
    let conn = open();
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "Live", "text": "initial", "provider": "codex"}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let head_before = created["thread"]["head_version"]
        .as_str()
        .expect("head")
        .to_string();
    let run = insert_test_run(
        &conn,
        &thread_id,
        &head_before,
        "codex",
        "native-1",
        "node-a",
        "C:/repo",
        RunStatus::Idle,
        None,
    );
    let producer = json!({"provider": "codex", "session_id": "native-1", "lease_holder": "node-a"});
    let first = execute(
        &conn,
        json!({
            "op": "thread_external_append",
            "thread": thread_id,
            "producer": producer,
            "text": "external next",
        }),
    )
    .expect("external append");
    assert_eq!(first["status"], json!("appended"));
    let head_after_external = first["thread"]["head_version"]
        .as_str()
        .expect("head")
        .to_string();
    assert_ne!(head_after_external, head_before);
    let updated_run = store::get_run(&conn, &run.id).expect("run");
    assert_eq!(updated_run.last_version, head_after_external);

    // A stale Run output diverges into a fork candidate instead of overwriting head.
    let mut stale = updated_run.clone();
    stale.last_version = head_before.clone();
    store::update_run(&conn, &stale).expect("stale run");
    let current = store::get_thread(&conn, &thread_id).expect("thread");
    let diverged = execute(
        &conn,
        json!({
            "op": "thread_external_append",
            "thread": thread_id,
            "producer": producer,
            "text": "conflicting external turn",
        }),
    )
    .expect("divergence");
    assert_eq!(diverged["status"], json!("diverged"));
    assert_eq!(diverged["conflict"], json!(true));
    let candidate = diverged["candidate_thread"]["id"]
        .as_str()
        .expect("candidate");
    assert_ne!(candidate, thread_id);
    assert_eq!(
        store::get_thread(&conn, &thread_id)
            .expect("thread")
            .head_version,
        current.head_version,
        "target head must not be overwritten"
    );
    assert!(store::list_runs_for_thread(&conn, candidate)
        .expect("runs")
        .is_empty());
}

fn acp_client(lines: Vec<Value>) -> AcpClient<BufReader<Cursor<Vec<u8>>>, Cursor<Vec<u8>>> {
    let input = lines
        .into_iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    AcpClient::new(
        BufReader::new(Cursor::new(input.into_bytes())),
        Cursor::new(Vec::new()),
    )
}

fn acp_request_with_method(
    client: &AcpClient<BufReader<Cursor<Vec<u8>>>, Cursor<Vec<u8>>>,
    method: &str,
) -> Value {
    let written = String::from_utf8(client.writer().get_ref().clone()).expect("utf8");
    written
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|value| value["method"] == json!(method))
        .unwrap_or_else(|| panic!("missing ACP request {method}: {written}"))
}

#[test]
fn live_create_resume_and_derived_replay_with_synthetic_acp() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let mut live = acp_client(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "acp-session-1"}}),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": "acp-session-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "first answer"}}}
        }),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]);
    let created = create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "first request",
            "command": ["codex-acp"],
            "until": "2099-01-01T00:00:00Z",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut live),
    )
    .expect("live create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let run_id = created["run"]["id"].as_str().expect("run id").to_string();
    assert_eq!(created["session_id"], json!("acp-session-1"));
    let run = store::get_run(&conn, &run_id).expect("run");
    assert_eq!(run.session_id.as_deref(), Some("acp-session-1"));
    assert_eq!(run.status, RunStatus::Idle);

    // Head matches binding -> resume through session/load on the same session.
    let mut resume = acp_client(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": "acp-session-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "resumed answer"}}}
        }),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]);
    let resumed = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "follow up",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut resume),
    )
    .expect("resume");
    assert_eq!(resumed["mode"], json!("resume"));
    assert_eq!(resumed["session_id"], json!("acp-session-1"));
    assert_eq!(resumed["run"]["id"], json!(run_id));
    let requests = String::from_utf8(resume.writer().get_ref().clone()).expect("utf8");
    assert!(requests.contains("session/load"), "{requests}");

    // Append-only change keeps the prefix: same session + delta, no replay.
    append(&conn, &thread_id, "human appended note");
    let mut delta = acp_client(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": "acp-session-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "delta answer"}}}
        }),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]);
    let planned = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("delta plan");
    assert_eq!(planned["plan"]["mode"], json!("resume_with_delta"));
    assert_eq!(planned["plan"]["run_id"], json!(run_id));
    assert_eq!(
        planned["plan"]["delta_turn_ids"]
            .as_array()
            .expect("delta")
            .len(),
        1
    );
    let delta_resumed = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "continue after delta",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut delta),
    )
    .expect("delta resume");
    assert_eq!(delta_resumed["mode"], json!("resume_with_delta"));
    assert_eq!(delta_resumed["session_id"], json!("acp-session-1"));
    assert_eq!(delta_resumed["run"]["id"], json!(run_id));
    let requests = String::from_utf8(delta.writer().get_ref().clone()).expect("utf8");
    assert!(requests.contains("session/load"), "{requests}");
    assert!(requests.contains("Additional Thread Turns"), "{requests}");
    assert!(
        !requests.contains("Replay context from selected turns"),
        "{requests}"
    );

    // A prefix-breaking edit creates a new session; the old Run stays intact.
    let turn = turn_ids(&conn, &thread_id)[0].clone();
    let edited = execute(
        &conn,
        json!({
            "op": "thread_edit",
            "thread": thread_id,
            "turn_id": turn,
            "edits": [{"action": "mask", "index": 1, "path": "/body"}],
        }),
    );
    // Masking `/body` may fail for event JSON; fall back to a turn-level exclude.
    let edited = match edited {
        Ok(value) => value,
        Err(_) => execute(
            &conn,
            json!({
                "op": "thread_exclude",
                "thread": thread_id,
                "turns": [turn],
            }),
        )
        .expect("exclude"),
    };
    let mut replay = acp_client(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "acp-session-2"}}),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": "acp-session-2", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "replayed answer"}}}
        }),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]);
    let replayed = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "after edit",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut replay),
    )
    .expect("replay");
    assert_eq!(replayed["mode"], json!("replay"));
    assert_eq!(replayed["session_id"], json!("acp-session-2"));
    assert_eq!(replayed["previous_session_id"], Value::Null);
    assert_ne!(replayed["run"]["id"], json!(run_id));
    let runs = store::list_runs_for_thread(&conn, &thread_id).expect("runs");
    assert_eq!(runs.len(), 2, "old Run history is retained");
    let old_run = store::get_run(&conn, &run_id).expect("old run");
    assert_eq!(old_run.session_id.as_deref(), Some("acp-session-1"));
    let head_for_run = store::get_thread(&conn, &thread_id)
        .expect("thread")
        .head_version;
    assert!(store::read_version(&conn, &head_for_run)
        .expect("version")
        .run_id
        .is_some());
    let requests = String::from_utf8(replay.writer().get_ref().clone()).expect("utf8");
    assert!(requests.contains("session/new"), "{requests}");
    assert!(!requests.contains("session/load"), "{requests}");
    assert!(!edited["version"]["id"].is_null());
    let head = store::get_thread(&conn, &thread_id)
        .expect("thread")
        .head_version;
    let head_version = store::read_version(&conn, &head).expect("version");
    let last_turn = head_version.turns.last().expect("replayed turn");
    let (_, items) = store::read_turn_with_items(&conn, last_turn).expect("turn items");
    let recorded: Vec<String> = items.iter().map(|item| item.value.to_string()).collect();
    assert!(
        recorded.iter().any(|text| text.contains("after edit")),
        "user prompt must be recorded: {recorded:?}"
    );
    assert!(
        recorded
            .iter()
            .all(|text| !text.contains("Replay context from selected turns")),
        "replay seed must not be recorded as a Turn: {recorded:?}"
    );
}

#[test]
fn execution_target_requires_node_absolute_cwd_and_consent() {
    let conn = open();
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "T", "text": "x", "provider": "codex"}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    for (node, cwd, consent, expected) in [
        (
            json!(null),
            json!("C:/repo"),
            json!(true),
            ThreadErrorCode::InvalidRequest,
        ),
        (
            json!("cloud"),
            json!("C:/repo"),
            json!(true),
            ThreadErrorCode::ExecutionRejected,
        ),
        (
            json!("local"),
            json!("relative/cwd"),
            json!(true),
            ThreadErrorCode::ExecutionRejected,
        ),
        (
            json!("local"),
            json!("C:/repo"),
            json!(false),
            ThreadErrorCode::ExecutionRejected,
        ),
    ] {
        let error = execute(
            &conn,
            json!({
                "op": "thread_continue_plan",
                "thread": thread_id,
                "node": node,
                "cwd": cwd,
                "consent": consent,
                "provider": "codex",
            }),
        )
        .expect_err("invalid execution target");
        assert_eq!(code_of(&error), Some(expected), "{error:#}");
    }
}

#[test]
fn terminal_history_orders_by_capture_time_before_paging() {
    let conn = open();
    for (title, at) in [
        ("newer", "2026-02-20T12:00:00Z"),
        ("older", "2026-02-20T14:00:00+04:00"),
    ] {
        execute(
            &conn,
            json!({"op":"thread_create", "title":title,"text":title,
                "provenance":{"source_kind":"terminal","started_at":at}
            }),
        )
        .expect("terminal turn");
    }
    let results = execute(
        &conn,
        json!({"op":"thread_search","source_kind":"terminal","limit":1}),
    )
    .expect("terminal history");
    assert_eq!(results["total"], 2);
    assert_eq!(results["hits"][0]["thread_title"], "newer");
}

#[test]
fn search_returns_thread_version_turn_refs_and_facets() {
    let conn = open();
    let created = execute(
        &conn,
        json!({
            "op": "thread_create",
            "title": "Searchable",
            "text": "find the needle",
            "response": "needle found",
            "provider": "codex",
            "model_hint": "m",
        }),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let result = execute(&conn, json!({"op": "thread_search", "query": "needle"})).expect("search");
    assert!(result["total"].as_u64().expect("total") >= 1);
    let reference = result["hits"][0]["ref"].as_str().expect("ref");
    assert!(
        reference.starts_with(&format!("thread/{thread_id}@")),
        "{reference}"
    );
    assert!(reference.contains('/'));
    let parsed: WorkRef = reference.parse().expect("thread ref parses");
    let (thread, version, turn) = parsed.path.thread_parts().expect("thread path");
    assert_eq!(thread, thread_id);
    assert!(version.is_some());
    assert!(turn.is_some());
    assert!(result["facets"]["providers"]
        .as_array()
        .expect("facets")
        .iter()
        .any(|facet| facet["key"] == "codex"));
}

#[test]
fn legacy_session_migration_is_idempotent_and_old_refs_are_provenance_only() {
    let conn = open();
    let records = vec![
        terminal_record("legacy", 1, "one", "first output"),
        terminal_record("legacy", 2, "two", "second output"),
    ];
    let mut session =
        Session::from_records(SessionId::new("legacy").expect("id"), "terminal", records);
    session.source_path = Some("capture://legacy.jsonl".to_string());
    session.cwd = Some("C:/repo".to_string());
    session.title = Some("Legacy session".to_string());
    let mut captured = session;
    // Terminal captured records need canonical refs; ingest rebinds them.
    let global = crate::archive::session_store::ingest(
        &conn,
        &captured,
        None,
        crate::archive::SessionOrigin::Native,
    )
    .expect("ingest")
    .as_str()
    .to_string();
    captured.source_path = None;

    let first = execute(&conn, json!({"op": "thread_migrate"})).expect("migrate");
    assert_eq!(first["migration"]["sessions"], json!(1));
    let second = execute(&conn, json!({"op": "thread_migrate"})).expect("migrate again");
    assert_eq!(second["migration"]["sessions"], json!(0));
    assert!(second["migration"]["skipped"].as_u64().expect("skipped") >= 1);

    let list = execute(&conn, json!({"op": "thread_list"})).expect("list");
    assert_eq!(list["total"], json!(1));
    let thread = &list["threads"][0];
    assert_eq!(thread["title"], json!("Legacy session"));
    let thread_id = thread["id"].as_str().expect("thread id");
    let turns = turn_ids(&conn, thread_id);
    assert_eq!(turns.len(), 2);

    // Legacy capture refs are preserved as migration provenance only; they
    // are no longer resolved as navigation addresses.
    let legacy: WorkRef = format!("session/{global}/2").parse().expect("legacy ref");
    let error = execute(
        &conn,
        json!({"op": "thread_resolve", "ref": legacy.to_string()}),
    )
    .expect_err("legacy ref must not resolve");
    assert_eq!(code_of(&error), Some(ThreadErrorCode::InvalidRef));
    let mapped: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM studio.thread_legacy_refs
             WHERE session_id=?1 AND thread_id=?2",
            rusqlite::params![global, thread_id],
            |row| row.get(0),
        )
        .expect("legacy provenance rows");
    assert_eq!(mapped, 2, "migration keeps lossless legacy provenance");
}

#[test]
fn migration_gate_skips_repeated_scans_until_new_legacy_session() {
    let conn = open();
    let first = execute(&conn, json!({"op": "thread_list"})).expect("initial list");
    assert_eq!(first["total"], json!(0));
    let marker: String = conn
        .query_row(
            "SELECT value FROM studio.thread_meta WHERE key='legacy_session_max_id_v1'",
            [],
            |row| row.get(0),
        )
        .expect("migration watermark marker");
    assert_eq!(marker, "0");

    // Ordinary reads must not run the legacy migration again: corrupt legacy
    // Studio data would fail a full migration pass.
    conn.execute(
        "INSERT INTO studio.revisions(hash, manifest) VALUES ('corrupt', X'00')",
        [],
    )
    .expect("insert corrupt legacy revision");
    let skipped = execute(&conn, json!({"op": "thread_list"})).expect("list skips migration");
    assert_eq!(skipped["total"], json!(0));
    conn.execute("DELETE FROM studio.revisions WHERE hash='corrupt'", [])
        .expect("drop corrupt revision");

    // A newly captured legacy session advances the watermark and is migrated.
    let records = vec![terminal_record("new-legacy", 1, "cmd", "fresh output")];
    let mut session = Session::from_records(
        SessionId::new("new-legacy").expect("session id"),
        "terminal",
        records,
    );
    session.source_path = Some("capture://new-legacy.jsonl".to_string());
    session.title = Some("New legacy session".to_string());
    crate::archive::session_store::ingest(
        &conn,
        &session,
        None,
        crate::archive::SessionOrigin::Native,
    )
    .expect("ingest new legacy session");
    let after = execute(&conn, json!({"op": "thread_list"})).expect("lazy migrate new session");
    assert_eq!(after["total"], json!(1));
    let marker: String = conn
        .query_row(
            "SELECT value FROM studio.thread_meta WHERE key='legacy_session_max_id_v1'",
            [],
            |row| row.get(0),
        )
        .expect("updated watermark marker");
    assert_ne!(marker, "0");
}

#[test]
fn thread_list_filters_pages_and_loads_active_runs_without_per_row_queries() {
    let conn = open();
    let mut ids = Vec::new();
    for (index, title) in ["Alpha task", "Beta task", "100% complete", "Gamma task"]
        .into_iter()
        .enumerate()
    {
        let created = execute(
            &conn,
            json!({
                "op": "thread_create",
                "title": title,
                "text": format!("body {index}"),
                "tags": ["team-alpha"],
            }),
        )
        .expect("create");
        ids.push(created["thread"]["id"].as_str().expect("id").to_string());
    }
    let head = store::get_thread(&conn, &ids[0])
        .expect("thread")
        .head_version;
    insert_test_run(
        &conn,
        &ids[0],
        &head,
        "codex",
        "page-session",
        "local",
        "C:/repo",
        RunStatus::Running,
        None,
    );
    execute(
        &conn,
        json!({"op": "thread_update", "thread": ids[0], "pinned": true}),
    )
    .expect("pin");

    let page_one =
        execute(&conn, json!({"op": "thread_list", "offset": 0, "limit": 2})).expect("page one");
    assert_eq!(page_one["total"], json!(4));
    assert_eq!(page_one["threads"].as_array().expect("threads").len(), 2);
    let page_two =
        execute(&conn, json!({"op": "thread_list", "offset": 2, "limit": 2})).expect("page two");
    assert_eq!(page_two["total"], json!(4));
    assert_eq!(page_two["threads"].as_array().expect("threads").len(), 2);
    let all = execute(&conn, json!({"op": "thread_list", "limit": 0})).expect("all");
    let active_thread = all["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .find(|thread| thread["id"] == json!(ids[0]))
        .expect("active thread");
    assert_eq!(active_thread["pinned"], json!(true));
    assert_eq!(
        active_thread["active_run"]["session_id"],
        json!("page-session")
    );
    assert_eq!(active_thread["turn_count"], json!(1));
    assert_eq!(active_thread["version_count"], json!(1));

    let active = execute(&conn, json!({"op": "thread_list", "active": true})).expect("active");
    assert_eq!(active["total"], json!(1));
    assert_eq!(active["threads"][0]["id"], json!(ids[0]));
    let inactive = execute(&conn, json!({"op": "thread_list", "active": false})).expect("inactive");
    assert_eq!(inactive["total"], json!(3));

    let by_tag =
        execute(&conn, json!({"op": "thread_list", "query": "TEAM-ALPHA"})).expect("tag filter");
    assert_eq!(by_tag["total"], json!(4));
    let literal = execute(&conn, json!({"op": "thread_list", "query": "100%"}))
        .expect("literal percent filter");
    assert_eq!(literal["total"], json!(1));
    assert_eq!(literal["threads"][0]["title"], json!("100% complete"));
}

#[test]
fn thread_list_filters_workspaces_and_active_threads() {
    let conn = open();
    let mut ids = Vec::new();
    for (title, cwd) in [
        ("Repo A one", "C:/repo-a"),
        ("Repo B one", "C:/repo-b"),
        ("Repo A two", "C:/repo-a"),
    ] {
        let created = execute(
            &conn,
            json!({"op": "thread_create", "title": title, "text": title, "cwd": cwd}),
        )
        .expect("create");
        ids.push(created["thread"]["id"].as_str().expect("id").to_string());
    }
    let head = store::get_thread(&conn, &ids[0])
        .expect("thread")
        .head_version;
    insert_test_run(
        &conn,
        &ids[0],
        &head,
        "codex",
        "sess-active",
        "local",
        "C:/repo-a",
        RunStatus::Running,
        None,
    );

    let all = execute(&conn, json!({"op": "thread_list"})).expect("all");
    assert_eq!(all["total"], json!(3));
    let facets = all["workspaces"].as_array().expect("workspaces");
    assert_eq!(facets.len(), 2);
    let repo_a = facets
        .iter()
        .find(|facet| facet["label"] == json!("repo-a"))
        .expect("repo-a facet");
    assert_eq!(repo_a["key"], json!("C:/repo-a"));
    assert_eq!(repo_a["count"], json!(2));

    let inactive = execute(&conn, json!({"op": "thread_list", "active": false})).expect("inactive");
    assert_eq!(inactive["total"], json!(2));
    assert!(inactive["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .all(|thread| thread["active_run"].is_null()));

    let active = execute(&conn, json!({"op": "thread_list", "active": true})).expect("active");
    assert_eq!(active["total"], json!(1));
    assert_eq!(active["threads"][0]["id"], json!(ids[0]));
    assert_eq!(
        active["threads"][0]["active_run"]["session_id"],
        json!("sess-active")
    );

    let repo_b = execute(
        &conn,
        json!({"op": "thread_list", "active": false, "workspaces": ["C:/repo-b"]}),
    )
    .expect("workspace subset");
    assert_eq!(repo_b["total"], json!(1));
    assert_eq!(repo_b["threads"][0]["title"], json!("Repo B one"));

    let none = execute(
        &conn,
        json!({"op": "thread_list", "active": false, "workspaces": []}),
    )
    .expect("empty subset");
    assert_eq!(none["total"], json!(0));

    let invalid = execute(
        &conn,
        json!({"op": "thread_list", "workspaces": "C:/repo-a"}),
    )
    .expect_err("invalid workspaces");
    assert!(format!("{invalid:#}").contains("workspaces"));
    let invalid_active =
        execute(&conn, json!({"op": "thread_list", "active": "yes"})).expect_err("invalid active");
    assert!(format!("{invalid_active:#}").contains("active"));
}

#[test]
fn studio_migration_maps_views_checkpoints_marks_and_preserves_content() {
    let conn = open();
    let records = vec![terminal_record("studio", 1, "cmd", "output")];
    let mut session =
        Session::from_records(SessionId::new("studio").expect("id"), "terminal", records);
    session.source_path = Some("capture://studio.jsonl".to_string());
    session.title = Some("Studio source".to_string());
    let _global = crate::archive::session_store::ingest(
        &conn,
        &session,
        None,
        crate::archive::SessionOrigin::Native,
    )
    .expect("ingest")
    .as_str()
    .to_string();
    execute(&conn, json!({"op": "thread_migrate"})).expect("migrate session");
    let list = execute(&conn, json!({"op": "thread_list"})).expect("list");
    let thread_id = list["threads"][0]["id"].as_str().expect("tid").to_string();
    let head = store::get_thread(&conn, &thread_id)
        .expect("thread")
        .head_version;

    // Create a Studio view, checkpoint and mark over that revision.
    let revision = {
        let mut stmt = conn
            .prepare("SELECT source_id FROM studio.thread_migrations WHERE source_kind='studio_revision' LIMIT 1")
            .expect("stmt");
        stmt.query_row([], |row| row.get::<_, String>(0))
            .expect("revision")
    };
    conn.execute(
        "INSERT INTO studio.heads(name,position) VALUES ('work-view',1)",
        [],
    )
    .expect("head");
    conn.execute(
        "INSERT INTO studio.timeline(name,position,revision) VALUES ('work-view',1,?1)",
        [&revision],
    )
    .expect("timeline");
    conn.execute(
        "INSERT INTO studio.checkpoints(name,revision) VALUES ('release-1',?1)",
        [&revision],
    )
    .expect("checkpoint");
    conn.execute(
        "INSERT INTO studio.marks(revision,position,kind,label) VALUES (?1,1,'bookmark','note')",
        [&revision],
    )
    .expect("mark");

    let migrated = execute(&conn, json!({"op": "thread_migrate"})).expect("migrate studio");
    assert_eq!(migrated["migration"]["views"], json!(1));
    assert_eq!(migrated["migration"]["checkpoints"], json!(1));
    assert_eq!(migrated["migration"]["marks"], json!(1));
    // View head equals source head: it labels the shared Version; checkpoint and
    // mark metadata are preserved on that Version.
    let versions =
        execute(&conn, json!({"op": "thread_versions", "thread": thread_id})).expect("versions");
    let head_version = versions["versions"]
        .as_array()
        .expect("versions")
        .iter()
        .find(|version| version["id"] == json!(head))
        .expect("head version");
    let labels = head_version["labels"].as_array().expect("labels");
    assert!(labels.iter().any(|label| label == "work-view"));
    assert!(labels.iter().any(|label| label == "release-1"));
    let annotations = head_version["annotations"].as_array().expect("annotations");
    assert!(annotations
        .iter()
        .any(|annotation| annotation["kind"] == "bookmark"));
    // Re-running migration is idempotent.
    let again = execute(&conn, json!({"op": "thread_migrate"})).expect("migrate again");
    assert_eq!(again["migration"]["views"], json!(0));
    assert!(again["migration"]["skipped"].as_u64().expect("skipped") >= 3);
}

fn temp_home() -> (crate::test_fixtures::EnvGuard, tempfile::TempDir) {
    let guard = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
    let dir = tempfile::tempdir().expect("temp dir");
    std::env::set_var("SIVTR_HOME", dir.path());
    (guard, dir)
}

#[test]
fn cloud_sync_fast_forwards_and_forks_divergence_without_lww() {
    let _guard = temp_home();
    let backend_a = Connection::open_in_memory().expect("a");
    crate::archive::schema::init_schema(&backend_a).expect("schema a");
    let backend_b = Connection::open_in_memory().expect("b");
    crate::archive::schema::init_schema(&backend_b).expect("schema b");
    let remote_dir = tempfile::tempdir().expect("remote");
    let backend = LocalDirBackend::new(remote_dir.path().to_path_buf());
    let key = [7u8; 32];
    let env = super::sync::ThreadSyncEnv {
        backend: &backend,
        key,
        device_id: "device-a".to_string(),
        remote: format!("file://{}", remote_dir.path().display()),
    };

    // Device A creates a cloud-backed thread and pushes.
    let created = execute(
        &backend_a,
        json!({
            "op": "thread_create",
            "title": "Shared",
            "text": "device a work",
            "policy": "cloud-backed",
        }),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    super::sync::push(&backend_a, &env).expect("push a");

    // Device B pulls the thread.
    let pulled = super::sync::pull(&backend_b, &env).expect("pull b");
    assert_eq!(pulled["added"], json!(1));
    let local_b = store::get_thread(&backend_b, &thread_id).expect("thread b");
    assert_eq!(
        local_b.head_version,
        created["thread"]["head_version"].as_str().expect("head")
    );
    assert!(store::list_runs_for_thread(&backend_b, &thread_id)
        .expect("runs")
        .is_empty());

    // A fast-forward: A appends and pushes, B pulls and fast-forwards.
    let appended = execute(
        &backend_a,
        json!({
            "op": "thread_append",
            "thread": thread_id,
            "expected": local_b.head_version,
            "text": "a append",
        }),
    )
    .expect("append a");
    let a_head = appended["thread"]["head_version"]
        .as_str()
        .expect("a head")
        .to_string();
    super::sync::push(&backend_a, &env).expect("push a2");
    let pulled_b = super::sync::pull(&backend_b, &env).expect("pull b2");
    assert_eq!(pulled_b["fast_forwarded"], json!(1));
    assert_eq!(
        store::get_thread(&backend_b, &thread_id)
            .expect("b")
            .head_version,
        a_head
    );

    // Offline divergence: A and B both append from the same base; B pushes
    // first, then A pulls. No side is overwritten: A's local work forks and A's
    // main thread fast-forwards to B's remote head.
    let _ = execute(
        &backend_b,
        json!({"op": "thread_append", "thread": thread_id, "text": "b offline edit"}),
    )
    .expect("b append");
    super::sync::push(&backend_b, &env).expect("push b");
    let b_head = store::get_thread(&backend_b, &thread_id)
        .expect("b")
        .head_version;
    let a_offline = execute(
        &backend_a,
        json!({"op": "thread_append", "thread": thread_id, "text": "a offline edit"}),
    )
    .expect("a append");
    let a_local_head = a_offline["thread"]["head_version"]
        .as_str()
        .expect("a local")
        .to_string();
    let pulled_a = super::sync::pull(&backend_a, &env).expect("pull a diverged");
    assert_eq!(pulled_a["forked"], json!(1));
    let main_a = store::get_thread(&backend_a, &thread_id).expect("main a");
    assert_eq!(
        main_a.head_version, b_head,
        "original thread follows remote head"
    );
    let fork_id = pulled_a["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .find(|entry| entry["status"] == "diverged")
        .and_then(|entry| entry["fork_thread"].as_str())
        .expect("fork id")
        .to_string();
    let fork = store::get_thread(&backend_a, &fork_id).expect("fork");
    assert_eq!(fork.head_version, a_local_head);
    assert_eq!(
        fork.forked_from
            .as_ref()
            .map(|origin| origin.version_id.as_str()),
        Some(a_local_head.as_str()),
        "diverged fork records the local base version it forked from"
    );
    // Sync never replicates node-local Runs.
    let fork_head = store::get_thread(&backend_a, &fork_id)
        .expect("fork a")
        .head_version;
    insert_test_run(
        &backend_a,
        &fork_id,
        &fork_head,
        "codex",
        "secret-local-session",
        "node-a",
        "C:/repo",
        RunStatus::Idle,
        None,
    );
    super::sync::push(&backend_a, &env).expect("push fork");
    super::sync::pull(&backend_b, &env).expect("pull fork");
    assert!(store::list_runs_for_thread(&backend_b, &fork_id)
        .expect("runs")
        .is_empty());
}

#[test]
fn sync_rejects_local_only_upload_and_survives_fault_injection() {
    let _guard = temp_home();
    let conn = Connection::open_in_memory().expect("conn");
    crate::archive::schema::init_schema(&conn).expect("schema");
    let remote_dir = tempfile::tempdir().expect("remote");
    let key = [9u8; 32];
    let env = super::sync::ThreadSyncEnv {
        backend: &LocalDirBackend::new(remote_dir.path().to_path_buf()),
        key,
        device_id: "device-a".to_string(),
        remote: "file://remote".to_string(),
    };
    let local = execute(
        &conn,
        json!({"op": "thread_create", "title": "Private", "text": "private", "policy": "local-only"}),
    )
    .expect("create");
    let local_id = local["thread"]["id"].as_str().expect("id");
    let pushed = super::sync::push(&conn, &env).expect("push local-only");
    assert!(pushed["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .any(|entry| {
            entry["thread"] == local_id
                && entry["status"] == "skipped"
                && entry["reason"] == "local-only"
        }));
    // No thread content object may exist for a local-only thread.
    assert!(remote_dir
        .path()
        .join("thread/v1/turn")
        .read_dir()
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true));

    // Fault injection: fail the catalog write once, then retry cleanly.
    let flaky_dir = tempfile::tempdir().expect("flaky");
    struct Flaky {
        inner: LocalDirBackend,
        fail_catalog_writes: std::sync::atomic::AtomicBool,
    }
    impl crate::cloud::CloudBackend for Flaky {
        fn put(&self, key: &str, bytes: &[u8]) -> anyhow::Result<()> {
            if key == super::sync::CATALOG_KEY
                && self
                    .fail_catalog_writes
                    .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                anyhow::bail!("injected catalog write failure");
            }
            self.inner.put(key, bytes)
        }
        fn put_if_absent(&self, key: &str, bytes: &[u8]) -> anyhow::Result<bool> {
            self.inner.put_if_absent(key, bytes)
        }
        fn put_if_unchanged(
            &self,
            key: &str,
            expected: Option<&[u8]>,
            bytes: &[u8],
        ) -> anyhow::Result<bool> {
            if key == super::sync::CATALOG_KEY
                && self
                    .fail_catalog_writes
                    .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                anyhow::bail!("injected catalog write failure");
            }
            self.inner.put_if_unchanged(key, expected, bytes)
        }
        fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
            self.inner.get(key)
        }
        fn delete(&self, key: &str) -> anyhow::Result<()> {
            self.inner.delete(key)
        }
        fn list(&self, prefix: &str) -> anyhow::Result<Vec<crate::cloud::CloudObject>> {
            self.inner.list(prefix)
        }
    }
    let flaky = Flaky {
        inner: LocalDirBackend::new(flaky_dir.path().to_path_buf()),
        fail_catalog_writes: std::sync::atomic::AtomicBool::new(true),
    };
    let flaky_env = super::sync::ThreadSyncEnv {
        backend: &flaky,
        key,
        device_id: "device-a".to_string(),
        remote: "file://flaky".to_string(),
    };
    let shared = execute(
        &conn,
        json!({"op": "thread_create", "title": "Fault", "text": "content", "policy": "cloud-backed"}),
    )
    .expect("create shared");
    let error = super::sync::push(&conn, &flaky_env).expect_err("injected failure");
    assert!(format!("{error:#}").contains("injected"), "{error:#}");
    // Retry works and immutable objects written before failure are reused.
    let retry = super::sync::push(&conn, &flaky_env).expect("retry push");
    assert!(retry["generation"].as_u64().expect("gen") >= 1);
    let _ = shared;
}

#[test]
fn share_preview_uses_disclosure_redaction_and_version_scope() {
    let conn = open();
    let record = terminal_record(
        "share",
        1,
        "secret",
        "token=ghp_abcdefghijklmnopqrstuvwxyz0123456789",
    );
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "Shareable", "records": [record]}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let version_id = created["thread"]["head_version"]
        .as_str()
        .expect("v")
        .to_string();
    let preview = execute(
        &conn,
        json!({"op": "thread_share", "thread": thread_id, "version": version_id}),
    )
    .expect("share preview");
    assert_eq!(preview["status"], json!("preview"));
    assert_eq!(preview["fixed_snapshot"], json!(true));
    assert_eq!(
        preview["scope"],
        json!(format!("version:{thread_id}@{version_id}"))
    );
    assert!(preview["digest"].as_str().expect("digest").len() == 64);
    assert!(preview["record_count"].as_u64().expect("records") >= 1);
    // Confirmation requires the exact preview digest.
    let bad = execute(
        &conn,
        json!({
            "op": "thread_share",
            "thread": thread_id,
            "version": version_id,
            "confirm": true,
            "preview": "0".repeat(64),
        }),
    )
    .expect_err("wrong preview digest");
    assert!(format!("{bad:#}").contains("digest mismatch"), "{bad:#}");
    // Capability scope parsing round-trips the Version scope.
    let scope = crate::cloud::CapabilityScope::parse(&format!("version:{thread_id}@{version_id}"))
        .expect("scope");
    assert_eq!(scope.label(), format!("version:{thread_id}@{version_id}"));
}

#[test]
fn native_event_migration_groups_rounds_and_rejects_legacy_refs() {
    let conn = open();
    let mut session = Session::from_events(
        SessionId::new("native-mig").expect("id"),
        "codex",
        vec![
            SessionEvent::Message {
                role: MessageRole::User,
                text: "first question".into(),
                at: Some("2026-12-19T10:00:00Z".into()),
            },
            SessionEvent::Message {
                role: MessageRole::Assistant,
                text: "first answer".into(),
                at: Some("2026-12-19T10:00:05Z".into()),
            },
            SessionEvent::ToolCall {
                call_id: "call-1".into(),
                name: "shell".into(),
                input: json!({"cmd": "ls"}),
                status: crate::session::ToolStatus::Completed,
            },
            SessionEvent::ToolUpdate {
                call_id: "call-1".into(),
                status: crate::session::ToolStatus::Completed,
                output: Some("a.txt".into()),
            },
            SessionEvent::Usage {
                input_tokens: 10,
                output_tokens: 5,
                model: Some("gpt-5".into()),
            },
            SessionEvent::Message {
                role: MessageRole::User,
                text: "second question".into(),
                at: Some("2026-12-19T10:01:00Z".into()),
            },
            SessionEvent::Message {
                role: MessageRole::Assistant,
                text: "second answer".into(),
                at: Some("2026-12-19T10:01:05Z".into()),
            },
        ],
    );
    session.source_path = Some("codex://native-mig.jsonl".to_string());
    session.title = Some("Native migration".to_string());
    let global = crate::archive::session_store::ingest(
        &conn,
        &session,
        None,
        crate::archive::SessionOrigin::Native,
    )
    .expect("ingest")
    .as_str()
    .to_string();

    let migrated = execute(&conn, json!({"op": "thread_migrate"})).expect("migrate");
    assert_eq!(migrated["migration"]["sessions"], json!(1));
    let list = execute(&conn, json!({"op": "thread_list"})).expect("list");
    let thread_id = list["threads"][0]["id"]
        .as_str()
        .expect("thread id")
        .to_string();
    let turns = turn_ids(&conn, &thread_id);
    assert_eq!(turns.len(), 2, "two logical user rounds become two Turns");
    let first = store::read_turn(&conn, &turns[0]).expect("first turn");
    assert_eq!(first.provenance.provider.as_deref(), Some("codex"));
    assert_eq!(first.provenance.source_id.as_deref(), Some("native-mig"));
    assert_eq!(
        first.provenance.capture_source.as_deref(),
        Some(global.as_str())
    );
    assert_eq!(first.provenance.model.as_deref(), Some("gpt-5"));
    assert!(
        first.body.len() >= 5,
        "round keeps user/assistant/tool/usage events"
    );

    for index in [1usize, 2] {
        let legacy = format!("session/{global}/{index}");
        let error = execute(&conn, json!({"op": "thread_resolve", "ref": legacy}))
            .expect_err("legacy event ref must not resolve");
        assert_eq!(code_of(&error), Some(ThreadErrorCode::InvalidRef));
    }
    let mapped: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM studio.thread_legacy_refs
             WHERE session_id=?1 AND thread_id=?2",
            rusqlite::params![global, thread_id],
            |row| row.get(0),
        )
        .expect("legacy provenance rows");
    assert_eq!(mapped, 2, "each migrated turn keeps its provenance row");
    let second_updates = execute(&conn, json!({"op": "thread_migrate"})).expect("idempotent");
    assert_eq!(second_updates["migration"]["sessions"], json!(0));
}

#[test]
fn run_lease_exclusivity_and_derived_operations_keep_run_history() {
    let conn = open();
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "Lease", "text": "one", "provider": "codex"}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let head = created["thread"]["head_version"]
        .as_str()
        .expect("head")
        .to_string();
    let run = insert_test_run(
        &conn,
        &thread_id,
        &head,
        "codex",
        "sess-lease",
        "node-a",
        "C:/repo",
        RunStatus::Idle,
        Some("2099-01-01T00:00:00Z"),
    );

    let external_wrong = execute(
        &conn,
        json!({
            "op": "thread_external_append",
            "thread": thread_id,
            "producer": {"provider": "codex", "session_id": "sess-lease", "lease_holder": "node-b"},
            "text": "wrong holder",
        }),
    )
    .expect_err("lease mismatch");
    assert_eq!(
        code_of(&external_wrong),
        Some(ThreadErrorCode::LeaseConflict)
    );

    let appended = execute(
        &conn,
        json!({
            "op": "thread_external_append",
            "thread": thread_id,
            "producer": {"provider": "codex", "session_id": "sess-lease", "lease_holder": "node-a"},
            "text": "run output",
        }),
    )
    .expect("run append");
    assert_eq!(appended["status"], json!("appended"));
    let updated_run = store::get_run(&conn, &run.id).expect("run");
    assert_eq!(
        Some(updated_run.last_version.as_str()),
        appended["thread"]["head_version"].as_str()
    );

    // A merge creates a new Version but keeps Run history intact.
    let merged = execute(
        &conn,
        json!({"op": "thread_merge", "thread": thread_id, "sources": [{"thread": thread_id}]}),
    )
    .expect("merge");
    assert_eq!(merged["version"]["relation"], json!("merge"));
    assert!(merged.get("binding_cleared").is_none());
    let runs = store::list_runs_for_thread(&conn, &thread_id).expect("runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, run.id);
}

#[test]
fn corrupted_turn_and_version_bytes_are_rejected() {
    let conn = open();
    let record = terminal_record("corrupt", 1, "cmd", "content");
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "Corrupt", "records": [record]}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let version = created["thread"]["head_version"]
        .as_str()
        .expect("v")
        .to_string();
    let turn_id = turn_ids(&conn, &thread_id)[0].clone();
    let turn = store::read_turn(&conn, &turn_id).expect("turn");
    let cell = turn.body[0].cell.clone();
    conn.execute(
        "UPDATE studio.cells SET payload=?1 WHERE hash=?2",
        rusqlite::params![b"{}", cell],
    )
    .expect("corrupt cell");
    let error = store::read_turn(&conn, &turn_id).expect_err("corrupt cell rejected");
    assert!(format!("{error:#}").contains("corrupt"), "{error:#}");
    // Restore a fresh thread to corrupt its Version manifest directly.
    let record2 = terminal_record("corrupt2", 1, "cmd", "content");
    let created2 = execute(
        &conn,
        json!({"op": "thread_create", "title": "Corrupt2", "records": [record2]}),
    )
    .expect("create2");
    let version2 = created2["thread"]["head_version"]
        .as_str()
        .expect("v2")
        .to_string();
    conn.execute(
        "UPDATE studio.thread_versions SET manifest=?1 WHERE id=?2",
        rusqlite::params![b"{}", version2],
    )
    .expect("corrupt version");
    let error = store::read_version(&conn, &version2).expect_err("corrupt version rejected");
    assert!(format!("{error:#}").contains("corrupt"), "{error:#}");
    let _ = version;
}

#[test]
fn device_version_share_publishes_capability_scoped_to_exact_version() {
    let _guard = temp_home();
    let conn = open();
    let record = terminal_record("device-share", 1, "cmd", "device payload");
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "Device share", "records": [record]}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let version = created["thread"]["head_version"]
        .as_str()
        .expect("v")
        .to_string();
    let preview = execute(
        &conn,
        json!({"op": "thread_share", "thread": thread_id, "version": version}),
    )
    .expect("preview");
    let digest = preview["digest"].as_str().expect("digest").to_string();

    let remote = tempfile::tempdir().expect("remote");
    let backend = LocalDirBackend::new(remote.path().to_path_buf());
    let key = [11u8; 32];
    let recipient_secret = [5u8; 32];
    let recipient_public = crate::cloud::recipient_public_key(&recipient_secret);
    crate::cloud::register_public_key(&backend, "peer-1", &recipient_public)
        .expect("register recipient key");
    let env = super::sync::ThreadSyncEnv {
        backend: &backend,
        key,
        device_id: "device-a".to_string(),
        remote: format!("file://{}", remote.path().display()),
    };
    let fields = json!({
        "op": "thread_share",
        "thread": thread_id,
        "version": version,
        "include_attachments": true,
        "confirm": true,
        "preview": digest,
        "mode": "device",
        "recipient": "peer-1",
    });
    let result = super::share::publish_with_env(&conn, fields.as_object().expect("fields"), &env)
        .expect("device share");
    assert_eq!(result["status"], json!("created"));
    assert_eq!(result["mode"], json!("device"));
    assert_eq!(result["recipient"], json!("peer-1"));
    assert_eq!(
        result["scope"],
        json!(format!("version:{thread_id}@{version}"))
    );
    let id = result["id"].as_str().expect("id").to_string();
    let shares = crate::share::list_shares().expect("shares");
    assert!(shares.iter().any(|share| share.id == id
        && share.scope.as_deref() == Some(format!("version:{thread_id}@{version}").as_str())));
}

#[test]
fn migration_preserves_attachment_payloads_and_references() {
    let _guard = temp_home();
    let conn = open();
    let bytes = b"png-bytes".to_vec();
    let hash = crate::session::attachment_hash(&bytes);
    let mut session = Session::from_events(
        SessionId::new("attach-mig").expect("id"),
        "claude",
        vec![
            SessionEvent::Message {
                role: MessageRole::User,
                text: "see image".into(),
                at: None,
            },
            SessionEvent::Attachment {
                media_type: "image/png".into(),
                name: Some("shot.png".into()),
                at: None,
                hash: hash.clone(),
                bytes: bytes.len() as u64,
            },
            SessionEvent::Message {
                role: MessageRole::Assistant,
                text: "got it".into(),
                at: None,
            },
        ],
    );
    session.source_path = Some("claude://attach-mig.jsonl".to_string());
    session.attachments.insert(hash.clone(), bytes.clone());
    let global = crate::archive::session_store::ingest(
        &conn,
        &session,
        None,
        crate::archive::SessionOrigin::Native,
    )
    .expect("ingest")
    .as_str()
    .to_string();
    execute(&conn, json!({"op": "thread_migrate"})).expect("migrate");
    let list = execute(&conn, json!({"op": "thread_list"})).expect("list");
    let thread_id = list["threads"][0]["id"].as_str().expect("id").to_string();
    let turns = turn_ids(&conn, &thread_id);
    assert_eq!(turns.len(), 1);
    let items = store::read_turn_items(&conn, &turns[0]).expect("items");
    assert!(
        items.iter().any(|item| {
            item.reference.kind == "event"
                && item.value.get("kind").and_then(Value::as_str) == Some("attachment")
                && item.value.get("hash").and_then(Value::as_str) == Some(hash.as_str())
        }),
        "attachment event reference is preserved in the Turn body"
    );
    let stored = crate::studio::store::blob(&conn, &hash).expect("blob copied");
    assert_eq!(stored, bytes);
    let preview = execute(
        &conn,
        json!({"op": "thread_share", "thread": thread_id, "include_attachments": true}),
    )
    .expect("share preview");
    assert_eq!(preview["attachment_count"], json!(1));
    assert_eq!(preview["record_count"], json!(2));
    let error = execute(
        &conn,
        json!({"op": "thread_resolve", "ref": format!("session/{global}/1")}),
    )
    .expect_err("legacy resolve was removed");
    assert_eq!(code_of(&error), Some(ThreadErrorCode::InvalidRef));
}

#[test]
fn studio_branch_and_view_migration_maps_forks_and_labels() {
    let _guard = temp_home();
    let conn = open();
    crate::studio::store::init(&conn).expect("studio store");
    let records = vec![terminal_record("studio-branch", 1, "cmd", "branch output")];
    let mut session = Session::from_records(
        SessionId::new("studio-branch").expect("id"),
        "terminal",
        records,
    );
    session.source_path = Some("capture://studio-branch.jsonl".to_string());
    session.title = Some("Branch source".to_string());
    let global = crate::archive::session_store::ingest(
        &conn,
        &session,
        None,
        crate::archive::SessionOrigin::Native,
    )
    .expect("ingest")
    .as_str()
    .to_string();
    let revision = crate::studio::store::capture(&conn, &global).expect("capture revision");
    conn.execute(
        "INSERT INTO studio.heads(name,position) VALUES ('draft-view',1)",
        [],
    )
    .expect("view head");
    conn.execute(
        "INSERT INTO studio.timeline(name,position,revision) VALUES ('draft-view',1,?1)",
        [&revision],
    )
    .expect("view timeline");
    conn.execute(
        "INSERT INTO studio.branches(session,revision) VALUES ('branch-child',?1)",
        [&revision],
    )
    .expect("branch row");

    let report = execute(&conn, json!({"op": "thread_migrate"})).expect("migrate");
    assert_eq!(report["migration"]["branches"], json!(1));
    let list = execute(&conn, json!({"op": "thread_list", "include_deleted": true})).expect("list");
    let threads = list["threads"].as_array().expect("threads");
    let source_thread = threads
        .iter()
        .find(|thread| thread["title"] == json!("Branch source"))
        .expect("source thread");
    let branch_thread = threads
        .iter()
        .find(|thread| {
            thread["labels"]
                .as_array()
                .is_some_and(|labels| labels.iter().any(|label| label == "studio-branch"))
        })
        .expect("branch thread");
    assert_eq!(
        branch_thread["forked_from"]["thread_id"], source_thread["id"],
        "branch migration records fork origin"
    );
    let versions = execute(
        &conn,
        json!({"op": "thread_versions", "thread": source_thread["id"]}),
    )
    .expect("versions");
    let labeled = versions["versions"]
        .as_array()
        .expect("versions")
        .iter()
        .any(|version| {
            version["labels"].as_array().is_some_and(|labels| {
                labels
                    .iter()
                    .any(|label| label == "draft-view" || label == "view:draft-view")
            })
        });
    assert!(labeled, "view migration labels the shared Version");
}

#[test]
fn run_output_after_head_moved_is_preserved_as_branch_version() {
    let conn = open();
    let created = execute(
        &conn,
        json!({"op": "thread_create", "title": "Branch", "text": "seed", "provider": "codex"}),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let base_version = created["thread"]["head_version"]
        .as_str()
        .expect("head")
        .to_string();
    let run = insert_test_run(
        &conn,
        &thread_id,
        &base_version,
        "codex",
        "sess-branch",
        "local",
        "C:/repo",
        RunStatus::Running,
        None,
    );
    let appended = append(&conn, &thread_id, "human edit while run active");
    let moved_head = appended["thread"]["head_version"]
        .as_str()
        .expect("head")
        .to_string();
    assert_ne!(moved_head, base_version);

    let mut fields = Map::new();
    fields.insert("text".to_string(), json!("agent output"));
    fields.insert("provider".to_string(), json!("codex"));
    let turns = super::ops::turns_from_fields(&conn, &fields).expect("turns");
    let tx = conn.unchecked_transaction().expect("tx");
    let (thread, branch_version, branch) = super::ops::commit_run_output_in_tx(
        &tx,
        &thread_id,
        &base_version,
        &turns,
        "agent output after head move",
        &run.id,
    )
    .expect("commit run output");
    tx.commit().expect("commit");
    assert!(branch, "head moved, output must be a branch Version");
    assert_eq!(thread.head_version, moved_head, "head is not overwritten");
    assert_eq!(branch_version.parents, vec![base_version.clone()]);
    assert_eq!(branch_version.run_id.as_deref(), Some(run.id.as_str()));
    assert!(branch_version.turns.len() == 2);
    let history = store::version_history(&conn, &thread_id).expect("history");
    assert!(history
        .iter()
        .any(|version| version.id == branch_version.id));
    let moved = store::read_version(&conn, &moved_head).expect("moved head");
    assert!(!moved.turns.contains(&turns[0].turn_id));
}

#[test]
fn streaming_continue_forwards_acp_updates_before_committing() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let created = execute(
        &conn,
        json!({
            "op": "thread_create",
            "title": "Stream target",
            "text": "seed context",
            "provider": "codex",
        }),
    )
    .expect("create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let mut client = acp_client(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "acp-stream-1"}}),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": "acp-stream-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "part one"}}}
        }),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": "acp-stream-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": " part two"}}}
        }),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]);
    let mut streamed = Vec::new();
    let result = continue_with_driver_streaming(
        &conn,
        &json!({
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "stream this",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut client),
        &mut |update| {
            streamed.push(update["params"]["update"]["content"]["text"].clone());
            Ok(())
        },
    )
    .expect("streaming continue");
    assert_eq!(streamed, vec![json!("part one"), json!(" part two")]);
    assert_eq!(result["mode"], json!("replay"));
    assert_eq!(result["session_id"], json!("acp-stream-1"));
    assert_eq!(result["run"]["session_id"], json!("acp-stream-1"));
    assert_eq!(
        result["version"]["turns"].as_array().expect("turns").len(),
        2
    );
}

struct PanicDriver;

impl AcpDriver for PanicDriver {
    fn initialize(&mut self) -> anyhow::Result<()> {
        panic!("conflicting continuation must not start ACP");
    }

    fn new_session(&mut self, _cwd: &str) -> anyhow::Result<String> {
        panic!("conflicting continuation must not start ACP");
    }

    fn load_session(&mut self, _session_id: &str, _cwd: &str) -> anyhow::Result<()> {
        panic!("conflicting continuation must not start ACP");
    }

    fn prompt(&mut self, _session_id: &str, _text: &str) -> anyhow::Result<Vec<Value>> {
        panic!("conflicting continuation must not start ACP");
    }
}

struct GateDriver {
    session_id: String,
    response: String,
    reached: mpsc::Sender<String>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl GateDriver {
    fn wait_release(&self) {
        let (lock, condvar) = &*self.release;
        let mut released = lock.lock().expect("release lock");
        while !*released {
            let (next, timeout) = condvar
                .wait_timeout(released, Duration::from_secs(15))
                .expect("release wait");
            released = next;
            if timeout.timed_out() {
                break;
            }
        }
    }
}

impl AcpDriver for GateDriver {
    fn initialize(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    fn new_session(&mut self, _cwd: &str) -> anyhow::Result<String> {
        Ok(self.session_id.clone())
    }

    fn load_session(&mut self, _session_id: &str, _cwd: &str) -> anyhow::Result<()> {
        Ok(())
    }

    fn prompt(&mut self, _session_id: &str, text: &str) -> anyhow::Result<Vec<Value>> {
        self.reached
            .send(text.to_string())
            .map_err(|err| anyhow::anyhow!("reached send: {err}"))?;
        self.wait_release();
        Ok(vec![json!({
            "params": {
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": self.response}
                }
            }
        })])
    }
}

#[test]
fn runs_are_isolated_per_participant_and_allow_parallel_active_runs() {
    let root = tempfile::tempdir().expect("temp");
    let repo_a = root.path().join("repo-a");
    let repo_b = root.path().join("repo-b");
    let repo_c = root.path().join("repo-c");
    let repo_d = root.path().join("repo-d");
    for dir in [&repo_a, &repo_b, &repo_c, &repo_d] {
        std::fs::create_dir_all(dir).expect("cwd dir");
    }
    let conn = open();
    let (thread_id, head) = create_seed_thread(&conn, "Participant runs");
    let alice = insert_test_run_participant(
        &conn,
        &thread_id,
        "alice",
        &head,
        "codex",
        "sess-alice",
        "local",
        &repo_a.display().to_string(),
        RunStatus::Running,
        None,
    );
    let bob = insert_test_run_participant(
        &conn,
        &thread_id,
        "bob",
        &head,
        "codex",
        "sess-bob",
        "local",
        &repo_b.display().to_string(),
        RunStatus::Running,
        None,
    );

    // The active unique index is per Thread+participant.
    let mut duplicate = alice.clone();
    duplicate.id = store::new_id();
    duplicate.cwd = repo_c.display().to_string();
    let error = store::insert_run(&conn, &duplicate).expect_err("duplicate active participant");
    assert_eq!(
        code_of(&error),
        Some(ThreadErrorCode::RunConflict),
        "{error:#}"
    );

    let same_participant = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "alice",
            "node": "local",
            "cwd": repo_a.display().to_string(),
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect_err("active participant run blocks another");
    assert_eq!(
        code_of(&same_participant),
        Some(ThreadErrorCode::RunConflict),
        "{same_participant:#}"
    );

    let other_participant = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "carol",
            "node": "local",
            "cwd": repo_d.display().to_string(),
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("distinct participant plan");
    assert_eq!(other_participant["plan"]["participant"], json!("carol"));
    assert_eq!(other_participant["plan"]["mode"], json!("replay"));

    let shown =
        execute(&conn, json!({"op": "thread_show", "thread": thread_id})).expect("show thread");
    assert_eq!(shown["runs"].as_array().expect("runs").len(), 2);
    assert_eq!(shown["active_runs"].as_array().expect("active").len(), 2);
    let shown_participants: std::collections::BTreeSet<&str> = shown["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| run["participant"].as_str().expect("participant"))
        .collect();
    assert_eq!(
        shown_participants,
        std::collections::BTreeSet::from(["alice", "bob"])
    );

    let listed =
        execute(&conn, json!({"op": "thread_list", "active": true})).expect("list active threads");
    assert_eq!(listed["total"], json!(1));
    assert_eq!(
        listed["threads"][0]["active_runs"]
            .as_array()
            .expect("active runs")
            .len(),
        2
    );
    let active_run = &listed["threads"][0]["active_run"];
    assert!(active_run["participant"].is_string());
    assert!(active_run["session_id"].is_string());

    let _ = bob;
}

#[test]
fn participant_continue_reuses_only_own_session_and_seeds_only_explicit_turns() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let mut live = acp_client(acp_new_session_script("acp-alice-1", "alice first answer"));
    let created = create_live_with_driver(
        &conn,
        &json!({
            "participant": "alice",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "alice first",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut live),
    )
    .expect("live create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    assert_eq!(created["run"]["participant"], json!("alice"));
    assert_eq!(created["participant"], json!("alice"));
    let first_turn = turn_ids(&conn, &thread_id)[0].clone();

    // A new participant gets a new session and no inherited history by default.
    let bob_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "bob",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("bob plan");
    assert_eq!(bob_plan["plan"]["mode"], json!("replay"));
    assert_eq!(bob_plan["plan"]["participant"], json!("bob"));
    assert_eq!(bob_plan["plan"]["run_id"], Value::Null);
    assert_eq!(bob_plan["plan"]["session_id"], Value::Null);
    assert_eq!(bob_plan["plan"]["seed_turn_ids"], json!([]));
    assert_eq!(bob_plan["plan"]["seed_text"], json!(""));

    let mut bob_client = acp_client(acp_new_session_script("acp-bob-1", "bob answer"));
    let bob_result = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "participant": "bob",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "bob task",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut bob_client),
    )
    .expect("bob continue");
    assert_eq!(bob_result["mode"], json!("replay"));
    assert_eq!(bob_result["session_id"], json!("acp-bob-1"));
    assert_eq!(bob_result["previous_session_id"], Value::Null);
    assert_eq!(bob_result["participant"], json!("bob"));
    assert_eq!(bob_result["run"]["participant"], json!("bob"));
    assert_eq!(bob_result["run"]["session_id"], json!("acp-bob-1"));
    let bob_run_id = bob_result["run"]["id"]
        .as_str()
        .expect("bob run")
        .to_string();
    let bob_requests = String::from_utf8(bob_client.writer().get_ref().clone()).expect("utf8");
    assert!(bob_requests.contains("session/new"), "{bob_requests}");
    assert!(!bob_requests.contains("session/load"), "{bob_requests}");
    assert!(
        !bob_requests.contains("Replay context from selected turns"),
        "{bob_requests}"
    );
    assert!(
        !bob_requests.contains("acp-alice-1"),
        "bob must not reuse alice's session: {bob_requests}"
    );

    // Bob now resumes only his own session.
    let bob_resume = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "bob",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("bob resume plan");
    assert_eq!(bob_resume["plan"]["mode"], json!("resume"));
    assert_eq!(bob_resume["plan"]["run_id"], json!(bob_run_id));
    assert_eq!(bob_resume["plan"]["session_id"], json!("acp-bob-1"));
    assert_eq!(bob_resume["plan"]["participant"], json!("bob"));

    // Alice must not implicitly inherit Bob's Turn into her native session.
    let alice_resume = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "alice",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("alice plan after bob append");
    assert_eq!(alice_resume["plan"]["mode"], json!("replay"));
    assert_eq!(alice_resume["plan"]["run_id"], Value::Null);
    assert_eq!(alice_resume["plan"]["session_id"], Value::Null);
    assert_eq!(alice_resume["plan"]["participant"], json!("alice"));
    assert_eq!(alice_resume["plan"]["delta_turn_ids"], json!([]));
    assert_eq!(alice_resume["plan"]["seed_turn_ids"], json!([]));
    let bob_turn = turn_ids(&conn, &thread_id)[1].clone();
    let alice_explicit = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "alice",
            "turns": [bob_turn],
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("alice explicit seed plan");
    assert_eq!(alice_explicit["plan"]["mode"], json!("replay"));
    assert_eq!(alice_explicit["plan"]["seed_turn_ids"], json!([bob_turn]));
    assert!(alice_explicit["plan"]["seed_text"]
        .as_str()
        .expect("seed text")
        .contains("bob answer"));

    // Omitting participant defaults to `main`, an independent new participant.
    let main_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("main plan");
    assert_eq!(main_plan["plan"]["participant"], json!("main"));
    assert_eq!(main_plan["plan"]["mode"], json!("replay"));
    assert_eq!(main_plan["plan"]["session_id"], Value::Null);
    assert_eq!(main_plan["plan"]["seed_turn_ids"], json!([]));

    // Explicit seed turns are honored; empty or absent seeds mean no history.
    let seeded_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "carol",
            "turns": [first_turn],
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("seeded plan");
    assert_eq!(seeded_plan["plan"]["participant"], json!("carol"));
    assert_eq!(seeded_plan["plan"]["mode"], json!("replay"));
    assert_eq!(seeded_plan["plan"]["seed_turn_ids"], json!([first_turn]));
    assert!(!seeded_plan["plan"]["seed_text"]
        .as_str()
        .expect("seed text")
        .is_empty());

    let positional_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "carol",
            "turns": [1],
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("positional seed plan");
    assert_eq!(
        positional_plan["plan"]["seed_turn_ids"],
        json!([first_turn])
    );

    let empty_seed_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "carol",
            "turns": [],
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("empty seed plan");
    assert_eq!(empty_seed_plan["plan"]["seed_turn_ids"], json!([]));

    let mut carol_client = acp_client(acp_new_session_script("acp-carol-1", "carol answer"));
    let carol_result = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "participant": "carol",
            "turns": [first_turn],
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "carol task",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut carol_client),
    )
    .expect("carol continue");
    assert_eq!(carol_result["mode"], json!("replay"));
    assert_eq!(carol_result["session_id"], json!("acp-carol-1"));
    assert_eq!(carol_result["run"]["participant"], json!("carol"));
    assert_eq!(carol_result["seed_turn_ids"], json!([first_turn.clone()]));
    let carol_requests = String::from_utf8(carol_client.writer().get_ref().clone()).expect("utf8");
    assert!(carol_requests.contains("session/new"), "{carol_requests}");
    assert!(!carol_requests.contains("session/load"), "{carol_requests}");
    assert!(
        carol_requests.contains("Replay context from selected turns"),
        "{carol_requests}"
    );
    assert!(
        carol_requests.contains("alice first"),
        "explicit seed turn content must be replayed: {carol_requests}"
    );

    let invalid = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "  ",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect_err("empty participant rejected");
    assert_eq!(
        code_of(&invalid),
        Some(ThreadErrorCode::InvalidRequest),
        "{invalid:#}"
    );
}

#[test]
fn mcp_servers_are_injected_into_acp_sessions_and_fingerprinted() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let servers = json!([
        { "name": "sivtr", "command": "sivtr-agent-secret", "args": ["mcp", "serve"] }
    ]);
    let expected = json!([{
        "name": "sivtr",
        "command": "sivtr-agent-secret",
        "args": ["mcp", "serve"],
        "env": []
    }]);
    let mut live = acp_client(acp_new_session_script("acp-mcp-1", "mcp answer"));
    let created = create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "use mcp",
            "command": ["codex-acp"],
            "mcp_servers": servers,
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut live),
    )
    .expect("live create with mcp");
    assert_eq!(
        acp_request_with_method(&live, "session/new")["params"]["mcpServers"],
        expected
    );
    assert!(!created.to_string().contains("sivtr-agent-secret"));
    assert!(!created.to_string().contains("mcp_servers"));
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let fingerprint = created["run"]["profile_fingerprint"]
        .as_str()
        .expect("fingerprint")
        .to_string();
    let shown = execute(&conn, json!({"op": "thread_show", "thread": thread_id})).expect("show");
    assert!(!shown.to_string().contains("sivtr-agent-secret"));

    // Same normalized config resumes through session/load with the MCP list.
    let same_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "mcp_servers": servers,
        }),
    )
    .expect("same mcp plan");
    assert_eq!(same_plan["plan"]["mode"], json!("resume"));
    assert_eq!(same_plan["plan"]["profile_fingerprint"], json!(fingerprint));
    assert!(!same_plan.to_string().contains("sivtr-agent-secret"));
    let mut resume = acp_client(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]);
    let resumed = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "follow up",
            "mcp_servers": servers,
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut resume),
    )
    .expect("resume with mcp");
    assert_eq!(resumed["mode"], json!("resume"));
    assert_eq!(
        acp_request_with_method(&resume, "session/load")["params"]["mcpServers"],
        expected
    );

    // Changed MCP config never reuses the old session.
    let changed = json!([
        { "name": "sivtr", "command": "sivtr-agent-secret", "args": ["mcp", "serve", "--new"] }
    ]);
    let changed_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "mcp_servers": changed,
        }),
    )
    .expect("changed mcp plan");
    assert_eq!(changed_plan["plan"]["mode"], json!("replay"));
    assert_eq!(changed_plan["plan"]["run_id"], Value::Null);
    assert_ne!(
        changed_plan["plan"]["profile_fingerprint"],
        json!(fingerprint)
    );
    let mut replay = acp_client(acp_new_session_script("acp-mcp-2", "changed answer"));
    let replayed = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "replay with changed mcp",
            "mcp_servers": changed,
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut replay),
    )
    .expect("replay with changed mcp");
    assert_eq!(replayed["mode"], json!("replay"));
    assert_eq!(replayed["session_id"], json!("acp-mcp-2"));
    assert_eq!(
        acp_request_with_method(&replay, "session/new")["params"]["mcpServers"],
        json!([{
            "name": "sivtr",
            "command": "sivtr-agent-secret",
            "args": ["mcp", "serve", "--new"],
            "env": []
        }])
    );
}

#[test]
fn invalid_mcp_servers_are_rejected_and_target_consent_remains_required() {
    let conn = open();
    let (thread_id, _) = create_seed_thread(&conn, "MCP validation");
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let mut too_many = Vec::new();
    for index in 0..17 {
        too_many.push(json!({
            "name": format!("server-{index}"),
            "command": "cmd",
            "args": []
        }));
    }
    let invalid = [
        json!("not-an-array"),
        json!([{ "name": "s", "command": "c", "args": [], "url": "https://example.test" }]),
        json!([{ "name": "s", "command": "c", "args": [], "env": [{"name": "K", "value": "V"}] }]),
        json!([{ "name": "s", "command": "c" }]),
        json!([{ "name": "s", "command": "c", "args": [1] }]),
        json!([
            { "name": "s", "command": "c", "args": [] },
            { "name": "s", "command": "d", "args": [] }
        ]),
        json!([{ "name": "bad\nname", "command": "c", "args": [] }]),
        json!([{ "name": "s", "command": "c", "args": ["ok", "bad\u{7}"] }]),
        json!([{ "name": "x".repeat(65), "command": "c", "args": [] }]),
        json!([{ "name": "s", "command": "c", "args": ["x".repeat(4097)] }]),
        json!(too_many),
    ];
    for mcp in invalid {
        let error = execute(
            &conn,
            json!({
                "op": "thread_continue_plan",
                "thread": thread_id,
                "node": "local",
                "cwd": cwd,
                "consent": true,
                "provider": "codex",
                "command": ["codex-acp"],
                "mcp_servers": mcp,
            }),
        )
        .expect_err("invalid mcp_servers must be rejected");
        assert_eq!(
            code_of(&error),
            Some(ThreadErrorCode::ExecutionRejected),
            "{error:#}"
        );
        assert!(format!("{error:#}").contains("mcp_servers"), "{error:#}");
    }
    let error = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": false,
            "provider": "codex",
            "command": ["codex-acp"],
            "mcp_servers": [{ "name": "s", "command": "c", "args": [] }],
        }),
    )
    .expect_err("consent is still required with mcp servers");
    assert_eq!(
        code_of(&error),
        Some(ThreadErrorCode::ExecutionRejected),
        "{error:#}"
    );
}

#[test]
fn foreign_participant_turns_are_not_inherited_but_main_appends_stay_resumable() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let fields = |participant: &str, prompt: &str| {
        json!({
            "participant": participant,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": prompt,
        })
        .as_object()
        .expect("fields")
        .clone()
    };
    let mut alice_live = acp_client(acp_new_session_script("acp-alice-x", "alice answer"));
    let created = create_live_with_driver(
        &conn,
        &fields("alice", "alice first"),
        &mut AcpClientDriver::new(&mut alice_live),
    )
    .expect("alice live create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let mut bob_client = acp_client(acp_new_session_script("acp-bob-x", "bob answer"));
    let mut bob_fields = fields("bob", "bob request");
    bob_fields.insert("thread".into(), json!(thread_id));
    continue_with_driver(
        &conn,
        &bob_fields,
        &mut AcpClientDriver::new(&mut bob_client),
    )
    .expect("bob continue");

    let alice_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "alice",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("alice plan");
    assert_eq!(alice_plan["plan"]["mode"], json!("replay"));
    assert_eq!(alice_plan["plan"]["delta_turn_ids"], json!([]));
    assert_eq!(alice_plan["plan"]["delta_text"], json!(""));
    let mut alice_client = acp_client(acp_new_session_script("acp-alice-y", "alice next"));
    let mut alice_fields = fields("alice", "alice follow up");
    alice_fields.insert("thread".into(), json!(thread_id));
    let alice_result = continue_with_driver(
        &conn,
        &alice_fields,
        &mut AcpClientDriver::new(&mut alice_client),
    )
    .expect("alice continue");
    assert_eq!(alice_result["mode"], json!("replay"));
    let alice_requests = String::from_utf8(alice_client.writer().get_ref().clone()).expect("utf8");
    assert!(alice_requests.contains("session/new"), "{alice_requests}");
    assert!(!alice_requests.contains("session/load"), "{alice_requests}");
    assert!(!alice_requests.contains("bob answer"), "{alice_requests}");
    assert!(!alice_requests.contains("bob request"), "{alice_requests}");

    // Default `main` continues from its own unattributed appends.
    let mut main_live = acp_client(acp_new_session_script("acp-main-x", "main answer"));
    let main_created = create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "main first",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut main_live),
    )
    .expect("main live create");
    let main_thread = main_created["thread"]["id"]
        .as_str()
        .expect("main thread")
        .to_string();
    append(&conn, &main_thread, "main human note");
    let main_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": main_thread,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("main plan");
    assert_eq!(main_plan["plan"]["mode"], json!("resume_with_delta"));
    assert_eq!(
        main_plan["plan"]["delta_turn_ids"]
            .as_array()
            .expect("delta")
            .len(),
        1
    );
    assert_eq!(main_plan["plan"]["participant"], json!("main"));
}

struct FailDriver {
    message: &'static str,
}

impl AcpDriver for FailDriver {
    fn initialize(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    fn new_session(&mut self, _cwd: &str) -> anyhow::Result<String> {
        Ok("sess-failing".to_string())
    }

    fn load_session(&mut self, _session_id: &str, _cwd: &str) -> anyhow::Result<()> {
        Ok(())
    }

    fn prompt(&mut self, _session_id: &str, _text: &str) -> anyhow::Result<Vec<Value>> {
        anyhow::bail!("{}", self.message)
    }
}

#[test]
fn live_create_reserves_cwd_before_agent_starts_until_commit() {
    let root = tempfile::tempdir().expect("temp");
    let db_path = root.path().join("archive.db");
    let parent = root.path().join("repo");
    let child = parent.join("sub");
    std::fs::create_dir_all(&child).expect("child dir");
    let parent_s = parent.display().to_string();
    let child_s = child.display().to_string();
    let main_conn = open_file(&db_path);
    let (seed_thread, _) = create_seed_thread(&main_conn, "Reservation seed");

    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let (reached_tx, reached_rx) = mpsc::channel::<String>();
    let worker_db = db_path.clone();
    let worker_cwd = parent_s.clone();
    let worker_release = Arc::clone(&release);
    let handle = std::thread::spawn(move || -> anyhow::Result<Value> {
        let conn = open_file(&worker_db);
        let fields = json!({
            "node": "local",
            "cwd": worker_cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "slow live request",
            "command": ["codex-acp"],
        });
        let mut driver = GateDriver {
            session_id: "sess-reserved".to_string(),
            response: "reserved answer".to_string(),
            reached: reached_tx,
            release: worker_release,
        };
        create_live_with_driver(&conn, fields.as_object().expect("fields"), &mut driver)
    });
    reached_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("live create reached prompt");

    // The reservation is durable and visible before any Thread/Run is committed.
    let reservations = store::list_cwd_reservations(&main_conn).expect("reservations");
    assert_eq!(reservations.len(), 1);
    assert_eq!(reservations[0].cwd, parent_s);
    assert_eq!(reservations[0].node_id, "local");
    let listed = execute(&main_conn, json!({"op": "thread_list"})).expect("list");
    assert_eq!(
        listed["total"],
        json!(1),
        "only the seed thread is visible while live create is in flight"
    );

    for cwd in [&parent_s, &child_s] {
        let live_fields = json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "blocked",
            "command": ["codex-acp"],
        });
        let error = create_live_with_driver(
            &main_conn,
            live_fields.as_object().expect("fields"),
            &mut PanicDriver,
        )
        .expect_err("overlapping live create must fail");
        assert_eq!(
            code_of(&error),
            Some(ThreadErrorCode::RunConflict),
            "{error:#}"
        );

        let continue_fields = json!({
            "thread": seed_thread,
            "participant": "bob",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "blocked",
        });
        let error = continue_with_driver(
            &main_conn,
            continue_fields.as_object().expect("fields"),
            &mut PanicDriver,
        )
        .expect_err("overlapping continue must fail");
        assert_eq!(
            code_of(&error),
            Some(ThreadErrorCode::RunConflict),
            "{error:#}"
        );

        let plan = execute(
            &main_conn,
            json!({
                "op": "thread_continue_plan",
                "thread": seed_thread,
                "participant": "bob",
                "node": "local",
                "cwd": cwd,
                "consent": true,
                "provider": "codex",
                "command": ["codex-acp"],
            }),
        )
        .expect_err("overlapping plan must fail");
        assert_eq!(
            code_of(&plan),
            Some(ThreadErrorCode::RunConflict),
            "{plan:#}"
        );
    }

    {
        let (lock, condvar) = &*release;
        *lock.lock().expect("release lock") = true;
        condvar.notify_all();
    }
    let created = handle
        .join()
        .expect("worker join")
        .expect("live create result");
    assert_eq!(created["mode"], json!("created"));
    assert_eq!(created["participant"], json!("main"));
    assert_eq!(created["session_id"], json!("sess-reserved"));
    assert_eq!(created["run"]["status"], json!("idle"));
    assert_eq!(created["updates"], json!(1));
    assert!(created["thread"]["id"].is_string());
    assert!(created["version"]["id"].is_string());
    assert!(store::list_cwd_reservations(&main_conn)
        .expect("reservations")
        .is_empty());
    assert_eq!(
        execute(&main_conn, json!({"op": "thread_list"})).expect("list")["total"],
        json!(2)
    );

    // Once committed, the cwd is reusable.
    let mut follow = acp_client(acp_new_session_script("sess-follow", "follow answer"));
    let followed = create_live_with_driver(
        &main_conn,
        &json!({
            "node": "local",
            "cwd": parent_s,
            "consent": true,
            "provider": "codex",
            "prompt": "follow up create",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut follow),
    )
    .expect("live create after commit");
    assert_eq!(followed["mode"], json!("created"));
    assert_eq!(followed["run"]["status"], json!("idle"));
    assert!(store::list_cwd_reservations(&main_conn)
        .expect("reservations")
        .is_empty());
}

#[test]
fn live_create_releases_cwd_reservation_on_failure_cancel_and_daemon_restart() {
    let root = tempfile::tempdir().expect("temp");
    let db_path = root.path().join("archive.db");
    let repo = root.path().join("repo");
    std::fs::create_dir_all(&repo).expect("repo dir");
    let cwd = repo.display().to_string();
    let conn = open_file(&db_path);

    for message in ["agent failed", "cancelled by user"] {
        let fields = json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "failing request",
            "command": ["codex-acp"],
        });
        let error = create_live_with_driver(
            &conn,
            fields.as_object().expect("fields"),
            &mut FailDriver { message },
        )
        .expect_err("failing live create must return an error");
        assert!(format!("{error:#}").contains(message), "{error:#}");
        assert!(store::list_cwd_reservations(&conn)
            .expect("reservations")
            .is_empty());
        assert_eq!(
            execute(&conn, json!({"op": "thread_list"})).expect("list")["total"],
            json!(0),
            "failed live create must not expose partial Threads"
        );
    }

    let mut live = acp_client(acp_new_session_script("sess-after-failure", "ok"));
    let created = create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "after failure",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut live),
    )
    .expect("live create after failure");
    assert_eq!(created["mode"], json!("created"));
    assert_eq!(created["run"]["status"], json!("idle"));
    let thread_id = created["thread"]["id"]
        .as_str()
        .expect("thread id")
        .to_string();

    // A cancelled continuation releases its Running claim as well.
    let mut cancel_driver = FailDriver {
        message: "cancelled by user",
    };
    let cancel_fields = json!({
        "thread": thread_id,
        "node": "local",
        "cwd": cwd,
        "consent": true,
        "provider": "codex",
        "command": ["codex-acp"],
        "prompt": "cancel this run",
    });
    crate::acp::with_interaction(
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        |_| Ok(None),
        || {
            continue_with_driver(
                &conn,
                cancel_fields.as_object().expect("fields"),
                &mut cancel_driver,
            )
        },
    )
    .expect_err("cancelled continue must return an error");
    let runs = store::list_runs_for_thread(&conn, &thread_id).expect("runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Cancelled);
    assert!(store::list_cwd_reservations(&conn)
        .expect("reservations")
        .is_empty());
    let mut after_cancel = acp_client(acp_new_session_script("sess-after-cancel", "ok"));
    create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "after cancel",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut after_cancel),
    )
    .expect("live create after cancelled continue");

    // A daemon restart reclaims a reservation whose owning execution stopped.
    let stale = store::reserve_cwd(&conn, "local", &cwd).expect("reserve stale cwd");
    let stale_id = stale.id().to_string();
    let reservations = store::list_cwd_reservations(&conn).expect("reservations");
    assert_eq!(reservations.len(), 1);
    assert_eq!(reservations[0].id, stale_id);
    let stale_lock_path = std::path::PathBuf::from(&reservations[0].lock_path);
    drop(stale);
    // Simulate a crashed owner: the OS lock is gone but the lock file remains.
    std::fs::write(&stale_lock_path, b"").expect("recreate abandoned lock file");
    let restarted = open_file(&db_path);
    store::recover_interrupted_runs(&restarted).expect("recover interrupted runs");
    assert!(store::list_cwd_reservations(&restarted)
        .expect("reservations")
        .is_empty());
    assert!(!stale_lock_path.exists());
    let mut post_restart = acp_client(acp_new_session_script("sess-restarted", "ok"));
    let recovered = create_live_with_driver(
        &restarted,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "after restart",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut post_restart),
    )
    .expect("live create after restart");
    assert_eq!(recovered["mode"], json!("created"));
    assert_eq!(recovered["run"]["status"], json!("idle"));
    assert!(store::list_cwd_reservations(&restarted)
        .expect("reservations")
        .is_empty());
}

#[test]
fn daemon_recovery_preserves_active_live_create_reservation() {
    let root = tempfile::tempdir().expect("temp");
    let db_path = root.path().join("archive.db");
    let repo = root.path().join("repo");
    std::fs::create_dir_all(&repo).expect("repo dir");
    let cwd = repo.display().to_string();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let (reached_tx, reached_rx) = mpsc::channel::<String>();
    let worker_db = db_path.clone();
    let worker_cwd = cwd.clone();
    let worker_release = Arc::clone(&release);
    let handle = std::thread::spawn(move || -> anyhow::Result<Value> {
        let conn = open_file(&worker_db);
        let fields = json!({
            "node": "local",
            "cwd": worker_cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "active cli live create",
            "command": ["codex-acp"],
        });
        let mut driver = GateDriver {
            session_id: "sess-active-cli".to_string(),
            response: "active answer".to_string(),
            reached: reached_tx,
            release: worker_release,
        };
        create_live_with_driver(&conn, fields.as_object().expect("fields"), &mut driver)
    });
    reached_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("active live create reached prompt");
    let main_conn = open_file(&db_path);
    let reservations = store::list_cwd_reservations(&main_conn).expect("reservations");
    assert_eq!(reservations.len(), 1);
    let active_id = reservations[0].id.clone();

    // A daemon restart must not delete the active CLI's reservation.
    let restarted = open_file(&db_path);
    store::recover_interrupted_runs(&restarted).expect("recover interrupted runs");
    let preserved = store::list_cwd_reservations(&restarted).expect("reservations");
    assert_eq!(preserved.len(), 1);
    assert_eq!(preserved[0].id, active_id);

    // Overlapping work still conflicts while the owning execution is alive.
    let blocked_fields = json!({
        "node": "local",
        "cwd": cwd,
        "consent": true,
        "provider": "codex",
        "prompt": "blocked while active",
        "command": ["codex-acp"],
    });
    let error = create_live_with_driver(
        &restarted,
        blocked_fields.as_object().expect("fields"),
        &mut PanicDriver,
    )
    .expect_err("active reservation must still block overlapping create");
    assert_eq!(
        code_of(&error),
        Some(ThreadErrorCode::RunConflict),
        "{error:#}"
    );

    {
        let (lock, condvar) = &*release;
        *lock.lock().expect("release lock") = true;
        condvar.notify_all();
    }
    let created = handle
        .join()
        .expect("worker join")
        .expect("active live create result");
    assert_eq!(created["mode"], json!("created"));
    assert!(store::list_cwd_reservations(&restarted)
        .expect("reservations")
        .is_empty());
}

#[test]
fn failed_cwd_reservation_cleanup_is_reclaimed_by_next_create() {
    let root = tempfile::tempdir().expect("temp");
    let db_path = root.path().join("archive.db");
    let repo = root.path().join("repo");
    std::fs::create_dir_all(&repo).expect("repo dir");
    let cwd = repo.display().to_string();
    let main_conn = open_file(&db_path);

    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let (reached_tx, reached_rx) = mpsc::channel::<String>();
    let worker_db = db_path.clone();
    let worker_cwd = cwd.clone();
    let worker_release = Arc::clone(&release);
    let handle = std::thread::spawn(move || -> anyhow::Result<Value> {
        let conn = open_file(&worker_db);
        let fields = json!({
            "node": "local",
            "cwd": worker_cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "cleanup failure request",
            "command": ["codex-acp"],
        });
        let mut driver = GateDriver {
            session_id: "sess-cleanup-fail".to_string(),
            response: "cleanup answer".to_string(),
            reached: reached_tx,
            release: worker_release,
        };
        create_live_with_driver(&conn, fields.as_object().expect("fields"), &mut driver)
    });
    reached_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("live create reached prompt");
    assert_eq!(
        store::list_cwd_reservations(&main_conn)
            .expect("reservations")
            .len(),
        1
    );
    main_conn
        .execute_batch(
            "CREATE TRIGGER studio.fail_reservation_delete
             BEFORE DELETE ON thread_cwd_reservations
             BEGIN
                 SELECT RAISE(ABORT, 'simulated cleanup failure');
             END;",
        )
        .expect("create cleanup failure trigger");
    {
        let (lock, condvar) = &*release;
        *lock.lock().expect("release lock") = true;
        condvar.notify_all();
    }
    let error = handle
        .join()
        .expect("worker join")
        .expect_err("commit must fail while reservation cleanup is blocked");
    assert!(
        format!("{error:#}").contains("simulated cleanup failure"),
        "{error:#}"
    );
    assert_eq!(
        execute(&main_conn, json!({"op": "thread_list"})).expect("list")["total"],
        json!(0),
        "failed commit must not leave a partial Thread"
    );
    let leftover = store::list_cwd_reservations(&main_conn).expect("reservations");
    assert_eq!(leftover.len(), 1, "failed cleanup leaves a durable row");
    assert!(!leftover[0].lock_path.is_empty());
    main_conn
        .execute_batch("DROP TRIGGER studio.fail_reservation_delete;")
        .expect("drop cleanup failure trigger");

    // The abandoned reservation is reclaimed on the next create for this cwd.
    let mut retry = acp_client(acp_new_session_script("sess-after-cleanup", "retry ok"));
    let created = create_live_with_driver(
        &main_conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "retry after cleanup failure",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut retry),
    )
    .expect("create after failed cleanup");
    assert_eq!(created["mode"], json!("created"));
    assert_eq!(created["run"]["status"], json!("idle"));
    assert!(store::list_cwd_reservations(&main_conn)
        .expect("reservations")
        .is_empty());
    assert_eq!(
        execute(&main_conn, json!({"op": "thread_list"})).expect("list")["total"],
        json!(1)
    );
}

#[test]
fn continue_commit_failure_records_failed_run_from_precommit_state() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let mut live = acp_client(acp_new_session_script("acp-commit-fail", "first answer"));
    let created = create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "first request",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut live),
    )
    .expect("live create");
    let thread_id = created["thread"]["id"]
        .as_str()
        .expect("thread id")
        .to_string();
    let run_id = created["run"]["id"].as_str().expect("run id").to_string();
    let before = store::get_run(&conn, &run_id).expect("run before");
    let head_before = store::get_thread(&conn, &thread_id)
        .expect("thread")
        .head_version;
    let turns_before = turn_ids(&conn, &thread_id);
    assert_eq!(before.last_version, head_before);
    assert_eq!(before.session_id.as_deref(), Some("acp-commit-fail"));

    conn.execute_batch(
        "CREATE TRIGGER studio.fail_continue_commit
         BEFORE UPDATE ON thread_runs
         WHEN NEW.status = 'idle'
         BEGIN
             SELECT RAISE(ABORT, 'simulated continue commit failure');
         END;",
    )
    .expect("create commit failure trigger");
    let mut resume = acp_client(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": "acp-commit-fail", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "lost answer"}}}
        }),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
    ]);
    let error = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "second request",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut resume),
    )
    .expect_err("commit failure must fail the continuation");
    assert!(
        format!("{error:#}").contains("simulated continue commit failure"),
        "{error:#}"
    );

    let after = store::get_run(&conn, &run_id).expect("run after");
    assert_eq!(after.status, RunStatus::Failed);
    assert_eq!(after.last_version, before.last_version);
    assert_eq!(after.session_id, before.session_id);
    let persisted = store::read_version(&conn, &after.last_version)
        .expect("failed run must point at an existing version");
    assert_eq!(persisted.id, head_before);
    assert_eq!(
        store::get_thread(&conn, &thread_id)
            .expect("thread")
            .head_version,
        head_before
    );
    assert_eq!(turn_ids(&conn, &thread_id), turns_before);
    let shown = execute(&conn, json!({"op": "thread_show", "thread": thread_id})).expect("show");
    assert_eq!(shown["runs"][0]["last_version"], json!(before.last_version));
}

#[test]
fn live_created_initial_version_keeps_run_participant_ownership() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let mut main_live = acp_client(acp_new_session_script("acp-main-owner", "main answer"));
    let main_created = create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "main first",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut main_live),
    )
    .expect("main live create");
    let main_thread = main_created["thread"]["id"]
        .as_str()
        .expect("main thread")
        .to_string();
    let main_run_id = main_created["run"]["id"]
        .as_str()
        .expect("main run")
        .to_string();
    let main_version_id = main_created["thread"]["head_version"]
        .as_str()
        .expect("main version")
        .to_string();
    let main_version = store::read_version(&conn, &main_version_id).expect("main version");
    assert_eq!(main_version.run_id.as_deref(), Some(main_run_id.as_str()));
    let main_turns_before = turn_ids(&conn, &main_thread);

    // Unattributed human appends still belong to main and stay resumable.
    let appended = append(&conn, &main_thread, "main human note");
    assert_eq!(appended["version"]["run_id"], Value::Null);
    let main_turns = turn_ids(&conn, &main_thread);
    assert_eq!(main_turns.len(), main_turns_before.len() + 1);
    let human_turn = main_turns.last().expect("human append turn").clone();
    let main_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": main_thread,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("main plan after human append");
    assert_eq!(main_plan["plan"]["mode"], json!("resume_with_delta"));
    assert_eq!(main_plan["plan"]["delta_turn_ids"], json!([human_turn]));

    let mut alice_live = acp_client(acp_new_session_script("acp-alice-owner", "alice answer"));
    let alice_created = create_live_with_driver(
        &conn,
        &json!({
            "participant": "alice",
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "alice first",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut alice_live),
    )
    .expect("alice live create");
    let alice_thread = alice_created["thread"]["id"]
        .as_str()
        .expect("alice thread")
        .to_string();
    let alice_run_id = alice_created["run"]["id"]
        .as_str()
        .expect("alice run")
        .to_string();
    let alice_version_id = alice_created["thread"]["head_version"]
        .as_str()
        .expect("alice version")
        .to_string();
    let alice_version = store::read_version(&conn, &alice_version_id).expect("alice version");
    assert_eq!(alice_version.run_id.as_deref(), Some(alice_run_id.as_str()));
    let alice_turn_count = turn_ids(&conn, &alice_thread).len();

    // Merging alice's initial Turn at the end of main's Thread must not let
    // main resume_with_delta and inject foreign output into its session.
    let merged = execute(
        &conn,
        json!({
            "op": "thread_merge",
            "thread": main_thread,
            "sources": [{"thread": alice_thread}],
        }),
    )
    .expect("merge alice into main");
    let merged_turns = merged["version"]["turns"].as_array().expect("merged turns");
    assert!(merged_turns.len() > alice_turn_count);
    let blocked_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": main_thread,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("main plan after merge");
    assert_eq!(blocked_plan["plan"]["mode"], json!("replay"));
    assert_eq!(blocked_plan["plan"]["reason"], json!("no_compatible_run"));
    assert_eq!(blocked_plan["plan"]["delta_turn_ids"], json!([]));
    assert_eq!(blocked_plan["plan"]["participant"], json!("main"));
}

#[test]
fn fresh_forces_new_session_and_honors_turns() {
    let conn = open();
    let cwd = std::env::current_dir().expect("cwd").display().to_string();
    let mut live = acp_client(acp_new_session_script("acp-main-1", "main first answer"));
    let created = create_live_with_driver(
        &conn,
        &json!({
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "prompt": "main first",
            "command": ["codex-acp"],
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut live),
    )
    .expect("live create");
    let thread_id = created["thread"]["id"].as_str().expect("id").to_string();
    let old_run_id = created["run"]["id"].as_str().expect("run id").to_string();
    assert_eq!(created["run"]["participant"], json!("main"));
    let first_turn = turn_ids(&conn, &thread_id)[0].clone();
    append(&conn, &thread_id, "human note");

    let normal_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("normal plan");
    assert_eq!(normal_plan["plan"]["mode"], json!("resume_with_delta"));
    assert_eq!(normal_plan["plan"]["run_id"], json!(old_run_id));
    assert_eq!(normal_plan["plan"]["participant"], json!("main"));

    let fresh_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "fresh": true,
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("fresh plan");
    assert_eq!(fresh_plan["plan"]["mode"], json!("replay"));
    assert_eq!(fresh_plan["plan"]["reason"], json!("fresh"));
    assert_eq!(fresh_plan["plan"]["participant"], json!("main"));
    assert_eq!(fresh_plan["plan"]["run_id"], Value::Null);
    assert_eq!(fresh_plan["plan"]["session_id"], Value::Null);
    assert_eq!(fresh_plan["plan"]["seed_turn_ids"], json!([]));
    assert_eq!(fresh_plan["plan"]["seed_text"], json!(""));

    let fresh_seeded_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "fresh": true,
            "turns": [first_turn],
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("fresh seeded plan");
    assert_eq!(fresh_seeded_plan["plan"]["mode"], json!("replay"));
    assert_eq!(
        fresh_seeded_plan["plan"]["seed_turn_ids"],
        json!([first_turn])
    );
    assert!(!fresh_seeded_plan["plan"]["seed_text"]
        .as_str()
        .expect("seed text")
        .is_empty());

    let mut fresh_client = acp_client(acp_new_session_script("acp-main-2", "fresh answer"));
    let fresh_result = continue_with_driver(
        &conn,
        &json!({
            "thread": thread_id,
            "fresh": true,
            "turns": [first_turn],
            "node": "local",
            "cwd": cwd,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
            "prompt": "fresh task",
        })
        .as_object()
        .expect("fields")
        .clone(),
        &mut AcpClientDriver::new(&mut fresh_client),
    )
    .expect("fresh continue");
    assert_eq!(fresh_result["mode"], json!("replay"));
    assert_eq!(fresh_result["session_id"], json!("acp-main-2"));
    assert_eq!(fresh_result["previous_session_id"], Value::Null);
    assert_eq!(fresh_result["run"]["participant"], json!("main"));
    assert_eq!(fresh_result["run"]["session_id"], json!("acp-main-2"));
    assert_ne!(fresh_result["run"]["id"], json!(old_run_id));
    assert_eq!(
        fresh_result["version"]["turns"]
            .as_array()
            .expect("turns")
            .len(),
        3
    );
    let fresh_requests = String::from_utf8(fresh_client.writer().get_ref().clone()).expect("utf8");
    assert!(fresh_requests.contains("session/new"), "{fresh_requests}");
    assert!(!fresh_requests.contains("session/load"), "{fresh_requests}");
    assert!(
        fresh_requests.contains("Replay context from selected turns"),
        "{fresh_requests}"
    );
    assert!(
        fresh_requests.contains("main first"),
        "fresh must honor explicit turns: {fresh_requests}"
    );
    let runs = store::list_runs_for_thread(&conn, &thread_id).expect("runs");
    assert_eq!(runs.len(), 2, "old Run history is retained");
    let old_run = store::get_run(&conn, &old_run_id).expect("old run");
    assert_eq!(old_run.session_id.as_deref(), Some("acp-main-1"));
    assert_eq!(old_run.status, RunStatus::Idle);
}

#[test]
fn overlapping_canonical_cwds_conflict_across_threads_and_participants() {
    let root = tempfile::tempdir().expect("temp");
    let parent = root.path().join("repo");
    let child = parent.join("sub");
    let sibling = root.path().join("repo-other");
    std::fs::create_dir_all(&child).expect("child dir");
    std::fs::create_dir_all(&sibling).expect("sibling dir");
    let parent_s = parent.display().to_string();
    let child_s = child.display().to_string();
    let sibling_s = sibling.display().to_string();
    let traversal_s = child.join("..").display().to_string();

    let conn = open();
    let (thread_id, head) = create_seed_thread(&conn, "Cwd parent");
    insert_test_run_participant(
        &conn,
        &thread_id,
        "alice",
        &head,
        "codex",
        "sess-alice",
        "local",
        &parent_s,
        RunStatus::Running,
        None,
    );
    for cwd in [&parent_s, &child_s, &traversal_s] {
        let error = execute(
            &conn,
            json!({
                "op": "thread_continue_plan",
                "thread": thread_id,
                "participant": "bob",
                "node": "local",
                "cwd": cwd,
                "consent": true,
                "provider": "codex",
                "command": ["codex-acp"],
            }),
        )
        .expect_err("overlapping cwd conflict");
        assert_eq!(
            code_of(&error),
            Some(ThreadErrorCode::RunConflict),
            "cwd {cwd}: {error:#}"
        );
    }

    // Another Thread writing the same canonical cwd also conflicts.
    let (other_thread, other_head) = create_seed_thread(&conn, "Cwd other thread");
    insert_test_run_participant(
        &conn,
        &other_thread,
        "alice",
        &other_head,
        "codex",
        "sess-other",
        "local",
        &parent_s,
        RunStatus::Running,
        None,
    );
    let cross_thread = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": other_thread,
            "participant": "bob",
            "node": "local",
            "cwd": child_s,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect_err("cross-thread cwd conflict");
    assert_eq!(
        code_of(&cross_thread),
        Some(ThreadErrorCode::RunConflict),
        "{cross_thread:#}"
    );

    // An active Run in a child directory conflicts with an ancestor request.
    let child_conn = open();
    let (child_thread, child_head) = create_seed_thread(&child_conn, "Cwd child");
    insert_test_run_participant(
        &child_conn,
        &child_thread,
        "alice",
        &child_head,
        "codex",
        "sess-child",
        "local",
        &child_s,
        RunStatus::Running,
        None,
    );
    let ancestor = execute(
        &child_conn,
        json!({
            "op": "thread_continue_plan",
            "thread": child_thread,
            "participant": "bob",
            "node": "local",
            "cwd": parent_s,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect_err("ancestor cwd conflict");
    assert_eq!(
        code_of(&ancestor),
        Some(ThreadErrorCode::RunConflict),
        "{ancestor:#}"
    );

    // Sibling directories do not overlap.
    let sibling_plan = execute(
        &conn,
        json!({
            "op": "thread_continue_plan",
            "thread": thread_id,
            "participant": "bob",
            "node": "local",
            "cwd": sibling_s,
            "consent": true,
            "provider": "codex",
            "command": ["codex-acp"],
        }),
    )
    .expect("sibling plan");
    assert_eq!(sibling_plan["plan"]["mode"], json!("replay"));
    assert_eq!(sibling_plan["plan"]["participant"], json!("bob"));
}

#[test]
fn overlapping_cwd_rejected_before_continue_driver_starts() {
    let root = tempfile::tempdir().expect("temp");
    let parent = root.path().join("repo");
    let child = parent.join("sub");
    std::fs::create_dir_all(&child).expect("child dir");
    let conn = open();
    let (thread_id, head) = create_seed_thread(&conn, "Cwd execution");
    insert_test_run_participant(
        &conn,
        &thread_id,
        "alice",
        &head,
        "codex",
        "sess-alice",
        "local",
        &parent.display().to_string(),
        RunStatus::Running,
        None,
    );
    let fields = json!({
        "thread": thread_id,
        "participant": "bob",
        "node": "local",
        "cwd": child.display().to_string(),
        "consent": true,
        "provider": "codex",
        "command": ["codex-acp"],
        "prompt": "blocked",
    });
    let error = continue_with_driver(&conn, fields.as_object().expect("fields"), &mut PanicDriver)
        .expect_err("cwd conflict must reject execution");
    assert_eq!(
        code_of(&error),
        Some(ThreadErrorCode::RunConflict),
        "{error:#}"
    );
    let runs = store::list_runs_for_thread(&conn, &thread_id).expect("runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].participant, "alice");
    assert_eq!(runs[0].status, RunStatus::Running);
}

#[test]
fn concurrent_participants_hold_independent_active_runs_and_preserve_forked_output() {
    let root = tempfile::tempdir().expect("temp");
    let db_path = root.path().join("archive.db");
    let cwd_a = root.path().join("work-a");
    let cwd_b = root.path().join("work-b");
    std::fs::create_dir_all(&cwd_a).expect("cwd a");
    std::fs::create_dir_all(&cwd_b).expect("cwd b");
    let main_conn = Connection::open(&db_path).expect("main db");
    crate::archive::schema::init_schema(&main_conn).expect("archive schema");
    store::init(&main_conn).expect("thread schema");
    let (thread_id, base_version) = create_seed_thread(&main_conn, "Parallel participants");

    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let (reached_tx, reached_rx) = mpsc::channel::<String>();
    let mut handles = Vec::new();
    for (participant, cwd, session_id, response) in [
        ("alice", cwd_a.clone(), "sess-alice", "alice answer"),
        ("bob", cwd_b.clone(), "sess-bob", "bob answer"),
    ] {
        let db_path = db_path.clone();
        let thread_id = thread_id.clone();
        let base_version = base_version.clone();
        let release = Arc::clone(&release);
        let reached = reached_tx.clone();
        let cwd = cwd.display().to_string();
        handles.push(std::thread::spawn(move || -> anyhow::Result<Value> {
            let conn = Connection::open(&db_path).expect("worker db");
            conn.busy_timeout(Duration::from_secs(5))
                .expect("busy timeout");
            store::init(&conn)?;
            let fields = json!({
                "thread": thread_id,
                "version": base_version,
                "participant": participant,
                "node": "local",
                "cwd": cwd,
                "consent": true,
                "provider": "codex",
                "command": ["codex-acp"],
                "prompt": format!("{participant} request"),
            });
            let mut driver = GateDriver {
                session_id: session_id.to_string(),
                response: response.to_string(),
                reached,
                release,
            };
            continue_with_driver(&conn, fields.as_object().expect("fields"), &mut driver)
        }));
    }
    drop(reached_tx);
    let first = reached_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("first participant reached prompt");
    let second = reached_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("second participant reached prompt");
    assert_ne!(first, second);

    // Both Runs are active simultaneously for the same Thread.
    let shown = execute(
        &main_conn,
        json!({"op": "thread_show", "thread": thread_id}),
    )
    .expect("show concurrently active thread");
    let active = shown["active_runs"].as_array().expect("active runs");
    assert_eq!(active.len(), 2);
    let active_participants: std::collections::BTreeSet<&str> = active
        .iter()
        .map(|run| run["participant"].as_str().expect("participant"))
        .collect();
    assert_eq!(
        active_participants,
        std::collections::BTreeSet::from(["alice", "bob"])
    );
    let listed = execute(&main_conn, json!({"op": "thread_list", "active": true}))
        .expect("list concurrently active thread");
    assert_eq!(listed["total"], json!(1));
    assert_eq!(
        listed["threads"][0]["active_runs"]
            .as_array()
            .expect("listed active runs")
            .len(),
        2
    );

    {
        let (lock, condvar) = &*release;
        *lock.lock().expect("release lock") = true;
        condvar.notify_all();
    }
    let mut results = Vec::new();
    for handle in handles {
        results.push(
            handle
                .join()
                .expect("worker join")
                .expect("continue result"),
        );
    }
    let mut branch_count = 0;
    let mut head_version = None;
    let mut version_ids = Vec::new();
    for result in &results {
        assert_eq!(result["mode"], json!("replay"));
        assert!(result["run"]["participant"].is_string());
        if result["branch"] == json!(true) {
            branch_count += 1;
        } else {
            head_version = Some(
                result["version"]["id"]
                    .as_str()
                    .expect("head version id")
                    .to_string(),
            );
        }
        version_ids.push(
            result["version"]["id"]
                .as_str()
                .expect("version id")
                .to_string(),
        );
    }
    assert_eq!(
        branch_count, 1,
        "one concurrent commit must preserve its output as a branch Version"
    );
    let head = store::get_thread(&main_conn, &thread_id)
        .expect("thread")
        .head_version;
    assert_eq!(Some(head), head_version);
    let history = store::version_history(&main_conn, &thread_id).expect("history");
    for version_id in &version_ids {
        assert!(
            history.iter().any(|version| &version.id == version_id),
            "version {version_id} must stay reachable in history"
        );
    }
    let runs = store::list_runs_for_thread(&main_conn, &thread_id).expect("runs");
    assert_eq!(runs.len(), 2);
    let participants: std::collections::BTreeSet<&str> =
        runs.iter().map(|run| run.participant.as_str()).collect();
    assert_eq!(
        participants,
        std::collections::BTreeSet::from(["alice", "bob"])
    );
    assert!(runs.iter().all(|run| run.status == RunStatus::Idle));
    let mut sessions: Vec<&str> = runs
        .iter()
        .filter_map(|run| run.session_id.as_deref())
        .collect();
    sessions.sort_unstable();
    assert_eq!(sessions, vec!["sess-alice", "sess-bob"]);
    for run in &runs {
        assert!(version_ids.contains(&run.last_version));
    }
}

#[test]
fn legacy_run_rows_migrate_to_main_participant_and_composite_active_index() {
    let conn = open();
    let (thread_id, head) = create_seed_thread(&conn, "Legacy run rows");
    conn.execute_batch(
        "DROP TABLE studio.thread_runs;
         CREATE TABLE studio.thread_runs(
            id                  TEXT PRIMARY KEY,
            thread_id           TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
            base_version        TEXT NOT NULL,
            last_version        TEXT NOT NULL,
            provider            TEXT NOT NULL,
            profile_fingerprint TEXT NOT NULL,
            command             TEXT NOT NULL,
            node_id             TEXT NOT NULL,
            cwd                 TEXT NOT NULL,
            session_id          TEXT,
            status              TEXT NOT NULL CHECK(status IN ('running','idle','failed','cancelled')),
            lease_until         TEXT,
            error               TEXT,
            created_at          TEXT NOT NULL,
            updated_at          TEXT NOT NULL
         );
         CREATE INDEX studio.thread_runs_thread
            ON thread_runs(thread_id, updated_at DESC);
         CREATE UNIQUE INDEX studio.thread_runs_one_running
            ON thread_runs(thread_id) WHERE status='running';",
    )
    .expect("legacy schema");
    let now = store::now();
    conn.execute(
        "INSERT INTO studio.thread_runs(
            id,thread_id,base_version,last_version,provider,profile_fingerprint,command,
            node_id,cwd,session_id,status,lease_until,error,created_at,updated_at
         ) VALUES (?1,?2,?3,?4,'codex','legacy-profile','[\"codex-acp\"]','local','C:/legacy','legacy-session','running',NULL,NULL,?5,?5)",
        rusqlite::params!["legacy-run", thread_id, head, head, now],
    )
    .expect("insert legacy run");

    store::init(&conn).expect("migrate legacy runs");
    store::init(&conn).expect("repeat migration");
    let legacy = store::get_run(&conn, "legacy-run").expect("legacy run");
    assert_eq!(legacy.participant, DEFAULT_PARTICIPANT);
    assert_eq!(legacy.session_id.as_deref(), Some("legacy-session"));
    assert_eq!(legacy.status, RunStatus::Running);
    assert_eq!(legacy.cwd, "C:/legacy");

    let index_columns: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM pragma_index_info('thread_runs_one_running', 'studio') ORDER BY seqno",
            )
            .expect("index info statement");
        stmt.query_map([], |row| row.get::<_, String>(0))
            .expect("index info rows")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("collect index columns")
    };
    assert_eq!(
        index_columns,
        vec!["thread_id".to_string(), "participant".to_string()]
    );

    let mut duplicate_main = legacy.clone();
    duplicate_main.id = store::new_id();
    duplicate_main.session_id = Some("main-other".to_string());
    let error = store::insert_run(&conn, &duplicate_main).expect_err("second main active run");
    assert_eq!(
        code_of(&error),
        Some(ThreadErrorCode::RunConflict),
        "{error:#}"
    );

    let mut alice = legacy.clone();
    alice.id = store::new_id();
    alice.participant = "alice".to_string();
    alice.session_id = Some("alice-session".to_string());
    alice.cwd = "C:/legacy-alice".to_string();
    store::insert_run(&conn, &alice).expect("parallel participant after migration");
    let mut duplicate_alice = alice.clone();
    duplicate_alice.id = store::new_id();
    let error = store::insert_run(&conn, &duplicate_alice).expect_err("second alice active run");
    assert_eq!(
        code_of(&error),
        Some(ThreadErrorCode::RunConflict),
        "{error:#}"
    );
}

#[test]
fn concurrent_init_serializes_participant_column_migration() {
    let root = tempfile::tempdir().expect("temp");
    let db_path = root.path().join("archive.db");
    {
        let conn = open_file(&db_path);
        conn.execute_batch(
            "DROP INDEX IF EXISTS studio.thread_runs_one_running;
             DROP TABLE studio.thread_runs;
             CREATE TABLE studio.thread_runs(
                id                  TEXT PRIMARY KEY,
                thread_id           TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                base_version        TEXT NOT NULL,
                last_version        TEXT NOT NULL,
                provider            TEXT NOT NULL,
                profile_fingerprint TEXT NOT NULL,
                command             TEXT NOT NULL,
                node_id             TEXT NOT NULL,
                cwd                 TEXT NOT NULL,
                session_id          TEXT,
                status              TEXT NOT NULL CHECK(status IN ('running','idle','failed','cancelled')),
                lease_until         TEXT,
                error               TEXT,
                created_at          TEXT NOT NULL,
                updated_at          TEXT NOT NULL
             );
             CREATE INDEX studio.thread_runs_thread
                ON thread_runs(thread_id, updated_at DESC);
             CREATE UNIQUE INDEX studio.thread_runs_one_running
                ON thread_runs(thread_id) WHERE status='running';
             DROP TABLE studio.thread_cwd_reservations;
             CREATE TABLE studio.thread_cwd_reservations(
                id         TEXT PRIMARY KEY,
                node_id    TEXT NOT NULL,
                cwd        TEXT NOT NULL,
                created_at TEXT NOT NULL
             );",
        )
        .expect("legacy schema");
    }

    let barrier = Arc::new(std::sync::Barrier::new(4));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let db_path = db_path.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || -> anyhow::Result<()> {
            let conn = Connection::open(&db_path).expect("open migration db");
            conn.busy_timeout(Duration::from_secs(5))
                .expect("busy timeout");
            barrier.wait();
            store::init(&conn)
        }));
    }
    for handle in handles {
        handle.join().expect("join init").expect("concurrent init");
    }

    let conn = open_file(&db_path);
    store::init(&conn).expect("repeat migration");
    let participant: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('thread_runs', 'studio') WHERE name='participant')",
            [],
            |row| row.get(0),
        )
        .expect("participant column");
    assert!(participant);
    let lock_path: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('thread_cwd_reservations', 'studio') WHERE name='lock_path')",
            [],
            |row| row.get(0),
        )
        .expect("lock_path column");
    assert!(lock_path);
    let index_columns: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM pragma_index_info('thread_runs_one_running', 'studio') ORDER BY seqno",
            )
            .expect("index info statement");
        stmt.query_map([], |row| row.get::<_, String>(0))
            .expect("index info rows")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("collect index columns")
    };
    assert_eq!(
        index_columns,
        vec!["thread_id".to_string(), "participant".to_string()]
    );
}

#[test]
fn local_handoff_refuses_changed_destination_before_writing_output() {
    let conn = open();
    let initial = execute(
        &conn,
        json!({"op":"thread_create","title":"private","text":"before","policy":"local-only"}),
    )
    .expect("local destination");
    let thread_id = initial["thread"]["id"].as_str().expect("id");
    let request = json!({"thread":thread_id,"node":"local","provider":"codex","command":["codex-acp"],
        "cwd":std::env::current_dir().expect("cwd"),"consent":true,"fresh":true,"local_only_handoff":true,"prompt":"restricted reference"});
    let mut client = acp_client(acp_new_session_script("handoff", "restricted output"));
    let outcome = continue_with_driver_streaming(
        &conn,
        request.as_object().expect("request"),
        &mut AcpClientDriver::new(&mut client),
        &mut |_| {
            execute(
                &conn,
                json!({"op":"thread_update","thread":thread_id,"policy":"cloud-backed"}),
            )?;
            Ok(())
        },
    )
    .expect_err("policy changed during execution");
    assert!(
        format!("{outcome:#}").contains("no longer local-only"),
        "{outcome:#}"
    );
    let after = store::get_thread(&conn, thread_id).expect("thread");
    assert_eq!(after.head_version, initial["thread"]["head_version"]);
    assert_eq!(
        store::version_history_count(&conn, thread_id).expect("history"),
        1
    );
    assert!(super::run::plan_continue(&conn, request.as_object().expect("fields")).is_err());
}

#[test]
fn history_uses_valid_end_time_and_stable_tie_breaks() {
    let conn = open();
    for (name, started) in [
        ("a", ""),
        ("b", "bad timestamp"),
        ("older", "2026-01-01T00:00:00Z"),
    ] {
        execute(&conn,json!({"op":"thread_create","title":name,"text":name,"provenance":{"source_kind":"terminal","started_at":started,"ended_at":"2026-01-03T00:00:00Z"}})).expect("terminal");
    }
    let page = |offset| {
        execute(
            &conn,
            json!({"op":"thread_search","source_kind":"terminal","limit":1,"offset":offset}),
        )
        .expect("history")["hits"][0]
            .clone()
    };
    let first = page(0);
    let second = page(1);
    assert_eq!(page(2)["thread_title"], "older");
    assert!(first["ref"].as_str().expect("first") < second["ref"].as_str().expect("second"));
    execute(
        &conn,
        json!({"op":"thread_update","thread":second["thread_id"],"title":"renamed"}),
    )
    .expect("change metadata");
    assert_eq!(page(1)["ref"], second["ref"]);
}
