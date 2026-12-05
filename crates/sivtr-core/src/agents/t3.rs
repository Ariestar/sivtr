use anyhow::{Context, Result};
use rusqlite::OptionalExtension;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::agents::{
    filter_sessions_by_workspace, open_readonly_db, push_block, AgentBlockKind, AgentDraft,
    AgentProvider, SessionInfo, SessionListing,
};

const SESSION_PATH_PREFIX: &str = "t3code-session-";
const SESSION_PATH_SUFFIX: &str = ".json";

/// T3 Code thread history.
///
/// T3 stores every thread (including imported ACP sessions) in
/// `<home>/.t3/userdata/statev2.sqlite`. `SIVTR_T3_DB` overrides the database
/// path, `T3_HOME` overrides the home directory.
#[derive(Debug, Clone, Copy, Default)]
pub struct T3Provider;

pub(crate) fn list_transcripts(
    _provider: AgentProvider,
    cwd: Option<&Path>,
) -> Result<SessionListing> {
    let db_path = t3_db_path()?;
    if !db_path.exists() {
        return Ok((Vec::new(), Vec::new()));
    }
    list_at(&db_path, cwd)
}

pub(crate) fn decode_transcript(_provider: AgentProvider, path: &Path) -> Result<AgentDraft> {
    let thread_id = session_id_from_path(path)?;
    parse_at(&t3_db_path()?, &thread_id).with_context(|| {
        format!(
            "Failed to load {} thread {thread_id}",
            AgentProvider::T3Code.name()
        )
    })
}

fn t3_db_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("SIVTR_T3_DB") {
        if path.is_empty() {
            anyhow::bail!("SIVTR_T3_DB must not be empty");
        }
        return Ok(PathBuf::from(path));
    }
    if let Some(home) = std::env::var_os("T3_HOME") {
        if home.is_empty() {
            anyhow::bail!("T3_HOME must not be empty");
        }
        return Ok(PathBuf::from(home).join("userdata").join("statev2.sqlite"));
    }
    Ok(dirs::home_dir()
        .context("failed to determine home directory for T3 Code")?
        .join(".t3")
        .join("userdata")
        .join("statev2.sqlite"))
}

fn session_path(thread_id: &str) -> PathBuf {
    PathBuf::from(format!(
        "{SESSION_PATH_PREFIX}{}{SESSION_PATH_SUFFIX}",
        encode_thread_id(thread_id)
    ))
}

/// Thread ids can contain `:` (for example `thread:subagent:...`) and `/`.
/// Work refs use those as separators, so percent-encode the id in the virtual
/// path and decode it again before querying T3.
fn encode_thread_id(thread_id: &str) -> String {
    thread_id
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

fn decode_thread_id(value: &str) -> Result<String> {
    let bytes = value.as_bytes();
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            output.push(bytes[index] as char);
            index += 1;
            continue;
        }
        let hex = value
            .get(index + 1..index + 3)
            .with_context(|| format!("invalid T3 Code thread id escape in `{value}`"))?;
        let byte = u8::from_str_radix(hex, 16)
            .with_context(|| format!("invalid T3 Code thread id escape in `{value}`"))?;
        output.push(match byte {
            b':' => ':',
            b'/' => '/',
            b'%' => '%',
            _ => anyhow::bail!("unsupported T3 Code thread id escape `%{hex}`"),
        });
        index += 3;
    }
    Ok(output)
}

fn session_id_from_path(path: &Path) -> Result<String> {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .with_context(|| format!("T3 Code session path `{}` has no file name", path.display()))?;
    let id = name
        .strip_prefix(SESSION_PATH_PREFIX)
        .and_then(|value| value.strip_suffix(SESSION_PATH_SUFFIX))
        .filter(|value| !value.is_empty())
        .with_context(|| {
            format!(
                "T3 Code session path `{}` does not contain a thread id",
                path.display()
            )
        })?;
    decode_thread_id(id)
}

fn parse_system_time(value: &str) -> SystemTime {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|value| value.with_timezone(&chrono::Utc).into())
        .unwrap_or(UNIX_EPOCH)
}

pub(crate) fn list_at(db_path: &Path, cwd: Option<&Path>) -> Result<SessionListing> {
    let conn = open_readonly_db(db_path)?;
    let mut stmt = conn
        .prepare(
            "select t.thread_id, t.title, t.updated_at, p.workspace_root
             from orchestration_v2_projection_threads t
             left join projection_projects p on p.project_id = t.project_id
             where t.deleted_at is null
             order by t.updated_at desc",
        )
        .context("Failed to list T3 Code threads")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .context("Failed to read T3 Code threads")?;

    let mut sessions = Vec::new();
    for row in rows {
        let (thread_id, title, updated_at, workspace_root) =
            row.context("Failed to read a T3 Code thread row")?;
        let modified = updated_at
            .as_deref()
            .map(parse_system_time)
            .unwrap_or(UNIX_EPOCH);
        sessions.push(SessionInfo {
            path: session_path(&thread_id),
            physical_path: Some(db_path.to_path_buf()),
            id: Some(encode_thread_id(&thread_id)),
            cwd: workspace_root.filter(|value| !value.trim().is_empty()),
            title: title.filter(|value| !value.trim().is_empty()),
            modified,
        });
    }
    Ok((filter_sessions_by_workspace(sessions, cwd), Vec::new()))
}

pub(crate) fn parse_at(db_path: &Path, thread_id: &str) -> Result<AgentDraft> {
    let conn = open_readonly_db(db_path)?;
    let header: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "select t.title, p.workspace_root
             from orchestration_v2_projection_threads t
             left join projection_projects p on p.project_id = t.project_id
             where t.thread_id = ?1 and t.deleted_at is null",
            [thread_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .context("Failed to query the T3 Code thread header")?;
    let Some((title, cwd)) = header else {
        anyhow::bail!("no T3 Code thread row for id {thread_id}");
    };

    let mut session = AgentDraft {
        path: session_path(thread_id),
        id: Some(encode_thread_id(thread_id)),
        cwd: cwd.filter(|value| !value.trim().is_empty()),
        title: title.filter(|value| !value.trim().is_empty()),
        events: Vec::new(),
    };

    let mut stmt = conn
        .prepare(
            "select role, created_at, payload_json
             from orchestration_v2_projection_messages
             where thread_id = ?1
             order by created_at, message_id",
        )
        .context("Failed to query T3 Code messages")?;
    let rows = stmt
        .query_map([thread_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .context("Failed to read T3 Code messages")?;

    for row in rows {
        let (role, created_at, payload_json) =
            row.with_context(|| format!("Failed to read a T3 Code message in {thread_id}"))?;
        let payload: Value = serde_json::from_str(&payload_json)
            .with_context(|| format!("Invalid T3 Code message JSON in {thread_id}"))?;
        let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
        let kind = match role.as_str() {
            "user" => AgentBlockKind::User,
            "assistant" => AgentBlockKind::Assistant,
            _ => continue,
        };
        push_block(&mut session, kind, created_at, None, text);
    }

    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::{list_at, parse_at};
    use rusqlite::Connection;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("statev2.sqlite");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "create table projection_projects(project_id text, workspace_root text);
             create table orchestration_v2_projection_threads(
                 thread_id text, project_id text, title text, created_at text,
                 updated_at text, deleted_at text);
             create table orchestration_v2_projection_messages(
                 thread_id text, message_id text, role text, created_at text,
                 payload_json text);",
        )
        .unwrap();
        conn.execute(
            "insert into projection_projects values ('p1', 'D:/Coding/sivtr')",
            [],
        )
        .unwrap();
        conn.execute(
            "insert into orchestration_v2_projection_threads values
             ('thread-1', 'p1', 'Imported thread', '2026-12-03T10:00:00Z',
              '2026-12-03T10:05:00Z', null)",
            [],
        )
        .unwrap();
        conn.execute(
            "insert into orchestration_v2_projection_threads values
             ('thread:subagent:abc', 'p1', 'Subagent thread',
              '2026-12-03T10:06:00Z', '2026-12-03T10:07:00Z', null)",
            [],
        )
        .unwrap();
        for (id, role, at, text) in [
            ("m1", "user", "2026-12-03T10:00:00Z", "hello from t3"),
            ("m2", "assistant", "2026-12-03T10:00:01Z", "answer from t3"),
            ("m3", "tool", "2026-12-03T10:00:02Z", "ignored tool row"),
        ] {
            conn.execute(
                "insert into orchestration_v2_projection_messages values (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    "thread-1",
                    id,
                    role,
                    at,
                    serde_json::json!({ "text": text }).to_string()
                ],
            )
            .unwrap();
        }
        drop(conn);
        dir
    }

    #[test]
    fn lists_threads_with_project_cwd() {
        let dir = fixture();
        let (sessions, failures) = list_at(&dir.path().join("statev2.sqlite"), None).unwrap();
        assert!(failures.is_empty());
        assert_eq!(sessions.len(), 2);
        let thread = sessions
            .iter()
            .find(|session| session.id.as_deref() == Some("thread-1"))
            .unwrap();
        assert_eq!(thread.cwd.as_deref(), Some("D:/Coding/sivtr"));
        let subagent = sessions
            .iter()
            .find(|session| session.id.as_deref() == Some("thread%3Asubagent%3Aabc"))
            .unwrap();
        assert_eq!(
            subagent.path.file_name().unwrap().to_str().unwrap(),
            "t3code-session-thread%3Asubagent%3Aabc.json"
        );
    }

    #[test]
    fn parses_user_and_assistant_messages() {
        let dir = fixture();
        let session = parse_at(&dir.path().join("statev2.sqlite"), "thread-1").unwrap();
        assert_eq!(session.title.as_deref(), Some("Imported thread"));
        assert_eq!(crate::agents::test_session(session.clone()).blocks.len(), 2);
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[0].text,
            "hello from t3"
        );
        assert_eq!(
            crate::agents::test_session(session.clone()).blocks[1].text,
            "answer from t3"
        );
    }
}
