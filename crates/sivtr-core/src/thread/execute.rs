//! Request envelope dispatcher shared by CLI, daemon, desktop API and MCP.

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::{json, Map, Value};

use crate::acp::AcpProcess;
use crate::record::WorkRef;

use super::model::*;
use super::ops;
use super::store;
use super::{binding, migrate, search, share, sync};

/// Execute one Thread request envelope `{ "op": "...", ... }`.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let Value::Object(mut fields) = request else {
        return Err(error(
            ThreadErrorCode::InvalidRequest,
            "thread request must be a JSON object with an `op` field",
        ));
    };
    let op = match fields.remove("op") {
        Some(Value::String(op)) => op,
        Some(_) => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "thread `op` must be a string",
            ))
        }
        None => {
            return Err(error(
                ThreadErrorCode::InvalidRequest,
                "thread request is missing the `op` field",
            ))
        }
    };
    if op == "thread_migrate" {
        let report = migrate::migrate_all(conn)?;
        return Ok(json!({"op": op, "migration": report}));
    }
    migrate::migrate_once(conn)?;
    match op.as_str() {
        "space_list" | "spaces" => {
            let mut value = ops::space_list(conn)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "space_set_policy" | "space_update" => {
            let mut value = ops::space_set_policy(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "space_create_team" => {
            let group = ops::required_str(&fields, "group")
                .or_else(|_| ops::required_str(&fields, "name"))?;
            let space = store::ensure_group_space(conn, &group)?;
            Ok(json!({"op": op, "space": space}))
        }
        "thread_list" | "list" => {
            let mut value = ops::thread_list(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_show" | "show" => {
            let mut value = ops::thread_show(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_live_create" => live_create(conn, &fields, &op),
        "thread_create" | "thread_new" | "create" | "new" | "thread_import" | "import"
            if ops::optional_bool(&fields, "live", false)? =>
        {
            live_create(conn, &fields, &op)
        }
        "thread_create" | "thread_new" | "create" | "new" | "thread_import" | "import" => {
            let mut value = ops::thread_create(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_append" | "append" => {
            let mut value = ops::thread_append(conn, &fields, false)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_external_append" | "external_append" => {
            let mut value = ops::thread_append(conn, &fields, true)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_fork" | "fork" => {
            let mut value = ops::thread_fork(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_merge" | "merge" | "thread_cherry_pick" | "cherry_pick" | "cherry-pick" => {
            let mut value = ops::thread_merge(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_compose" | "compose" => {
            let mut value = ops::thread_compose(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_split" | "split" => {
            let mut value = ops::thread_split(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_edit" | "edit" => {
            let mut value = ops::thread_edit(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_mask" | "mask" => {
            let mut value = ops::thread_edit_with_single(conn, &fields, "mask")?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_replace" | "replace" => {
            let mut value = ops::thread_edit_with_single(conn, &fields, "replace")?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_exclude" | "exclude" => {
            let mut value = ops::thread_exclude(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_reorder" | "reorder" => {
            let mut value = ops::thread_reorder(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_undo" | "undo" => {
            let mut value = ops::thread_undo(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_restore" | "restore" => {
            let mut value = ops::thread_restore(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_versions" | "versions" => {
            let mut value = ops::thread_versions(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_label" | "label" | "thread_label_add" | "thread_label_remove" => {
            if op.ends_with("_remove") {
                fields.entry("remove".to_string()).or_insert(json!(true));
            }
            let mut value = ops::thread_label(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_update" | "update_meta" => {
            let mut value = ops::thread_update(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_archive" | "archive" => {
            let mut value = ops::thread_archive(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_delete" | "delete" => {
            let mut value = ops::thread_delete(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_resolve" | "resolve" => resolve_request(conn, &fields),
        "thread_search" => {
            let mut value = search::search(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_share" | "share" => share::execute(conn, &fields),
        "thread_bind" | "bind" => binding::bind(conn, &fields),
        "thread_unbind" | "unbind" => binding::unbind(conn, &fields),
        "thread_continue_plan" | "continue_plan" => {
            let mut value = binding::continue_plan_json(conn, &fields)?;
            value["op"] = json!(op);
            Ok(value)
        }
        "thread_continue" | "continue" => {
            if ops::optional_bool(&fields, "execute", false)? {
                let (cmd_value, cwd) = validate_command_target(&fields)?;
                let argv = parse_command_argv(&cmd_value)?;
                let mut process = AcpProcess::spawn(&argv, Some(std::path::Path::new(&cwd)))
                    .context("failed to start ACP agent")?;
                let mut value = binding::continue_with_driver(conn, &fields, &mut process)?;
                value["op"] = json!(op);
                value["execution"] = json!("executed");
                Ok(value)
            } else {
                let mut value = binding::continue_plan_json(conn, &fields)?;
                value["op"] = json!(op);
                value["execution"] = json!("plan_only");
                value["note"] = json!(
                    "use `sivtr thread continue --execute` on the target node to launch ACP; core planning never spawns processes"
                );
                Ok(value)
            }
        }
        "thread_sync" | "sync" => sync::execute(conn, &Value::Object(fields)),
        other => Err(error(
            ThreadErrorCode::InvalidRequest,
            format!("unknown thread operation `{other}`"),
        )),
    }
}

/// Execute continue/resume/replay through an explicit-node ACP process and
/// forward each notification to `on_update` as it arrives.
pub fn continue_streaming(
    conn: &Connection,
    fields: &Map<String, Value>,
    on_update: &mut dyn FnMut(&Value) -> Result<()>,
) -> Result<Value> {
    let (cmd_value, cwd) = validate_command_target(fields)?;
    let argv = parse_command_argv(&cmd_value)?;
    let mut process = AcpProcess::spawn(&argv, Some(std::path::Path::new(&cwd)))
        .context("failed to start ACP agent")?;
    let mut value = binding::continue_with_driver_streaming(conn, fields, &mut process, on_update)?;
    value["op"] = json!("thread_continue_stream");
    value["execution"] = json!("executed");
    Ok(value)
}

fn parse_command_argv(value: &Value) -> Result<Vec<String>> {
    let argv: Vec<String> = match value {
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str().map(str::to_string).ok_or_else(|| {
                    error(
                        ThreadErrorCode::ExecutionRejected,
                        "`command` entries must be strings",
                    )
                })
            })
            .collect::<Result<Vec<_>>>()?,
        Value::String(text) => text.split_whitespace().map(str::to_string).collect(),
        _ => {
            return Err(error(
                ThreadErrorCode::ExecutionRejected,
                "`command` must be an argv array or command string",
            ))
        }
    };
    if argv.is_empty() {
        return Err(error(
            ThreadErrorCode::ExecutionRejected,
            "`command` must not be empty",
        ));
    }
    Ok(argv)
}

fn validate_command_target(fields: &Map<String, Value>) -> Result<(Value, String)> {
    let (_, cwd) = binding::validate_execution_target(fields)?;
    let command = fields.get("command").cloned().ok_or_else(|| {
        error(
            ThreadErrorCode::ExecutionRejected,
            "execution requires an explicit `command` argv array",
        )
    })?;
    Ok((command, cwd))
}

fn live_create(conn: &Connection, fields: &Map<String, Value>, op: &str) -> Result<Value> {
    let (cmd_value, cwd) = validate_command_target(fields)?;
    let argv = parse_command_argv(&cmd_value)?;
    let mut process = AcpProcess::spawn(&argv, Some(std::path::Path::new(&cwd)))
        .context("failed to start ACP agent")?;
    let mut value = binding::create_live_with_driver(conn, fields, &mut process)?;
    value["op"] = json!(op);
    Ok(value)
}

fn resolve_request(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let raw = ops::required_str(fields, "ref")?;
    let parsed: WorkRef = raw
        .parse()
        .with_context(|| format!("invalid ref `{raw}`"))?;
    if let Some((thread_id, version, turn)) = parsed.path.thread_parts() {
        let thread = store::get_thread(conn, thread_id)?;
        let version_id = version.unwrap_or(&thread.head_version);
        let version_obj = store::read_version(conn, version_id)?;
        let turn_id = turn.ok_or_else(|| {
            error(
                ThreadErrorCode::InvalidRequest,
                "resolve requires a turn in the thread ref",
            )
        })?;
        let turn_obj = store::read_turn(conn, turn_id)?;
        let items = store::read_turn_items(conn, turn_id)?;
        return Ok(json!({
            "op": "thread_resolve",
            "ref": WorkRef::thread_turn(thread_id, Some(version_id), turn_id).with_at(parsed.at).to_string(),
            "thread": thread,
            "version": version_obj,
            "turn": turn_obj,
            "items": items,
            "provenance": turn_obj.provenance,
            "scope": parsed.scope.name().unwrap_or("local"),
        }));
    }
    Err(error(
        ThreadErrorCode::InvalidRef,
        format!("legacy session ref `{raw}` was removed; use thread/<id>@<version>/<turn>"),
    ))
}

/// Encode a Thread error with its stable code for JSON transports.
pub fn error_json(err: &anyhow::Error) -> Value {
    match thread_error_of(err) {
        Some(thread) => json!({
            "error": thread.message,
            "code": thread.code.as_str(),
            "current_head": thread.current_head,
        }),
        None => json!({"error": format!("{err:#}")}),
    }
}
