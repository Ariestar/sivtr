//! Node-local activity and attention. Nothing here enters a shared Version or cloud manifest.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, LazyLock, Mutex};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use sivtr_core::{privacy, thread};

struct Pending {
    request: Value,
    reply: mpsc::Sender<String>,
}

// A permission is answerable only while the actual ACP call is waiting. Never revive
// permission grants from persistent history or reuse request identifiers on restart.
static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Default::default);

fn pending() -> Result<std::sync::MutexGuard<'static, HashMap<String, Pending>>> {
    PENDING
        .lock()
        .map_err(|_| anyhow::anyhow!("attention registry lock poisoned"))
}

fn id() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("generate activity id: {e}"))?;
    Ok(u128::from_be_bytes(bytes).to_string())
}

fn init(conn: &Connection) -> Result<()> {
    thread::init(conn)?;
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS studio.activities(
          seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT UNIQUE NOT NULL, revision INTEGER NOT NULL DEFAULT 0,
          thread TEXT NOT NULL, root TEXT NOT NULL, parent TEXT, participant TEXT NOT NULL,
          kind TEXT NOT NULL, title TEXT NOT NULL, state TEXT NOT NULL,
          detail TEXT NOT NULL DEFAULT '', version TEXT, attention TEXT, edges TEXT NOT NULL DEFAULT '[]',
          started_at INTEGER NOT NULL DEFAULT (unixepoch()), ended_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS studio.activity_thread ON activities(thread, seq);
        CREATE INDEX IF NOT EXISTS studio.activity_root ON activities(root);
        CREATE INDEX IF NOT EXISTS studio.activity_live ON activities(state) WHERE ended_at IS NULL;
        CREATE TABLE IF NOT EXISTS studio.attention_policy(thread TEXT PRIMARY KEY, policy TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS studio.tasks(id TEXT PRIMARY KEY, title TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS studio.task_threads(task TEXT NOT NULL, thread TEXT NOT NULL, PRIMARY KEY(task,thread));
    ").context("initialize local activity history")?;
    const HAS_REVISION: &str = "SELECT EXISTS(SELECT 1 FROM pragma_table_info('activities','studio') WHERE name='revision')";
    if !conn.query_row(HAS_REVISION, [], |row| row.get::<_, bool>(0))? {
        let tx =
            rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
        if !tx.query_row(HAS_REVISION, [], |row| row.get::<_, bool>(0))? {
            tx.execute_batch(
                "ALTER TABLE studio.activities ADD COLUMN revision INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        tx.commit()?;
    }
    Ok(())
}

pub(crate) fn recover(conn: &Connection) -> Result<()> {
    init(conn)?;
    conn.execute("UPDATE studio.activities SET state='failed', ended_at=unixepoch(), detail='Execution interrupted by daemon restart', attention=CASE WHEN parent IS NULL THEN 'failure' END WHERE ended_at IS NULL", []).context("recover interrupted activities")?;
    Ok(())
}

fn brief(text: &str, max: usize) -> Result<String> {
    let redacted = privacy::redact_text(text)?;
    let mut chars = redacted.chars();
    let mut short: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    Ok(short)
}

pub(super) fn start_root(
    conn: &Connection,
    thread_id: &str,
    kind: &str,
    title: &str,
    participant: &str,
) -> Result<String> {
    init(conn)?;
    let thread = thread::store::get_thread(conn, thread_id)?;
    ensure!(!thread.deleted, "thread is deleted");
    let key = id()?;
    conn.execute("INSERT INTO studio.activities(id,thread,root,participant,kind,title,state) VALUES(?1,?2,?1,?3,?4,?5,'running')",params![key,thread_id,participant,kind,brief(title,200)?]).context("record activity start")?;
    Ok(key)
}

pub(super) fn finish(
    conn: &Connection,
    root: &str,
    state: &str,
    detail: &str,
    version: Option<&str>,
) -> Result<()> {
    init(conn)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("UPDATE studio.activities SET state='cancelled', ended_at=unixepoch() WHERE root=?1 AND id<>?1 AND ended_at IS NULL",[root])?;
    tx.execute("UPDATE studio.activities SET state=?2, detail=?3, version=?4, ended_at=unixepoch(),
        attention=CASE WHEN ?2='failed' THEN 'failure' WHEN ?2='completed' AND EXISTS(SELECT 1 FROM studio.attention_policy p WHERE p.thread=activities.thread AND p.policy='watch') THEN 'review' END
        WHERE id=?1 AND ended_at IS NULL",params![root,state,brief(detail,8192)?,version])?;
    tx.commit()
        .context("finish activity and retire outstanding children")
}

fn child(root: &str, call: &str) -> String {
    format!("{root}:{call}")
}

/// Consume only structured tool events. A tool belongs to its emitting session;
/// deeper nesting requires explicit parent metadata, never timestamp proximity.
pub(super) fn observe(conn: &Connection, root: &str, event: &Value) -> Result<()> {
    let u = event
        .pointer("/params/update")
        .or_else(|| event.get("update"))
        .unwrap_or(event);
    let change = u.get("sessionUpdate").and_then(Value::as_str);
    if !matches!(change, Some("tool_call" | "tool_call_update")) {
        return Ok(());
    }
    let Some(call) = u["toolCallId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
    else {
        return Ok(());
    };
    let key = child(root, call);
    let parent = u
        .get("parentToolCallId")
        .or_else(|| u.pointer("/_meta/parentToolCallId"))
        .and_then(Value::as_str)
        .filter(|s| *s != call && !s.is_empty() && s.len() <= 512)
        .map(|s| child(root, s));
    let state = match u["status"].as_str() {
        Some("completed") => "completed",
        Some("failed") => "failed",
        Some("cancelled") => "cancelled",
        _ => "running",
    };
    let kind = match u["kind"].as_str() {
        Some("execute" | "terminal") => "terminal",
        Some("agent" | "subagent" | "delegate") => "subagent",
        _ if u.pointer("/_meta/subagentId").is_some() => "subagent",
        _ => "tool",
    };
    let title = u["title"].as_str().map(|s| brief(s, 220)).transpose()?;
    let mut details = Map::new();
    for field in ["rawInput", "rawOutput", "content", "locations"] {
        if let Some(v) = u.get(field) {
            details.insert(field.to_owned(), v.clone());
        }
    }
    let detail = if details.is_empty() {
        String::new()
    } else {
        let mut value = Value::Object(details);
        privacy::redact_json(&mut value)?;
        brief(&serde_json::to_string_pretty(&value)?, 4096)?
    };
    let mut edges = Vec::new();
    for (name, field) in [
        ("awaits", "awaits"),
        ("references", "references"),
        ("returns", "returns"),
    ] {
        if let Some(links) = u["_meta"][field].as_array() {
            for target in links
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 512 && *s != call)
                .take(16)
            {
                edges.push(json!({"kind":name,"target":child(root,target)}));
            }
        }
    }
    let edges = serde_json::to_string(&edges)?;
    conn.execute("INSERT INTO studio.activities(id,thread,root,parent,participant,kind,title,state,detail,edges,ended_at)
        SELECT ?1,thread,id,coalesce(?3,id),participant,?4,coalesce(?5,'Tool'),?6,?7,?8,CASE WHEN ?6!='running' THEN unixepoch() END FROM studio.activities WHERE id=?2 AND ended_at IS NULL
        ON CONFLICT(id) DO UPDATE SET title=coalesce(?5,activities.title),parent=coalesce(?3,activities.parent),
        kind=CASE WHEN ?4!='tool' THEN ?4 ELSE activities.kind END, state=?6, ended_at=excluded.ended_at,
        revision=activities.revision+1, detail=substr(activities.detail || CASE WHEN ?7!='' THEN char(10)||?7 ELSE '' END,-8192),edges=CASE WHEN ?8='[]' THEN activities.edges ELSE ?8 END
        WHERE activities.ended_at IS NULL",params![key,root,parent,kind,title,state,detail,edges]).context("record agent tool activity")?;
    Ok(())
}

pub(super) fn permission(
    root: &str,
    thread: &str,
    cancel: &AtomicBool,
    params: &Value,
) -> Result<Option<String>> {
    let decision = params["sivtrDecision"] == true;
    let mut options = Vec::new();
    for option in params["options"]
        .as_array()
        .context("missing ACP permission options")?
    {
        let Some(option_id) = option["optionId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 512)
        else {
            continue;
        };
        let Some(kind) = option["kind"].as_str() else {
            continue;
        };
        if decision && kind != "choice" {
            return Ok(None);
        }
        if !decision
            && !matches!(
                kind,
                "allow_once" | "allow_always" | "reject_once" | "reject_always"
            )
        {
            continue;
        }
        ensure!(
            !options.iter().any(|v: &Value| v["id"] == option_id),
            "ambiguous ACP permission option"
        );
        options.push(
            json!({"id":option_id,"kind":kind,"name":brief(option["name"].as_str().unwrap_or(kind),128)?}),
        );
    }
    if options.is_empty() || options.len() > 16 || cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    let mut tool = if decision {
        let question = params["question"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context("missing question")?;
        json!({"title":question, "context":params["context"], "toolCallId":params["toolCallId"]})
    } else {
        params["toolCall"].clone()
    };
    privacy::redact_json(&mut tool)?;
    let detail = serde_json::to_string_pretty(&tool)?;
    ensure!(
        detail.len() <= 32768,
        "permission request too large to review safely"
    );
    let request_id = id()?;
    let activity = tool["toolCallId"]
        .as_str()
        .map(|call| child(root, call))
        .unwrap_or_else(|| root.to_string());
    let request = json!({"id":request_id,"thread":thread,"root":root,"activity":activity,"kind":if decision {"decision"} else {"permission"},"question":tool["title"].as_str().unwrap_or("Permission requested"),"detail":detail,"options":options});
    let (reply, rx) = mpsc::channel();
    pending()?.insert(request_id.clone(), Pending { request, reply });
    let choice = loop {
        if cancel.load(Ordering::Acquire) || sivtr_core::acp::interaction_ended() {
            break None;
        }
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(choice) => break Some(choice),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break None,
        }
    };
    pending()?.remove(&request_id);
    Ok(choice.filter(|_| !cancel.load(Ordering::Acquire)))
}

fn activity_rows(
    conn: &Connection,
    selected: Option<&str>,
    task: Option<&str>,
    requests: &[Value],
) -> Result<Vec<Value>> {
    let mut stmt=conn.prepare("SELECT a.id,a.thread,a.parent,a.kind,a.title,a.state,a.seq,a.detail,a.participant,a.version,a.edges,a.root,a.revision FROM studio.activities a JOIN studio.threads t ON a.thread=t.id
        WHERE t.deleted=0 AND (
            (?2 IS NULL AND (a.ended_at IS NULL OR a.attention IS NOT NULL OR a.seq IN (SELECT seq FROM studio.activities WHERE thread=?1 ORDER BY seq DESC LIMIT 300)))
            OR (?2 IS NOT NULL AND a.seq IN (SELECT seq FROM studio.activities WHERE thread IN (SELECT thread FROM studio.task_threads WHERE task=?2) ORDER BY seq DESC LIMIT 300))
        ) ORDER BY a.seq")?;
    let mut rows = stmt.query([selected, task])?;
    let mut activities = Vec::new();
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let thread: String = r.get(1)?;
        let state: String = r.get(5)?;
        let root: String = r.get(11)?;
        let waiting = requests
            .iter()
            .any(|req| req["root"] == id || req["activity"] == id && req.get("root").is_some());
        let mut a = json!({"id":id,"thread":thread,"kind":r.get::<_,String>(3)?,"title":r.get::<_,String>(4)?,"state":if waiting{"waiting"}else{&state},"seq":r.get::<_,i64>(6)?,"revision":r.get::<_,i64>(12)?,"participant":r.get::<_,String>(8)?,"edges":serde_json::from_str::<Value>(&r.get::<_,String>(10)?)?});
        if let Some(p) = r.get::<_, Option<String>>(2)? {
            a["parent"] = json!(p);
        }
        if let Some(v) = r.get::<_, Option<String>>(9)? {
            a["version"] = json!(v);
        }
        if task.is_some() || selected == Some(thread.as_str()) {
            a["detail"] = json!(r.get::<_, String>(7)?);
        }
        if id == root && matches!(state.as_str(), "running" | "waiting") && a["kind"] == "agent" {
            a["job"] = json!(root);
        }
        activities.push(a);
    }
    Ok(activities)
}

pub(super) fn task_activity(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    init(conn)?;
    let task = fields
        .get("id")
        .and_then(Value::as_str)
        .context("invalid_request: task id required")?;
    ensure!(
        conn.query_row("SELECT 1 FROM studio.tasks WHERE id=?1", [task], |_| Ok(()))
            .optional()?
            .is_some(),
        "not_found: task"
    );
    let requests: Vec<_> = pending()?.values().map(|p| p.request.clone()).collect();
    Ok(json!({"activities":activity_rows(conn,None,Some(task),&requests)?}))
}

fn snapshot(conn: &Connection, selected: Option<&str>) -> Result<Value> {
    let mut requests: Vec<_> = pending()?.values().map(|p| p.request.clone()).collect();
    requests.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut stmt=conn.prepare("SELECT a.id,a.thread,a.title,a.attention,a.detail FROM studio.activities a JOIN studio.threads t ON t.id=a.thread WHERE t.deleted=0 AND attention IS NOT NULL ORDER BY a.seq")?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })? {
        let (id, thread, title, kind, detail) = row?;
        let action = if kind == "failure" {
            "Failed"
        } else {
            "Ready for review"
        };
        requests.push(json!({"id":id,"thread":thread,"activity":id,"kind":kind,"question":format!("{action}: {title}"),"detail":detail,"options":[{"id":"resolve","name":"Resolve","kind":"resolve"}]}));
    }
    let activities = activity_rows(conn, selected, None, &requests)?;
    // Some providers ask before reporting the first tool_call. The parent is
    // still inspectable; never direct the user to a nonexistent child.
    for request in &mut requests {
        if let Some(root) = request.get("root").cloned() {
            if !activities.iter().any(|a| a["id"] == request["activity"]) {
                request["activity"] = root;
            }
        }
    }
    let mut tasks = Vec::new();
    let mut stmt=conn.prepare("SELECT k.id,k.title,k.done,json_group_array(t.id) FILTER(WHERE t.id IS NOT NULL) FROM studio.tasks k LEFT JOIN studio.task_threads l ON k.id=l.task LEFT JOIN studio.threads t ON l.thread=t.id AND t.deleted=0 GROUP BY k.id ORDER BY k.done,k.rowid DESC")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        tasks.push(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"done":r.get::<_,bool>(2)?,"threads":serde_json::from_str::<Value>(&r.get::<_,String>(3)?)?}));
    }
    let mut policies = Map::new();
    let mut stmt = conn.prepare("SELECT thread,policy FROM studio.attention_policy")?;
    for item in stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })? {
        let (k, p) = item?;
        policies.insert(k, json!(p));
    }
    Ok(json!({"activities":activities,"requests":requests,"tasks":tasks,"policies":policies}))
}

pub(super) fn execute(conn: &Connection, op: &str, fields: &Map<String, Value>) -> Result<Value> {
    init(conn)?;
    let get = |key: &str| {
        fields
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty() && s.len() <= 1024)
            .with_context(|| format!("invalid_request: expected {key}"))
    };
    if let Some(thread) = fields.get("thread") {
        ensure!(
            !thread::store::get_thread(conn, thread.as_str().context("invalid thread")?)?.deleted,
            "thread deleted"
        );
    }
    match op {
        "attention_snapshot" => snapshot(conn, fields.get("thread").and_then(Value::as_str)),
        "attention_answer" => {
            let key = get("request")?;
            let option = get("option")?;
            let mut active = pending()?;
            if let Some(p) = active.get(key) {
                ensure!(
                    p.request["options"]
                        .as_array()
                        .is_some_and(|opts| opts.iter().any(|o| o["id"] == option)),
                    "invalid_request: unknown option"
                );
                p.reply
                    .send(option.to_owned())
                    .context("permission no longer pending")?;
                active.remove(key);
            } else {
                drop(active);
                ensure!(option=="resolve" && conn.execute("UPDATE studio.activities SET attention=NULL WHERE id=?1 AND attention IS NOT NULL",[key])?==1,"not_found: request is no longer pending");
            }
            Ok(json!({"answered":key}))
        }
        "attention_policy" => {
            let policy = get("policy")?;
            ensure!(
                matches!(policy, "background" | "quiet" | "watch"),
                "invalid policy"
            );
            conn.execute("INSERT INTO studio.attention_policy VALUES(?1,?2) ON CONFLICT(thread) DO UPDATE SET policy=excluded.policy",[get("thread")?,policy])?;
            Ok(json!({"policy":policy}))
        }
        "attention_task" => {
            let tx = conn.unchecked_transaction()?;
            let key = if fields.contains_key("id") {
                let key = get("id")?;
                ensure!(
                    tx.query_row("SELECT 1 FROM studio.tasks WHERE id=?1", [key], |_| Ok(()))
                        .optional()?
                        .is_some(),
                    "not_found: task"
                );
                if let Some(done) = fields.get("done") {
                    tx.execute(
                        "UPDATE studio.tasks SET done=?2 WHERE id=?1",
                        params![key, done.as_bool().context("invalid done")?],
                    )?;
                }
                key.to_string()
            } else {
                let key = id()?;
                tx.execute(
                    "INSERT INTO studio.tasks(id,title) VALUES(?1,?2)",
                    [key.as_str(), get("title")?.trim()],
                )?;
                key
            };
            if fields.contains_key("thread") {
                let sql = if fields.get("unlink").and_then(Value::as_bool) == Some(true) {
                    "DELETE FROM studio.task_threads WHERE task=?1 AND thread=?2"
                } else {
                    "INSERT OR IGNORE INTO studio.task_threads(task,thread) VALUES(?1,?2)"
                };
                tx.execute(sql, [key.as_str(), get("thread")?])?;
            }
            tx.commit()?;
            Ok(json!({"id":key}))
        }
        _ => bail!("invalid_request: unknown attention operation"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Result<(Connection, String)> {
        let conn = Connection::open_in_memory()?;
        sivtr_core::archive::schema::init_schema(&conn)?;
        let created = thread::execute(
            &conn,
            json!({"op":"thread_create","title":"Search","text":"Test search"}),
        )?;
        Ok((
            conn,
            created["thread"]["id"]
                .as_str()
                .context("missing thread")?
                .to_owned(),
        ))
    }

    #[test]
    fn detail_only_updates_advance_the_task_revision_without_leaking_output() -> Result<()> {
        let (conn, thread) = fixture()?;
        let root = start_root(&conn, &thread, "agent", "Root", "main")?;
        let call = child(&root, "call");
        for (revision, text) in ["first", "other"].into_iter().enumerate() {
            observe(
                &conn,
                &root,
                &json!({"sessionUpdate":"tool_call_update","toolCallId":"call","rawOutput":text}),
            )?;
            let global = snapshot(&conn, None)?;
            let row = global["activities"]
                .as_array()
                .expect("activities")
                .iter()
                .find(|r| r["id"] == call)
                .expect("tool");
            assert_eq!(row["revision"], revision);
            assert!(row.get("detail").is_none());
        }
        Ok(())
    }

    #[test]
    fn nested_failure_is_local_and_completion_is_opt_in() -> Result<()> {
        let (conn, t) = fixture()?;
        let job = start_root(&conn, &t, "agent", "Search", "main")?;
        for update in [
            json!({"sessionUpdate":"tool_call","toolCallId":"s","kind":"subagent","title":"Verify"}),
            json!({"sessionUpdate":"tool_call","toolCallId":"t","parentToolCallId":"s","kind":"execute","title":"test"}),
            json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"failed","rawOutput":"failed test"}),
            json!({"sessionUpdate":"tool_call_update","toolCallId":"s","status":"completed"}),
        ] {
            observe(&conn, &job, &json!({"params":{"update":update}}))?;
        }
        finish(&conn, &job, "completed", "", Some("v2"))?;
        let view = snapshot(&conn, Some(&t))?;
        let items = &view["activities"];
        assert_eq!(items[2]["parent"], items[1]["id"]);
        assert_eq!(items[2]["state"], "failed");
        assert_eq!(items[0]["version"], "v2");
        assert_eq!(items[2]["kind"], "terminal");
        assert!(!view["requests"]
            .as_array()
            .expect("requests")
            .iter()
            .any(|r| r["thread"] == t));
        super::super::execute_request(
            &conn,
            json!({"op":"attention_policy","thread":t,"policy":"watch"}),
        )?;
        let job = start_root(&conn, &t, "terminal", "build", "")?;
        finish(&conn, &job, "completed", "ok", None)?;
        let view = snapshot(&conn, None)?;
        assert!(view["requests"]
            .as_array()
            .expect("requests")
            .iter()
            .any(|r| r["id"] == job && r["kind"] == "review"));
        let resolve = json!({"op":"attention_answer","request":job,"option":"resolve"});
        super::super::execute_request(&conn, resolve.clone())?;
        assert!(super::super::execute_request(&conn, resolve).is_err());
        Ok(())
    }

    #[test]
    fn permissions_have_one_valid_answer_and_never_replay() -> Result<()> {
        let (conn, t) = fixture()?;
        let job = start_root(&conn, &t, "agent", "Audit", "review")?;
        let worker_id = job.clone();
        let owner = t.clone();
        let worker = std::thread::spawn(move || {
            permission(
                &worker_id,
                &owner,
                &AtomicBool::new(false),
                &json!({"toolCall":{"title":"Read file"},"options":[{"kind":"allow_once","optionId":"yes"},{"kind":"reject_once","optionId":"no"}]}),
            )
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let request = loop {
            let view = snapshot(&conn, Some(&t))?;
            if let Some(req) = view["requests"]
                .as_array()
                .expect("requests")
                .iter()
                .find(|r| r["root"] == job)
            {
                break req.clone();
            }
            ensure!(std::time::Instant::now() < deadline, "missing permission");
            std::thread::yield_now();
        };
        let answer = |option: &str| {
            super::super::execute_request(
                &conn,
                json!({"op":"attention_answer","request":request["id"],"option":option}),
            )
        };
        assert!(answer("forged").is_err());
        answer("no")?;
        assert_eq!(
            worker.join().expect("permission worker")?.as_deref(),
            Some("no")
        );
        assert!(answer("yes").is_err());
        Ok(())
    }

    #[test]
    fn tasks_do_not_own_threads_and_recovery_is_idempotent() -> Result<()> {
        let (conn, t) = fixture()?;
        let response = super::super::execute_request(
            &conn,
            json!({"op":"attention_task","title":"Fix CI","thread":t}),
        )?;
        let job = start_root(&conn, &t, "agent", "Build", "main")?;
        recover(&conn)?;
        recover(&conn)?;
        let view = snapshot(&conn, Some(&t))?;
        assert_eq!(view["tasks"][0]["threads"][0], t);
        let timeline = json!({"op":"attention_task_activity", "id":response["id"]});
        let linked = super::super::execute_request(&conn, timeline.clone())?;
        assert_eq!(linked["activities"][0]["id"], job);
        assert_eq!(view["activities"][0]["id"], job);
        assert_eq!(view["activities"][0]["state"], "failed");
        super::super::execute_request(
            &conn,
            json!({"op":"attention_task","id":response["id"],"thread":t,"unlink":true,"done":true}),
        )?;
        assert_eq!(snapshot(&conn, None)?["tasks"][0]["threads"], json!([]));
        assert!(
            super::super::execute_request(&conn, timeline)?["activities"]
                .as_array()
                .expect("timeline")
                .is_empty()
        );
        assert!(!thread::store::get_thread(&conn, &t)?.deleted);
        Ok(())
    }
}
