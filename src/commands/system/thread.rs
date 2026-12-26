//! `sivtr thread` CLI surface: Thread/Version/Turn operations over the shared
//! core request envelope.

use std::io::IsTerminal;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};

use crate::cli::{
    ThreadAction, ThreadAppendArgs, ThreadArchiveArgs, ThreadBindArgs, ThreadCommand,
    ThreadComposeArgs, ThreadContinueArgs, ThreadDeleteArgs, ThreadEditArgs, ThreadExcludeArgs,
    ThreadForkArgs, ThreadImportArgs, ThreadJsonArgs, ThreadLabelArgs, ThreadListArgs,
    ThreadMergeArgs, ThreadNewArgs, ThreadReorderArgs, ThreadRestoreArgs, ThreadSearchArgs,
    ThreadShareArgs, ThreadShowArgs, ThreadSpacesArgs, ThreadSplitArgs, ThreadSyncArgs,
    ThreadUnbindArgs, ThreadUndoArgs, ThreadVersionsArgs,
};

fn read_json_file(path: &Path) -> Result<Value> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("Failed to read JSON file {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("Invalid JSON in {}", path.display()))
}

fn labels(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

fn insert_opt(map: &mut Map<String, Value>, key: &str, value: Option<String>) {
    if let Some(value) = value {
        map.insert(key.to_string(), json!(value));
    }
}

fn target_or_thread(
    target: Option<String>,
    thread: Option<String>,
    command: &str,
) -> Result<String> {
    target
        .or(thread)
        .context(format!("{command} requires a Thread id or ref"))
}

fn split_turn_values(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

fn request_for_action(action: ThreadAction) -> Result<(Value, bool)> {
    let (map, json_flag) = match action {
        ThreadAction::Spaces(ThreadSpacesArgs { json }) => (
            {
                let mut map = Map::new();
                map.insert("op".into(), json!("space_list"));
                map
            },
            json,
        ),
        ThreadAction::List(args) => {
            let ThreadListArgs {
                space,
                query,
                offset,
                limit,
                include_archived,
                include_deleted,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_list"));
            insert_opt(&mut map, "space", space);
            insert_opt(&mut map, "query", query);
            map.insert("offset".into(), json!(offset));
            map.insert("limit".into(), json!(limit));
            map.insert("include_archived".into(), json!(include_archived));
            map.insert("include_deleted".into(), json!(include_deleted));
            (map, json)
        }
        ThreadAction::Show(args) => {
            let ThreadShowArgs {
                target,
                thread,
                reference,
                version,
                turn_id,
                offset,
                limit,
                no_items,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_show"));
            map.insert(
                "ref".into(),
                json!(reference
                    .or(target)
                    .or(thread)
                    .context("show requires a Thread id or ref")?),
            );
            insert_opt(&mut map, "version", version);
            insert_opt(&mut map, "turn_id", turn_id);
            if let Some(offset) = offset {
                map.insert("turn_offset".into(), json!(offset));
            }
            if let Some(limit) = limit {
                map.insert("turn_limit".into(), json!(limit));
            }
            map.insert("include_items".into(), json!(!no_items));
            (map, json)
        }
        ThreadAction::New(args) => {
            let ThreadNewArgs {
                source,
                source_option,
                title,
                text,
                response,
                space,
                labels: label_values,
                tags,
                policy,
                cwd,
                events_file,
                records_file,
                events,
                records,
                turns,
                live,
                provider,
                node,
                consent,
                prompt,
                command,
                lease_holder,
                json,
            } = args;
            let mut map = Map::new();
            map.insert(
                "op".into(),
                json!(if live {
                    "thread_live_create"
                } else {
                    "thread_create"
                }),
            );
            insert_opt(&mut map, "source", source.or(source_option));
            insert_opt(&mut map, "title", title);
            insert_opt(&mut map, "text", text);
            insert_opt(&mut map, "response", response);
            insert_opt(&mut map, "space", space);
            if !label_values.is_empty() {
                map.insert("labels".into(), json!(labels(&label_values)));
            }
            if !tags.is_empty() {
                map.insert("tags".into(), json!(labels(&tags)));
            }
            insert_opt(&mut map, "policy", policy);
            insert_opt(&mut map, "cwd", cwd);
            if let Some(path) = events_file {
                map.insert("events".into(), read_json_file(&path)?);
            }
            if let Some(path) = records_file {
                map.insert("records".into(), read_json_file(&path)?);
            }
            if let Some(raw) = events {
                map.insert(
                    "events".into(),
                    serde_json::from_str(&raw).context("invalid `--events` JSON")?,
                );
            }
            if let Some(raw) = records {
                map.insert(
                    "records".into(),
                    serde_json::from_str(&raw).context("invalid `--records` JSON")?,
                );
            }
            if let Some(raw) = turns {
                map.insert(
                    "turns".into(),
                    serde_json::from_str(&raw).context("invalid `--turns` JSON")?,
                );
            }
            insert_opt(&mut map, "provider", provider);
            insert_opt(&mut map, "node", node);
            if consent {
                map.insert("consent".into(), json!(true));
            }
            insert_opt(&mut map, "prompt", prompt);
            if !command.is_empty() {
                map.insert("command".into(), json!(command));
            }
            insert_opt(&mut map, "lease_holder", lease_holder);
            (map, json)
        }
        ThreadAction::Import(ThreadImportArgs {
            source,
            title,
            json,
        }) => {
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_import"));
            map.insert("source".into(), json!(source));
            insert_opt(&mut map, "title", title);
            (map, json)
        }
        ThreadAction::Append(args) => {
            let ThreadAppendArgs {
                target,
                thread,
                expected,
                text,
                response,
                message,
                events_file,
                records_file,
                events,
                records,
                turns,
                provider,
                session_id,
                lease_holder,
                external,
                json,
            } = args;
            let mut map = Map::new();
            map.insert(
                "op".into(),
                json!(if external {
                    "thread_external_append"
                } else {
                    "thread_append"
                }),
            );
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "append")?),
            );
            insert_opt(&mut map, "expected", expected);
            insert_opt(&mut map, "text", text);
            insert_opt(&mut map, "response", response);
            insert_opt(&mut map, "message", message);
            insert_opt(&mut map, "provider", provider.clone());
            insert_opt(&mut map, "session_id", session_id.clone());
            if provider.is_some() && session_id.is_some() {
                let mut producer = Map::new();
                producer.insert("provider".into(), json!(provider));
                producer.insert("session_id".into(), json!(session_id));
                insert_opt(&mut producer, "lease_holder", lease_holder);
                map.insert("producer".into(), Value::Object(producer));
            }
            if let Some(path) = events_file {
                map.insert("events".into(), read_json_file(&path)?);
            }
            if let Some(path) = records_file {
                map.insert("records".into(), read_json_file(&path)?);
            }
            if let Some(raw) = events {
                map.insert(
                    "events".into(),
                    serde_json::from_str(&raw).context("invalid `--events` JSON")?,
                );
            }
            if let Some(raw) = records {
                map.insert(
                    "records".into(),
                    serde_json::from_str(&raw).context("invalid `--records` JSON")?,
                );
            }
            if let Some(raw) = turns {
                map.insert(
                    "turns".into(),
                    serde_json::from_str(&raw).context("invalid `--turns` JSON")?,
                );
            }
            (map, json)
        }
        ThreadAction::Fork(args) => {
            let ThreadForkArgs {
                target,
                thread,
                version,
                title,
                space,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_fork"));
            map.insert(
                "ref".into(),
                json!(target_or_thread(target, thread, "fork")?),
            );
            insert_opt(&mut map, "version", version);
            insert_opt(&mut map, "title", title);
            insert_opt(&mut map, "space", space);
            (map, json)
        }
        ThreadAction::Merge(args) => {
            let ThreadMergeArgs {
                target,
                source: source_positional,
                thread,
                sources,
                expected,
                message,
                turns,
                at,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_merge"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "merge")?),
            );
            let mut all_sources = sources;
            if let Some(source) = source_positional {
                all_sources.push(source);
            }
            anyhow::ensure!(
                !all_sources.is_empty(),
                "merge requires at least one source"
            );
            let turns = split_turn_values(&turns);
            let mut source_values = Vec::new();
            for source in all_sources {
                let mut entry = Map::new();
                if source.starts_with("thread/") || source.contains(":thread/") {
                    entry.insert("ref".into(), json!(source));
                } else if source.starts_with("version:") {
                    entry.insert(
                        "version".into(),
                        json!(source.trim_start_matches("version:")),
                    );
                } else {
                    entry.insert("thread".into(), json!(source));
                }
                if !turns.is_empty() {
                    entry.insert("turns".into(), json!(turns));
                }
                if let Some(at) = at {
                    entry.insert("at".into(), json!(at));
                }
                source_values.push(Value::Object(entry));
            }
            map.insert("sources".into(), Value::Array(source_values));
            insert_opt(&mut map, "expected", expected);
            insert_opt(&mut map, "message", message);
            (map, json)
        }
        ThreadAction::Compose(args) => {
            let ThreadComposeArgs {
                sources,
                title,
                space,
                message,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_compose"));
            map.insert(
                "sources".into(),
                Value::Array(
                    sources
                        .into_iter()
                        .map(|source| {
                            let mut entry = Map::new();
                            if source.starts_with("thread/") || source.contains(":thread/") {
                                entry.insert("ref".into(), json!(source));
                            } else if let Some(version) = source.strip_prefix("version:") {
                                entry.insert("version".into(), json!(version));
                            } else {
                                entry.insert("thread".into(), json!(source));
                            }
                            Value::Object(entry)
                        })
                        .collect(),
                ),
            );
            insert_opt(&mut map, "title", title);
            insert_opt(&mut map, "space", space);
            insert_opt(&mut map, "message", message);
            (map, json)
        }
        ThreadAction::Split(args) => {
            let ThreadSplitArgs {
                target,
                thread,
                version,
                turns,
                title,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_split"));
            map.insert(
                "ref".into(),
                json!(target_or_thread(target, thread, "split")?),
            );
            insert_opt(&mut map, "version", version);
            map.insert("turns".into(), json!(split_turn_values(&turns)));
            insert_opt(&mut map, "title", title);
            (map, json)
        }
        ThreadAction::Edit(args) => {
            let ThreadEditArgs {
                target,
                thread,
                expected,
                version,
                turn_id,
                position,
                action,
                index,
                path,
                value,
                edits,
                message,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_edit"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "edit")?),
            );
            insert_opt(&mut map, "expected", expected);
            insert_opt(&mut map, "version", version);
            insert_opt(&mut map, "turn_id", turn_id);
            if let Some(position) = position {
                map.insert("position".into(), json!(position));
            }
            if let Some(edits) = edits {
                let value: Value =
                    serde_json::from_str(&edits).context("invalid `--edits` JSON")?;
                map.insert("edits".into(), value);
            } else {
                let path = path.context("`edit` requires `--path` or `--edits`")?;
                let mut edit = Map::new();
                edit.insert("action".into(), json!(action));
                edit.insert("index".into(), json!(index.unwrap_or(1)));
                edit.insert("path".into(), json!(path));
                if let Some(value) = value {
                    edit.insert(
                        "value".into(),
                        match serde_json::from_str(&value) {
                            Ok(parsed) => parsed,
                            Err(_) => Value::String(value),
                        },
                    );
                }
                map.insert("edits".into(), json!([Value::Object(edit)]));
            }
            insert_opt(&mut map, "message", message);
            (map, json)
        }
        ThreadAction::Exclude(args) => {
            let ThreadExcludeArgs {
                target,
                thread,
                expected,
                turns,
                message,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_exclude"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "exclude")?),
            );
            insert_opt(&mut map, "expected", expected);
            let turns = split_turn_values(&turns);
            anyhow::ensure!(!turns.is_empty(), "exclude requires at least one Turn");
            map.insert("turns".into(), json!(turns));
            insert_opt(&mut map, "message", message);
            (map, json)
        }
        ThreadAction::Reorder(args) => {
            let ThreadReorderArgs {
                target,
                thread,
                expected,
                turns,
                message,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_reorder"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "reorder")?),
            );
            insert_opt(&mut map, "expected", expected);
            let turns = split_turn_values(&turns);
            anyhow::ensure!(!turns.is_empty(), "reorder requires Turn order");
            map.insert("turns".into(), json!(turns));
            insert_opt(&mut map, "message", message);
            (map, json)
        }
        ThreadAction::Undo(args) => {
            let ThreadUndoArgs {
                target,
                thread,
                expected,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_undo"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "undo")?),
            );
            insert_opt(&mut map, "expected", expected);
            (map, json)
        }
        ThreadAction::Versions(args) => {
            let ThreadVersionsArgs {
                target,
                thread,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_versions"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "versions")?),
            );
            (map, json)
        }
        ThreadAction::Restore(args) => {
            let ThreadRestoreArgs {
                target,
                thread,
                version,
                target_version,
                expected,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_restore"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "restore")?),
            );
            insert_opt(&mut map, "version", target_version.or(version));
            insert_opt(&mut map, "expected", expected);
            (map, json)
        }
        ThreadAction::Label(args) => {
            let ThreadLabelArgs {
                target,
                version,
                label,
                remove,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_label"));
            if let Some(version) = version {
                map.insert("version".into(), json!(version));
            } else {
                let target = target.context("label requires a Thread target or `--version`")?;
                map.insert("thread".into(), json!(target));
            }
            map.insert("label".into(), json!(label));
            if remove {
                map.insert("remove".into(), json!(true));
            }
            (map, json)
        }
        ThreadAction::Archive(args) => {
            let ThreadArchiveArgs {
                target,
                thread,
                unarchive,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_archive"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "archive")?),
            );
            map.insert("archived".into(), json!(!unarchive));
            (map, json)
        }
        ThreadAction::Delete(args) => {
            let ThreadDeleteArgs {
                target,
                thread,
                undelete,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_delete"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "delete")?),
            );
            map.insert("deleted".into(), json!(!undelete));
            (map, json)
        }
        ThreadAction::Share(args) => {
            let ThreadShareArgs {
                target,
                thread,
                version,
                no_attachments,
                expires,
                confirm,
                preview,
                recipient,
                mode,
                id,
                remote,
                key_file,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_share"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "share")?),
            );
            if let Some(version) = version {
                map.insert("version".into(), json!(version));
            }
            map.insert("include_attachments".into(), json!(!no_attachments));
            insert_opt(&mut map, "expires", expires);
            if confirm {
                map.insert("confirm".into(), json!(true));
            }
            insert_opt(&mut map, "preview", preview);
            insert_opt(&mut map, "recipient", recipient);
            insert_opt(&mut map, "mode", mode);
            insert_opt(&mut map, "id", id);
            insert_opt(&mut map, "remote", remote);
            insert_opt(
                &mut map,
                "key_file",
                key_file.map(|path| path.display().to_string()),
            );
            (map, json)
        }
        ThreadAction::Bind(args) => {
            let ThreadBindArgs {
                target,
                thread,
                provider,
                session_id,
                cwd,
                transport,
                capabilities,
                lease_holder,
                until,
                expected,
                replace,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_bind"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "bind")?),
            );
            map.insert("provider".into(), json!(provider));
            map.insert("session_id".into(), json!(session_id));
            map.insert("cwd".into(), json!(cwd));
            insert_opt(&mut map, "transport", transport);
            if !capabilities.is_empty() {
                map.insert("capabilities".into(), json!(capabilities));
            }
            insert_opt(&mut map, "lease_holder", lease_holder);
            insert_opt(&mut map, "until", until);
            insert_opt(&mut map, "expected", expected);
            if replace {
                map.insert("replace".into(), json!(true));
            }
            (map, json)
        }
        ThreadAction::Unbind(ThreadUnbindArgs {
            target,
            thread,
            expected,
            lease_holder,
            force,
            json,
        }) => {
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_unbind"));
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "unbind")?),
            );
            insert_opt(&mut map, "expected", expected);
            insert_opt(&mut map, "lease_holder", lease_holder);
            if force {
                map.insert("force".into(), json!(true));
            }
            (map, json)
        }
        ThreadAction::Continue(args) => {
            let ThreadContinueArgs {
                target,
                thread,
                node,
                cwd,
                consent,
                prompt,
                provider,
                transport,
                capabilities,
                lease_holder,
                until,
                turns,
                command,
                execute,
                stream,
                json,
            } = args;
            let mut map = Map::new();
            map.insert(
                "op".into(),
                json!(if execute {
                    "thread_continue"
                } else {
                    "thread_continue_plan"
                }),
            );
            map.insert(
                "thread".into(),
                json!(target_or_thread(target, thread, "continue")?),
            );
            insert_opt(&mut map, "node", node);
            insert_opt(&mut map, "cwd", cwd);
            if consent {
                map.insert("consent".into(), json!(true));
            }
            insert_opt(&mut map, "prompt", prompt);
            insert_opt(&mut map, "provider", provider);
            insert_opt(&mut map, "transport", transport);
            if !capabilities.is_empty() {
                map.insert("capabilities".into(), json!(capabilities));
            }
            insert_opt(&mut map, "lease_holder", lease_holder);
            insert_opt(&mut map, "until", until);
            if !turns.is_empty() {
                map.insert("turns".into(), json!(turns));
            }
            if !command.is_empty() {
                map.insert("command".into(), json!(command));
            }
            if execute {
                map.insert("execute".into(), json!(true));
            }
            if stream && execute {
                map.insert("stream".into(), json!(true));
            }
            (map, json)
        }
        ThreadAction::Search(args) => {
            let ThreadSearchArgs {
                query,
                provider,
                space,
                thread,
                source_kind,
                offset,
                limit,
                json,
            } = args;
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_search"));
            insert_opt(&mut map, "query", query);
            insert_opt(&mut map, "provider", provider);
            insert_opt(&mut map, "space", space);
            insert_opt(&mut map, "thread", thread);
            insert_opt(&mut map, "source_kind", source_kind);
            map.insert("offset".into(), json!(offset));
            map.insert("limit".into(), json!(limit));
            (map, json)
        }
        ThreadAction::Sync(args) => {
            let ThreadSyncArgs {
                direction,
                push,
                pull,
                status,
                remote,
                key_file,
                json,
            } = args;
            let resolved_direction = if status {
                "status"
            } else if push && pull {
                "both"
            } else if push {
                "push"
            } else if pull {
                "pull"
            } else {
                direction.as_str()
            };
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_sync"));
            map.insert("direction".into(), json!(resolved_direction));
            insert_opt(&mut map, "remote", remote);
            insert_opt(&mut map, "key_file", key_file);
            (map, json)
        }
        ThreadAction::Migrate(ThreadJsonArgs { json }) => {
            let mut map = Map::new();
            map.insert("op".into(), json!("thread_migrate"));
            (map, json)
        }
    };
    if let Some(Value::String(op)) = map.get("op") {
        let _ = op;
    }
    Ok((Value::Object(map), json_flag))
}

fn emit(value: &Value, json_flag: bool) -> Result<()> {
    if json_flag || !std::io::stdout().is_terminal() {
        println!("{}", serde_json::to_string_pretty(value)?);
        return Ok(());
    }
    match value.get("threads").and_then(Value::as_array) {
        Some(threads) if value.get("op") == Some(&json!("thread_list")) => {
            println!("{} thread(s)", value["total"]);
            for thread in threads {
                println!(
                    "{}  {}  head={}",
                    thread["id"].as_str().unwrap_or_default(),
                    thread["title"].as_str().unwrap_or_default(),
                    thread["head_version"].as_str().unwrap_or_default()
                );
            }
        }
        _ => println!("{}", serde_json::to_string_pretty(value)?),
    }
    Ok(())
}

pub fn execute(command: ThreadCommand) -> Result<()> {
    let (request, json_flag) = request_for_action(command.action)?;
    let conn = sivtr_core::archive::open().context("failed to open the workspace archive")?;
    let streaming = request
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let value = if streaming {
        crate::thread_api::execute_request_streaming(&conn, request, &mut |update| {
            eprintln!("{}", serde_json::to_string(update)?);
            Ok(())
        })?
    } else {
        crate::thread_api::execute_request(&conn, request)?
    };
    emit(&value, json_flag)
}
