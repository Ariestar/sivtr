//! Exercise real stdio MCP with invented, fully materialized WorkSets.
//! Saved-set queries avoid native transcript discovery and archive sync.

mod common;

use std::process::Command;

use common::{McpServer, StudioEnv};
use serde_json::{json, Value};
use sivtr_core::workset::WorkSet;

const FIXTURE: &str = include_str!("fixtures/mcp-session-recovery.json");
fn stale_ref() -> String {
    sivtr_core::record::WorkRef::agent(
        sivtr_core::agents::AgentProvider::Codex,
        "synthetic-retry-policy-old",
        1,
    )
    .to_string()
}

fn unrelated_ref() -> String {
    sivtr_core::record::WorkRef::agent(
        sivtr_core::agents::AgentProvider::Codex,
        "synthetic-color-theme",
        1,
    )
    .to_string()
}
fn current_refs() -> [String; 3] {
    [3, 2, 1].map(|index| {
        sivtr_core::record::WorkRef::agent(
            sivtr_core::agents::AgentProvider::Codex,
            "synthetic-retry-policy",
            index,
        )
        .to_string()
    })
}

#[test]
fn cli_and_mcp_share_a_durable_view_without_mutating_history() {
    use sivtr_core::archive::{schema, session_store, SessionOrigin};
    use sivtr_core::session::{Session, SessionEvent, SessionId};
    let home = tempfile::tempdir().expect("isolated studio home");
    let conn = schema::open_at(&schema::db_path_in(home.path())).expect("create archive");
    let source = Session::from_events(
        SessionId::new("fixture").expect("valid id"),
        "claude",
        vec![SessionEvent::Message {
            role: sivtr_core::record::MessageRole::User,
            text: "original text".into(),
            at: None,
        }],
    );
    session_store::ingest(&conn, &source, None, SessionOrigin::Import).expect("seed archive");
    drop(conn);
    let cli = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sivtr"));
        command
            .arg("studio")
            .args(args)
            .current_dir(home.path())
            .env("SIVTR_HOME", home.path())
            .env("HOME", home.path())
            .env("USERPROFILE", home.path());
        common::apply_isolated_provider_env(&mut command, home.path());
        let output = command.output().expect("studio command");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("studio response")
    };
    let base = cli(&["capture", "claude/fixture", "--name", "draft"]);
    let mut server = McpServer::start(home.path());
    let edited=server.call("sivtr_studio",json!({"request":{"op":"edit","revision":base["revision"],"name":"draft","expected":base["revision"],"edits":[{"action":"mask","index":1,"path":"/text"}]}}));
    assert_eq!(edited["items"][0]["value"]["text"], "[masked]");
    server.close();
    assert_eq!(cli(&["views"])[0]["revision"], edited["revision"]);
    let mut server = McpServer::start(home.path());
    let original = server.call(
        "sivtr_studio",
        json!({"request":{"op":"undo","name":"draft","expected":edited["revision"]}}),
    );
    assert_eq!(original["items"], base["items"]);
    server.close();
    assert_eq!(cli(&["capture", "claude/fixture"]), base);
}

#[test]
fn recover_cited_evidence_after_mcp_restart() {
    let data = tempfile::tempdir().expect("create isolated fixture directory");
    let fixture: WorkSet = serde_json::from_str(FIXTURE).expect("decode synthetic WorkSet");
    fixture.validate().expect("validate synthetic WorkSet");
    assert_eq!(fixture.records().len(), 5);
    assert!(fixture
        .records()
        .iter()
        .all(|record| { !record.parts.is_empty() && record.session.path.is_none() }));
    let sets = data.path().join("sets");
    std::fs::create_dir(&sets).expect("create isolated WorkSet store");
    std::fs::write(sets.join("fixture.json"), FIXTURE).expect("seed synthetic WorkSet");

    let current_refs = current_refs();
    let mut server = McpServer::start(data.path());
    let listed = server.request("tools/list", json!({}));
    let tools = listed["tools"].as_array().expect("list MCP tools");
    for name in ["sivtr_search", "sivtr_filter", "sivtr_show"] {
        assert!(tools.iter().any(|tool| tool["name"] == name));
    }

    let searched = server.call(
        "sivtr_search",
        json!({
            "source": "@fixture", "query": "retry-policy", "match_regex": "retry-policy",
            "limit": 10, "save": "recovery", "detail": "timeline"
        }),
    );
    assert_eq!(searched["count"], 4);
    assert_eq!(searched["saved_as"], "recovery");
    let hits = searched["anchors"]
        .as_array()
        .expect("returned search anchors");
    assert!(hits.contains(&json!(stale_ref())));
    assert!(!hits.contains(&json!(unrelated_ref())));
    for reference in &current_refs {
        assert!(hits.contains(&json!(reference)));
    }
    for item in searched["items"].as_array().expect("timeline provenance") {
        assert!(hits.contains(&item["ref"]));
        assert_eq!(item["source"], "codex");
        assert!(item["time"]
            .as_str()
            .expect("record timestamp")
            .starts_with("2026-01-0"));
    }

    let current = server.call(
        "sivtr_filter",
        json!({
            "source": "@recovery", "since": "2026-01-02T00:00:00Z",
            "save": "current", "detail": "workset"
        }),
    );
    assert_eq!(current["count"], 3);
    assert_eq!(current["saved_as"], "current");
    assert_eq!(current["anchors"], json!(current_refs));
    let selected: WorkSet =
        serde_json::from_value(current["workset"].clone()).expect("decode returned WorkSet");
    selected
        .validate()
        .expect("returned anchors have backing records");
    assert_eq!(selected.records().len(), 3);
    assert_eq!(current["workset"]["anchors"], current["anchors"]);
    for record in selected.records() {
        assert_eq!(
            record.session.canonical_id.as_deref(),
            Some("synthetic-retry-policy")
        );
        assert!(record
            .time
            .started_at
            .as_deref()
            .expect("record time")
            .starts_with("2026-01-02"));
    }
    let verification = current["workset"]["records"]
        .as_array()
        .expect("materialized evidence")
        .iter()
        .find(|record| record["work_ref"] == json!(current_refs[1]))
        .expect("selected verification record");
    assert_eq!(verification["status"]["outcome"], "success");
    assert_eq!(verification["status"]["exit_code"], 0);
    assert_eq!(verification["parts"][0]["kind"], "action");
    assert_eq!(verification["parts"][0]["exit_code"], 0);

    let unrelated = server.call(
        "sivtr_search",
        json!({
            "source": "@fixture", "match_regex": "color-theme", "limit": 1, "detail": "timeline"
        }),
    );
    assert_eq!(unrelated["anchors"], json!([unrelated_ref()]));
    assert_eq!(unrelated["items"][0]["time"], "2026-01-03T10:00:00Z");
    let last = server.call("sivtr_show", json!({"source": "@last", "mode": "refs"}));
    assert_eq!(last["anchors"], unrelated["anchors"]);
    server.close();

    assert!(sets.join("last.json").is_file());
    assert!(sets.join("current.json").is_file());
    let mut resumed = McpServer::start(data.path());
    for (reference, evidence) in [
        (
            &current_refs[2],
            "cap retries at 2; keep exponential backoff",
        ),
        (&current_refs[1], "3 passed; 0 failed"),
        (&current_refs[0], "add a cancellation case"),
    ] {
        let position = current["anchors"]
            .as_array()
            .expect("saved anchor order")
            .iter()
            .position(|anchor| anchor == reference)
            .expect("choose returned WorkRef")
            + 1;
        let shown = resumed.call(
            "sivtr_show",
            json!({
                "source": format!("@current[{position}]"), "mode": "full"
            }),
        );
        assert_eq!(shown["count"], 1);
        assert_eq!(shown["anchors"], json!([reference]));
        assert_eq!(shown["contents"][0]["ref"], json!(reference));
        let content = shown["contents"][0]["content"]
            .as_str()
            .expect("expanded evidence");
        assert!(content.contains(evidence));
        if reference == &current_refs[1] {
            assert!(content.contains("cargo test retry_policy --locked"));
        }
        assert!(!content.contains("proposed retry cap was 5"));
        assert!(!content.contains("color-theme"));
        println!("Synthetic recovery evidence [{reference}]: {content}");
    }
    println!("Agent inference: resume by adding cancellation coverage; these saved synthetic results do not prove the current checkout passes tests.");
    resumed.close();
    assert!(
        !data.path().join("cache").join("archive.db").exists(),
        "saved-set recovery must not sync native transcripts"
    );
}

#[test]
fn web_daemon_library_restore_survives_restart_and_keeps_audit() {
    let env = StudioEnv::new().expect("isolated studio env");
    let _ = env
        .seed_history("bash", "bash_history", "echo alpha\necho beta\n")
        .expect("seed bash history");
    let _ = env
        .seed_history("zsh", "zsh_history", "echo gamma\necho delta\n")
        .expect("seed zsh history");
    let bash_ref = "terminal/history-bash";
    let zsh_ref = "terminal/history-zsh";

    let archived = env
        .studio(&json!({"op":"library_archive","sessions":[bash_ref]}))
        .expect("cli archive");
    assert_eq!(archived["changed"][0]["after"], "archived");
    let trashed = env
        .studio(&json!({"op":"library_trash","sessions":[zsh_ref]}))
        .expect("cli trash");
    assert_eq!(trashed["changed"][0]["after"], "trashed");

    env.start_daemon().expect("start isolated daemon");
    let list = env
        .daemon_studio(json!({"op":"library_list","state":"archived"}))
        .expect("daemon list archived");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["session"], bash_ref);
    let trashed_list = env
        .daemon_studio(json!({"op":"library_list","state":"trashed"}))
        .expect("daemon list trashed");
    assert_eq!(trashed_list["items"][0]["session"], zsh_ref);
    let active_list = env
        .daemon_studio(json!({"op":"library_list","state":"active"}))
        .expect("daemon list active");
    assert_eq!(active_list["total"], 0);

    let restored = env
        .daemon_studio(json!({"op":"library_restore","sessions":[bash_ref]}))
        .expect("daemon restore");
    let audit = restored["audit"].as_i64().expect("restore audit id");
    assert!(audit > 0);
    assert_eq!(restored["op"], "library_restore");
    assert_eq!(restored["state"], "active");
    assert_eq!(restored["changed"][0]["session"], bash_ref);
    assert_eq!(restored["changed"][0]["before"], "archived");
    assert_eq!(restored["changed"][0]["after"], "active");
    assert_eq!(
        restored["changed"][0]["global_id"],
        archived["changed"][0]["global_id"]
    );
    assert_eq!(restored["unchanged"], json!([]));

    // The Web daemon surface stays limited to local Studio operations:
    // library restore is allowed, other library mutations and dangerous ops are not.
    for op in [
        "library_archive",
        "library_trash",
        "library_undo",
        "library_history",
        "continue",
        "retry",
        "workspace_restore",
        "drive_push",
        "replica_push",
        "share_snapshot",
        "attachment_gc",
        "portable_import",
        "drive_gc",
        "selection",
        "set",
        "insert",
        "split",
    ] {
        let error = env.daemon_studio_error(json!({"op": op}));
        assert!(error.contains("not available"), "{op}: {error}");
    }

    env.restart_daemon().expect("restart isolated daemon");
    let active = env
        .daemon_studio(json!({"op":"library_list","state":"active"}))
        .expect("list active after restart");
    assert_eq!(active["total"], 1);
    assert_eq!(active["items"][0]["session"], bash_ref);
    assert_eq!(active["items"][0]["state"], "active");
    let archived_after = env
        .daemon_studio(json!({"op":"library_list","state":"archived"}))
        .expect("list archived after restart");
    assert_eq!(archived_after["total"], 0);
    let trashed_after = env
        .daemon_studio(json!({"op":"library_list","state":"trashed"}))
        .expect("list trashed after restart");
    assert_eq!(trashed_after["items"][0]["session"], zsh_ref);

    let history = env
        .studio(&json!({"op":"library_history","limit":10}))
        .expect("cli library history");
    let entry = history["entries"]
        .as_array()
        .expect("history entries")
        .iter()
        .find(|entry| entry["id"] == json!(audit))
        .expect("restore audit persisted across restart");
    assert_eq!(entry["op"], "restore");
    assert_eq!(entry["undone_at"], Value::Null);
    assert_eq!(
        entry["items"][0]["global_id"],
        archived["changed"][0]["global_id"]
    );

    let undo = env
        .studio(&json!({"op":"library_undo","id":audit}))
        .expect("cli library undo");
    assert_eq!(undo["original_op"], "restore");
    assert_eq!(undo["restored"][0]["state"], "archived");
    let archived_after_undo = env
        .daemon_studio(json!({"op":"library_list","state":"archived"}))
        .expect("list archived after undo");
    assert_eq!(archived_after_undo["total"], 1);
    assert_eq!(archived_after_undo["items"][0]["session"], bash_ref);

    let second = env
        .daemon_studio(json!({"op":"library_restore","sessions":[bash_ref]}))
        .expect("second daemon restore");
    let second_audit = second["audit"].as_i64().expect("second audit id");
    assert!(second_audit > audit);
    env.restart_daemon().expect("restart after second restore");
    let final_active = env
        .daemon_studio(json!({"op":"library_list","state":"active"}))
        .expect("final active list");
    assert_eq!(final_active["items"][0]["session"], bash_ref);
    env.stop_daemon().expect("stop isolated daemon");
    assert!(!env.home().join("daemon.json").exists());
}

#[test]
fn cli_web_daemon_mcp_round_trip_keeps_parent_history() {
    let env = StudioEnv::new().expect("isolated studio env");
    let _ = env
        .seed_history("bash", "bash_history", "echo alpha\necho beta\n")
        .expect("seed history");
    let session_ref = "terminal/history-bash";
    let base = env
        .cli_json(&["studio", "capture", session_ref, "--name", "draft"], None)
        .expect("cli capture");
    let parent_before = env
        .cli_json(&["studio", "capture", session_ref], None)
        .expect("capture parent");
    assert_eq!(base["revision"], parent_before["revision"]);
    assert_eq!(base["items"].as_array().expect("base items").len(), 2);
    let base_revision = base["revision"]
        .as_str()
        .expect("base revision")
        .to_string();
    let original_title = base["items"][0]["value"]["title"].clone();

    env.start_daemon().expect("start isolated daemon");
    let edited = env
        .daemon_studio(json!({
            "op": "edit",
            "revision": base_revision,
            "edits": [{"action": "mask", "index": 1, "path": "/title"}],
            "name": "draft",
            "expected": base_revision,
        }))
        .expect("web edit");
    let edited_revision = edited["revision"]
        .as_str()
        .expect("edited revision")
        .to_string();
    assert_ne!(edited_revision, base_revision);
    assert_eq!(edited["items"][0]["value"]["title"], "[masked]");
    assert_eq!(edited["items"].as_array().expect("edited items").len(), 2);
    let views = env
        .daemon_studio(json!({"op":"views"}))
        .expect("daemon views");
    let draft = views
        .as_array()
        .expect("views")
        .iter()
        .find(|view| view["name"] == "draft")
        .expect("draft view");
    assert_eq!(draft["revision"], edited_revision);

    let conflict = env.daemon_studio_error(json!({
        "op": "edit",
        "revision": base_revision,
        "edits": [{"action": "mask", "index": 1, "path": "/title"}],
        "name": "draft",
        "expected": base_revision,
    }));
    assert!(conflict.contains("view conflict"), "{conflict}");
    let views_after_conflict = env
        .daemon_studio(json!({"op":"views"}))
        .expect("views after conflict");
    assert_eq!(
        views_after_conflict
            .as_array()
            .expect("views")
            .iter()
            .find(|view| view["name"] == "draft")
            .expect("draft")["revision"],
        edited_revision
    );

    for op in [
        "continue",
        "retry",
        "workspace_restore",
        "drive_push",
        "replica_push",
        "attachment_gc",
        "library_archive",
        "library_trash",
        "library_undo",
        "library_history",
        "share_snapshot",
        "portable_import",
        "drive_gc",
    ] {
        let error = env.daemon_studio_error(json!({"op": op}));
        assert!(error.contains("not available"), "{op}: {error}");
    }

    let mut mcp = McpServer::start_isolated(&env);
    let shown = mcp.call(
        "sivtr_studio",
        json!({"request":{"op":"show","revision":edited_revision}}),
    );
    assert_eq!(shown["items"][0]["value"]["title"], "[masked]");
    let undone = mcp.call(
        "sivtr_studio",
        json!({"request":{"op":"undo","name":"draft","expected":edited_revision}}),
    );
    assert_eq!(undone["revision"], base_revision);
    assert_eq!(undone["items"], base["items"]);
    for op in [
        "library_restore",
        "library_archive",
        "library_trash",
        "continue",
        "workspace_restore",
        "replica_push",
        "share_snapshot",
    ] {
        let error = mcp.call_error("sivtr_studio", json!({"request":{"op": op}}));
        assert!(error.contains("not available"), "{op}: {error}");
    }
    mcp.close();

    env.restart_daemon().expect("restart isolated daemon");
    let views_after_restart = env
        .daemon_studio(json!({"op":"views"}))
        .expect("views after restart");
    assert_eq!(
        views_after_restart
            .as_array()
            .expect("views")
            .iter()
            .find(|view| view["name"] == "draft")
            .expect("draft")["revision"],
        base_revision
    );
    let shown_after = env
        .daemon_studio(json!({"op":"show","revision":edited_revision}))
        .expect("show after restart");
    assert_eq!(shown_after["items"][0]["value"]["title"], "[masked]");
    let parent_after = env
        .cli_json(&["studio", "capture", session_ref], None)
        .expect("capture parent after");
    assert_eq!(parent_after, parent_before);
    assert_eq!(parent_after["items"][0]["value"]["title"], original_title);

    let mut mcp = McpServer::start_isolated(&env);
    let history = mcp.call(
        "sivtr_studio",
        json!({"request":{"op":"history","name":"draft"}}),
    );
    assert!(history
        .as_array()
        .expect("history")
        .iter()
        .any(|entry| entry["revision"] == base_revision));
    let restored_parent = mcp.call(
        "sivtr_studio",
        json!({"request":{"op":"show","revision":base_revision}}),
    );
    assert_eq!(restored_parent["items"], base["items"]);
    mcp.close();
    env.stop_daemon().expect("stop isolated daemon");
}

#[test]
fn web_branch_field_attachment_and_cloud_bridge_boundaries() {
    let env = StudioEnv::new().expect("isolated studio env");
    let _ = env
        .seed_history("bash", "bash_history", "echo alpha\necho beta\n")
        .expect("seed history");
    let source = "terminal/history-bash";
    env.start_daemon().expect("start isolated daemon");

    let base = env
        .daemon_studio(json!({"op":"capture","source":source}))
        .expect("capture base");
    let base_revision = base["revision"]
        .as_str()
        .expect("base revision")
        .to_string();
    let original_title = base["items"][0]["value"]["title"].clone();
    let donor = env
        .daemon_studio(json!({
            "op": "edit",
            "revision": base_revision,
            "edits": [{"action": "mask", "index": 1, "path": "/title"}]
        }))
        .expect("donor edit");
    let donor_revision = donor["revision"]
        .as_str()
        .expect("donor revision")
        .to_string();
    let merge_sources = json!([{"revision": donor_revision, "indices": [1], "at": 2}]);

    let preview = env
        .daemon_studio(json!({
            "op": "branch_merge",
            "base": base_revision,
            "sources": merge_sources,
            "preview": true
        }))
        .expect("branch preview");
    assert_eq!(preview["preview"], json!(true));
    assert_eq!(preview["applied"], json!(false));
    assert_eq!(preview["items"].as_array().expect("preview items").len(), 3);
    let merged_revision = preview["revision"]
        .as_str()
        .expect("merged revision")
        .to_string();
    assert_eq!(merged_revision.len(), 64);

    let missing = env.daemon_studio_error(json!({
        "op": "branch_merge",
        "base": base_revision,
        "sources": merge_sources,
        "preview": false
    }));
    assert!(missing.contains("preview_revision"), "{missing}");
    let stale = env.daemon_studio_error(json!({
        "op": "branch_merge",
        "base": base_revision,
        "sources": merge_sources,
        "preview": false,
        "preview_revision": "0".repeat(64)
    }));
    assert!(stale.contains("conflict"), "{stale}");
    let applied = env
        .daemon_studio(json!({
            "op": "branch_merge",
            "base": base_revision,
            "sources": merge_sources,
            "preview": false,
            "preview_revision": merged_revision
        }))
        .expect("branch apply");
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["revision"], json!(merged_revision));

    let _saved = env
        .daemon_studio(json!({
            "op": "show",
            "revision": base_revision,
            "name": "merge-head"
        }))
        .expect("save named head");
    let denied_preview = env.daemon_studio_error(json!({
        "op": "branch_merge",
        "base": base_revision,
        "sources": merge_sources,
        "name": "merge-head",
        "expected": base_revision,
        "preview": true
    }));
    assert!(
        denied_preview.contains("unsupported field"),
        "{denied_preview}"
    );
    let moved = env
        .daemon_studio(json!({
            "op": "show",
            "revision": merged_revision,
            "name": "merge-head",
            "expected": base_revision
        }))
        .expect("separate named-head CAS");
    assert_eq!(moved["revision"], json!(merged_revision));
    let conflict = env.daemon_studio_error(json!({
        "op": "show",
        "revision": merged_revision,
        "name": "merge-head",
        "expected": base_revision
    }));
    assert!(conflict.contains("view conflict"), "{conflict}");

    let restore_error = env.daemon_studio_error(json!({
        "op": "branch_workspace",
        "action": "restore",
        "checkpoint": "ws",
        "target": "/tmp/out"
    }));
    assert!(restore_error.contains("not available"), "{restore_error}");

    let hidden = env
        .daemon_studio(json!({
            "op": "field_hide",
            "revision": base_revision,
            "fields": [{"index": 1, "path": "/title"}]
        }))
        .expect("field hide");
    assert_eq!(hidden["items"][0]["value"]["title"], json!("[hidden]"));
    let key = "ab".repeat(32);
    let encrypted = env
        .daemon_studio(json!({
            "op": "field_encrypt",
            "revision": base_revision,
            "fields": [{"index": 1, "path": "/title"}],
            "key": key
        }))
        .expect("field encrypt");
    let envelope = encrypted["items"][0]["value"]["title"]
        .as_str()
        .expect("field envelope");
    assert!(envelope.starts_with("sivtr-field-v1:"));
    assert!(!encrypted.to_string().contains(&key));
    let encrypted_revision = encrypted["revision"]
        .as_str()
        .expect("encrypted revision")
        .to_string();
    let decrypted = env
        .daemon_studio(json!({
            "op": "field_decrypt",
            "revision": encrypted_revision,
            "fields": [{"index": 1, "path": "/title"}],
            "key": key
        }))
        .expect("field decrypt");
    assert_eq!(decrypted["items"][0]["value"]["title"], original_title);
    assert_eq!(decrypted["revision"], json!(base_revision));
    let wrong_key = "ff".repeat(32);
    let wrong_error = env.daemon_studio_error(json!({
        "op": "field_decrypt",
        "revision": encrypted_revision,
        "fields": [{"index": 1, "path": "/title"}],
        "key": wrong_key
    }));
    assert!(!wrong_error.contains(&wrong_key), "{wrong_error}");
    assert!(!wrong_error.contains(&key), "{wrong_error}");

    let attached = env
        .daemon_studio(json!({
            "op": "attachment_attach",
            "revision": base_revision,
            "media_type": "text/plain",
            "name": "note.txt",
            "data": "YWJj"
        }))
        .expect("attachment attach");
    let hash = attached["attachment"]["hash"]
        .as_str()
        .expect("attachment hash")
        .to_string();
    assert_eq!(hash, sivtr_core::session::attachment_hash(b"abc"));
    let attached_revision = attached["revision"]
        .as_str()
        .expect("attached revision")
        .to_string();
    let listed = env
        .daemon_studio(json!({"op": "attachment_list", "revision": attached_revision}))
        .expect("attachment list");
    assert_eq!(listed["attachments"][0]["hash"], json!(hash));
    assert!(listed["attachments"][0]["source"]
        .as_str()
        .is_some_and(|source| !source.is_empty()));
    assert_eq!(listed["total_bytes"], json!(3));
    let verified = env
        .daemon_studio(json!({"op": "attachment_verify", "hashes": [hash]}))
        .expect("attachment verify");
    assert_eq!(verified["attachments"][0]["verified"], json!(true));
    let read = env
        .daemon_studio(json!({"op": "attachment_read", "hashes": [hash]}))
        .expect("attachment read");
    assert_eq!(read["attachments"][0]["data"], json!("YWJj"));
    let refs = env
        .daemon_studio(json!({"op": "attachment_refs", "hash": hash}))
        .expect("attachment refs");
    assert!(refs["count"].as_u64().is_some_and(|count| count >= 1));
    assert_eq!(refs["refs"][0]["revision"], json!(attached_revision));
    let index = attached["attachment"]["index"]
        .as_u64()
        .expect("attachment index");
    let detached = env
        .daemon_studio(json!({
            "op": "attachment_detach",
            "revision": attached_revision,
            "index": index
        }))
        .expect("attachment detach");
    assert_eq!(detached["removed"]["hash"], json!(hash));
    assert_eq!(detached["remaining_refs"], json!(0));

    let cloud_status = env
        .daemon_studio_cloud(json!({"op": "drive_status"}))
        .expect("drive status without cloud config");
    assert_eq!(cloud_status["cloud"]["configured"], json!(false));
    for request in [
        json!({"op": "drive_versions", "session": source}),
        json!({"op": "replica_org_preview"}),
        json!({"op": "replica_list"}),
        json!({"op": "replica_push", "revisions": [base_revision], "confirm": false}),
    ] {
        let error = env.daemon_studio_cloud_error(request);
        assert!(error.contains("not configured"), "{error}");
    }
    let gc_error = env.daemon_studio_cloud_error(json!({"op": "drive_gc", "apply": true}));
    assert!(gc_error.contains("not available"), "{gc_error}");

    let mut mcp = McpServer::start_isolated(&env);
    for request in [
        json!({"op": "field_hide", "revision": base_revision, "fields": [{"index": 1, "path": "/title"}]}),
        json!({"op": "field_encrypt", "revision": base_revision, "fields": [{"index": 1, "path": "/title"}], "key": key}),
        json!({"op": "field_decrypt", "revision": encrypted_revision, "fields": [{"index": 1, "path": "/title"}], "key": key}),
        json!({"op": "attachment_list", "revision": attached_revision}),
        json!({"op": "attachment_attach", "revision": base_revision, "media_type": "text/plain", "data": "YWJj"}),
        json!({"op": "library_restore", "sessions": [source]}),
        json!({"op": "library_archive", "sessions": [source]}),
        json!({"op": "library_trash", "sessions": [source]}),
        json!({"op": "workspace_restore", "checkpoint": "ws", "target": "/tmp/out"}),
        json!({"op": "branch_workspace", "action": "restore", "checkpoint": "ws", "target": "/tmp/out"}),
        json!({"op": "continue", "source": source}),
        json!({"op": "drive_status"}),
        json!({"op": "replica_push"}),
        json!({"op": "share_snapshot"}),
    ] {
        let error = mcp.call_error("sivtr_studio", json!({"request": request}));
        assert!(error.contains("not available"), "{request}: {error}");
        assert!(!error.contains(&key), "{request}: {error}");
    }
    mcp.close();
    env.stop_daemon().expect("stop isolated daemon");
}
