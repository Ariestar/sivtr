//! Golden transcript checks across format families.
//!
//! Each fixture is a minimal native store; the test drives the real registry
//! and decoder, then asserts the transcript and the WorkRecord refs.

use std::fs;
use std::path::Path;

use crate::agents::{profile, AgentBlockKind, AgentProvider, AgentSession};

fn assert_transcript(session: &AgentSession, kinds: &[AgentBlockKind], texts: &[&str]) {
    let actual_kinds: Vec<_> = session.blocks.iter().map(|block| block.kind).collect();
    assert_eq!(actual_kinds, kinds, "block kinds");
    let actual_texts: Vec<_> = session
        .blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect();
    assert_eq!(actual_texts, texts, "block text");
}

fn record_refs(provider: AgentProvider, session: &AgentSession) -> Vec<String> {
    crate::record::WorkRecord::chat_turns(provider, session)
        .iter()
        .map(|record| record.work_ref.to_string())
        .collect()
}

fn write_claude(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("session.jsonl");
    fs::write(
        &path,
        concat!(
            "{\"type\":\"user\",\"sessionId\":\"claude-golden\",\"cwd\":\"D:/repo\",\"customTitle\":\"Golden Claude\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n",
            "{\"type\":\"assistant\",\"sessionId\":\"claude-golden\",\"cwd\":\"D:/repo\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"world\"}]}}\n",
        ),
    )
    .unwrap();
    path
}

fn write_codex(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("rollout-golden.jsonl");
    fs::write(
        &path,
        concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"codex-golden\",\"cwd\":\"D:/repo\"}}\n",
            "{\"timestamp\":\"2026-01-01T00:00:01Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"text\":\"hello\"}]}}\n",
            "{\"timestamp\":\"2026-01-01T00:00:02Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"text\":\"world\"}]}}\n",
        ),
    )
    .unwrap();
    path
}

fn write_opencode(path: &Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        r#"
        create table session (
            id text primary key, directory text not null, title text not null,
            time_updated integer not null
        );
        create table message (
            id text primary key, session_id text not null,
            time_created integer not null, data text not null
        );
        create table part (
            id text primary key, message_id text not null, session_id text not null,
            time_created integer not null, data text not null
        );
        "#,
    )
    .unwrap();
    conn.execute(
        "insert into session values ('opencode-golden', 'D:/repo', 'Golden OpenCode', 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "insert into message values ('m1', 'opencode-golden', 1, '{\"role\":\"user\"}')",
        [],
    )
    .unwrap();
    conn.execute(
        "insert into part values ('p1', 'm1', 'opencode-golden', 1, '{\"type\":\"text\",\"text\":\"hello\"}')",
        [],
    )
    .unwrap();
    conn.execute(
        "insert into message values ('m2', 'opencode-golden', 2, '{\"role\":\"assistant\"}')",
        [],
    )
    .unwrap();
    conn.execute(
        "insert into part values ('p2', 'm2', 'opencode-golden', 2, '{\"type\":\"text\",\"text\":\"world\"}')",
        [],
    )
    .unwrap();
}

fn write_t3(path: &Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        r#"
        create table projection_projects(project_id text, workspace_root text);
        create table orchestration_v2_projection_threads(
            thread_id text, project_id text, title text, created_at text,
            updated_at text, deleted_at text);
        create table orchestration_v2_projection_messages(
            thread_id text, message_id text, role text, created_at text,
            payload_json text);
        "#,
    )
    .unwrap();
    conn.execute(
        "insert into projection_projects values ('p1', 'D:/repo')",
        [],
    )
    .unwrap();
    conn.execute(
        "insert into orchestration_v2_projection_threads values
         ('t3-golden', 'p1', 'Golden T3', '2026-01-01T00:00:00Z',
          '2026-01-01T00:00:01Z', null)",
        [],
    )
    .unwrap();
    conn.execute(
        "insert into orchestration_v2_projection_messages values
         ('t3-golden', 'm1', 'user', '2026-01-01T00:00:01Z', '{\"text\":\"hello\"}')",
        [],
    )
    .unwrap();
    conn.execute(
        "insert into orchestration_v2_projection_messages values
         ('t3-golden', 'm2', 'assistant', '2026-01-01T00:00:02Z', '{\"text\":\"world\"}')",
        [],
    )
    .unwrap();
}

fn write_zed(path: &Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        "create table threads (id text, summary text, updated_at text,
            data_type text, data blob, parent_id text, folder_paths text,
            created_at text);",
    )
    .unwrap();
    let document = serde_json::json!({
        "title": "Golden Zed",
        "messages": [
            {"User": {"content": [{"Text": "hello"}]}},
            {"Agent": {"content": [{"Text": "world"}]}}
        ]
    })
    .to_string();
    conn.execute(
        "insert into threads values ('zed-golden', 'Golden Zed', '2026-01-01T00:00:01Z', 'json', ?1, null, 'D:/repo', '2026-01-01T00:00:00Z')",
        rusqlite::params![document.as_bytes()],
    )
    .unwrap();
}

#[test]
fn parses_one_provider_per_format_family() {
    let _guard = crate::test_env_lock();
    let dir = tempfile::tempdir().unwrap();

    // JSONL
    let claude_path = write_claude(dir.path());
    let claude = profile::parse(&AgentProvider::Claude, &claude_path).unwrap();
    assert_eq!(claude.id.as_deref(), Some("claude-golden"));
    assert_eq!(claude.cwd.as_deref(), Some("D:/repo"));
    assert_eq!(claude.title.as_deref(), Some("Golden Claude"));
    assert_transcript(
        &claude,
        &[AgentBlockKind::User, AgentBlockKind::Assistant],
        &["hello", "world"],
    );
    let refs: Vec<_> = crate::record::WorkRecord::chat_turns(AgentProvider::Claude, &claude)
        .iter()
        .map(|record| record.work_ref.to_string())
        .collect();
    assert_eq!(
        refs,
        vec![crate::record::WorkRef::agent(
            crate::agents::AgentProvider::parse("claude").unwrap(),
            "claude-golden",
            1
        )
        .to_string()]
    );

    // Rollout
    let codex_path = write_codex(dir.path());
    let codex = profile::parse(&AgentProvider::Codex, &codex_path).unwrap();
    assert_eq!(codex.cwd.as_deref(), Some("D:/repo"));
    assert_eq!(codex.title.as_deref(), Some("hello"));
    assert_transcript(
        &codex,
        &[AgentBlockKind::User, AgentBlockKind::Assistant],
        &["hello", "world"],
    );
    assert_eq!(
        record_refs(AgentProvider::Codex, &codex),
        vec![crate::record::WorkRef::agent(
            crate::agents::AgentProvider::parse("codex").unwrap(),
            "codex-golden",
            1
        )
        .to_string()]
    );

    // OpenCode SQLite
    let opencode_path = dir.path().join("opencode.db");
    write_opencode(&opencode_path);
    std::env::set_var("OPENCODE_DB", &opencode_path);
    let (opencode_list, _) = profile::list(&AgentProvider::OpenCode, None).unwrap();
    assert_eq!(opencode_list.len(), 1);
    let opencode = profile::parse(&AgentProvider::OpenCode, &opencode_list[0].path).unwrap();
    assert_eq!(opencode.cwd.as_deref(), Some("D:/repo"));
    assert_eq!(opencode.title.as_deref(), Some("Golden OpenCode"));
    assert_transcript(
        &opencode,
        &[AgentBlockKind::User, AgentBlockKind::Assistant],
        &["hello", "world"],
    );
    assert_eq!(
        record_refs(AgentProvider::OpenCode, &opencode),
        vec![crate::record::WorkRef::agent(
            crate::agents::AgentProvider::parse("opencode").unwrap(),
            "opencode-golden",
            1
        )
        .to_string()]
    );
    std::env::remove_var("OPENCODE_DB");

    // T3 SQLite
    let t3_path = dir.path().join("statev2.sqlite");
    write_t3(&t3_path);
    std::env::set_var("SIVTR_T3_DB", &t3_path);
    let (t3_list, _) = profile::list(&AgentProvider::T3Code, None).unwrap();
    assert_eq!(t3_list.len(), 1);
    let t3 = profile::parse(&AgentProvider::T3Code, &t3_list[0].path).unwrap();
    assert_eq!(t3.cwd.as_deref(), Some("D:/repo"));
    assert_eq!(t3.title.as_deref(), Some("Golden T3"));
    assert_transcript(
        &t3,
        &[AgentBlockKind::User, AgentBlockKind::Assistant],
        &["hello", "world"],
    );
    assert_eq!(
        record_refs(AgentProvider::T3Code, &t3),
        vec![crate::record::WorkRef::agent(AgentProvider::T3Code, "t3-golden", 1).to_string()]
    );
    std::env::remove_var("SIVTR_T3_DB");

    // Zed thread document (plain JSON payload)
    let zed_root = dir.path().join("zed");
    let zed_threads = zed_root.join("threads");
    fs::create_dir_all(&zed_threads).unwrap();
    write_zed(&zed_threads.join("threads.db"));
    std::env::set_var("ZED_DIR", &zed_root);
    let (zed_list, _) = profile::list(&AgentProvider::Zed, None).unwrap();
    assert_eq!(zed_list.len(), 1, "zed listing: {zed_list:?}");
    assert_eq!(zed_list[0].title.as_deref(), Some("Golden Zed"));
    let zed = profile::parse(&AgentProvider::Zed, &zed_list[0].path).unwrap();
    assert_eq!(zed.title.as_deref(), Some("Golden Zed"));
    assert_eq!(zed.cwd.as_deref(), Some("D:/repo"));
    assert_transcript(
        &zed,
        &[AgentBlockKind::User, AgentBlockKind::Assistant],
        &["hello", "world"],
    );
    assert_eq!(
        record_refs(AgentProvider::Zed, &zed),
        vec![crate::record::WorkRef::agent(AgentProvider::Zed, "zed-golden", 1).to_string()]
    );
    std::env::remove_var("ZED_DIR");
}

#[test]
fn acp_store_uses_the_shared_decoder() {
    let _guard = crate::test_env_lock();
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("SIVTR_HOME", home.path());
    let session_dir = home.path().join("acp").join("acp-golden");
    fs::create_dir_all(&session_dir).unwrap();
    fs::write(
        session_dir.join("summary.json"),
        r#"{"session_id":"acp-golden","title":"Golden ACP","cwd":"D:/repo"}"#,
    )
    .unwrap();
    fs::write(
        session_dir.join("updates.jsonl"),
        concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"acp-golden\",\"update\":{\"sessionUpdate\":\"user_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"hello\"}}}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"acp-golden\",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"world\"}}}}\n",
        ),
    )
    .unwrap();
    let (list, _) = profile::list(&AgentProvider::Acp, None).unwrap();
    assert_eq!(list.len(), 1);
    let session = profile::parse(&AgentProvider::Acp, &list[0].path).unwrap();
    assert_eq!(session.title.as_deref(), Some("Golden ACP"));
    assert_eq!(session.cwd.as_deref(), Some("D:/repo"));
    assert_transcript(
        &session,
        &[AgentBlockKind::User, AgentBlockKind::Assistant],
        &["hello", "world"],
    );
    assert_eq!(
        record_refs(AgentProvider::Acp, &session),
        vec![crate::record::WorkRef::agent(
            crate::agents::AgentProvider::parse("acp").unwrap(),
            "acp-golden",
            1
        )
        .to_string()]
    );
    std::env::remove_var("SIVTR_HOME");
}
