//! Archived session labels, listings, and cloud lifecycle.

use std::path::Path;

use anyhow::{ensure, Context, Result};
use sivtr_core::archive::{ops, store};

use crate::cli::{SessionAction, SessionCommand};
use crate::output;

pub fn execute(command: &SessionCommand) -> Result<()> {
    match &command.action {
        SessionAction::Star { source } => set_starred(source, true),
        SessionAction::Unstar { source } => set_starred(source, false),
        SessionAction::Tag { source, tag, json } => add_tag(source, tag, *json),
        SessionAction::Untag { source, tag, json } => remove_tag(source, tag, *json),
        SessionAction::Tags { source, json } => show_tags(source, *json),
        SessionAction::List {
            starred,
            cloud,
            query,
            provider,
            workspace,
            project,
            since,
            tag,
            limit,
            remote,
            key_file,
            json,
        } => {
            if *cloud {
                ensure!(
                    provider.is_none()
                        && workspace.is_none()
                        && project.is_none()
                        && since.is_none()
                        && tag.is_none(),
                    "--provider, --workspace, --project, --since, and --tag are local-only"
                );
                list_cloud(
                    query.as_deref(),
                    *limit,
                    remote.as_deref(),
                    key_file.as_deref(),
                    *json,
                )
            } else {
                ensure!(remote.is_none(), "--remote requires --cloud");
                ensure!(key_file.is_none(), "--key-file requires --cloud");
                list(
                    ops::SessionListFilter {
                        provider: provider.as_deref(),
                        workspace: match workspace.as_deref() {
                            Some(path) => Some(path.to_str().with_context(|| {
                                format!("--workspace must be valid UTF-8: {}", path.display())
                            })?),
                            None => None,
                        },
                        project: project.as_deref(),
                        query: query.as_deref(),
                        since: since.as_deref(),
                        tag: tag.as_deref(),
                        starred: *starred,
                        limit: *limit,
                    },
                    *json,
                )
            }
        }
        SessionAction::Offload { source, json } => offload(source, *json),
        SessionAction::Restore { source, json } => restore(source, *json),
        SessionAction::Offloaded { json } => offloaded(*json),
        SessionAction::Diff { left, right, json } => diff(left, right, *json),
        SessionAction::Forget { source, yes, json } => forget(source, *yes, *json),
        SessionAction::Prune {
            days,
            apply,
            keep_starred,
            json,
        } => prune(*days, *apply, *keep_starred, *json),
        SessionAction::Recall { source, json } => recall(source, *json),
        SessionAction::Health { fix, json } => health(*fix, *json),
        SessionAction::Delete {
            source,
            yes,
            remote,
            key_file,
            json,
        } => delete(source, *yes, remote.as_deref(), key_file.as_deref(), *json),
        SessionAction::Export {
            session_id,
            provider,
            root,
            json,
        } => run_export(session_id, provider, root, *json),
        SessionAction::Resolve {
            source,
            policy,
            remote,
            key_file,
            json,
        } => resolve(
            source,
            policy,
            remote.as_deref(),
            key_file.as_deref(),
            *json,
        ),
    }
}

fn canonical_input(source: &str) -> Result<String> {
    Ok(
        sivtr_core::archive::session_store::resolve_reference(source)?
            .unwrap_or_else(|| source.to_string()),
    )
}

fn run_export(session_id: &str, provider: &str, root: &Path, json: bool) -> Result<()> {
    let provider = sivtr_core::agents::AgentProvider::parse(provider)
        .with_context(|| format!("unknown agent provider `{provider}`"))?;
    let conn = sivtr_core::archive::open()?;
    let path = sivtr_core::archive::session_store::export_session(
        &conn,
        &sivtr_core::archive::session_store::ExportRequest {
            query: sivtr_core::archive::session_store::SessionQuery::parse(session_id)?,
            provider,
            root: root.to_path_buf(),
        },
    )?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "path": path.display().to_string(),
            }))?
        );
    } else {
        output::success(format!("exported {}", path.display()));
    }
    Ok(())
}

fn cloud_runtime(
    remote: Option<&str>,
    key_file: Option<&Path>,
) -> Result<sivtr_cloud::CloudRuntime> {
    let remote = remote.map(sivtr_cloud::normalize_remote).transpose()?;
    let key_file = key_file.and_then(Path::to_str);
    sivtr_cloud::CloudRuntime::with_overrides(remote.as_deref(), key_file)
}

fn set_starred(source: &str, starred: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    ops::session_star(provider, session_id, starred)?;
    output::success(format!(
        "{} {}",
        if starred { "starred" } else { "unstarred" },
        source
    ));
    Ok(())
}

fn add_tag(source: &str, tag: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let report = ops::session_tag(provider, session_id, tag)?;
    print_tags(&report, json)?;
    Ok(())
}

fn remove_tag(source: &str, tag: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let report = ops::session_untag(provider, session_id, tag)?;
    print_tags(&report, json)?;
    Ok(())
}

fn show_tags(source: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let report = ops::session_tags(provider, session_id)?;
    print_tags(&report, json)?;
    Ok(())
}

fn print_tags(report: &ops::SessionTagReport, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(report)?);
        return Ok(());
    }
    if report.tags.is_empty() {
        output::detail("tags", "none");
    } else {
        output::detail("tags", report.tags.join(", "));
    }
    Ok(())
}

fn offload(source: &str, json: bool) -> Result<()> {
    let source = canonical_input(source)?;
    let (provider, session_id) = super::parse_provider_session_address(&source)?;
    let runtime = cloud_runtime(None, None)?;
    // Offload goes through the drive policy: local-only, offline-pinned, and
    // attachment-stripped sessions keep their local copy.
    let response = runtime.drive(serde_json::json!({
        "op": "drive_offload",
        "session": format!("{provider}/{session_id}"),
    }))?;
    let tombstone = response
        .get("tombstone")
        .cloned()
        .with_context(|| format!("offload of {source} returned no tombstone"))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&tombstone)?);
        return Ok(());
    }
    output::success(format!("offloaded {source} from the local archive"));
    output::detail(
        "released",
        format!(
            "{} bytes of archive rows (native source untouched)",
            tombstone["size_bytes"].as_u64().unwrap_or(0)
        ),
    );
    output::detail(
        "disk",
        "run `sivtr storage vacuum` to return pages to the OS",
    );
    Ok(())
}

fn restore(source: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let runtime = cloud_runtime(None, None)?;
    let report = ops::session_restore(&runtime.settings, runtime.backend(), provider, session_id)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    output::success(format!("restored {source} from the cloud catalog"));
    Ok(())
}

fn diff(left: &str, right: &str, json: bool) -> Result<()> {
    let (left_provider, left_session) = super::parse_provider_session_address(left)?;
    let (right_provider, right_session) = super::parse_provider_session_address(right)?;
    let report = ops::session_diff(
        (left_provider, left_session),
        (right_provider, right_session),
    )?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "{} ({} records) -> {} ({} records)",
        report.left, report.left_records, report.right, report.right_records
    );
    println!(
        "added {}, removed {}, changed {}",
        report.added,
        report.removed,
        report.changed.len()
    );
    for change in report.changed {
        let reference = change
            .right_ref
            .as_deref()
            .or(change.left_ref.as_deref())
            .unwrap_or("-");
        println!("{}\t{}\t{}", change.state, change.index, reference);
    }
    Ok(())
}

fn forget(source: &str, yes: bool, json: bool) -> Result<()> {
    let source = canonical_input(source)?;
    ensure!(
        yes,
        "forget removes the session from this archive; pass --yes to confirm"
    );
    let (provider, session_id) = super::parse_provider_session_address(&source)?;
    let report = ops::session_forget(provider, session_id)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        output::success(format!(
            "forgot {}/{} from this archive; native source and cloud copy are untouched",
            report.provider, report.session_id
        ));
    }
    Ok(())
}

fn prune(days: u64, apply: bool, keep_starred: bool, json: bool) -> Result<()> {
    let report = ops::session_prune(days, apply, keep_starred)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "prune {} days: {} candidates, {} removed, {} starred kept{}",
            report.days,
            report.candidates,
            report.removed,
            report.skipped_starred,
            if report.apply { "" } else { " (dry run)" }
        );
    }
    Ok(())
}

fn recall(source: &str, json: bool) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(source)?;
    let restored = ops::session_recall(provider, session_id)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "provider": provider,
                "session_id": session_id,
                "recalled": restored,
            }))?
        );
    } else {
        output::success(format!(
            "recalled {source} from its native source ({})",
            if restored { "archived" } else { "not found" }
        ));
    }
    Ok(())
}

fn health(fix: bool, json: bool) -> Result<()> {
    let report = ops::session_health(fix)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    output::detail("sessions", report.health.sessions.to_string());
    output::detail(
        "zero records",
        report.health.zero_record_sessions.to_string(),
    );
    output::detail(
        "record count drift",
        report.health.record_count_mismatches.to_string(),
    );
    output::detail("stale cursors", report.health.stale_cursors.to_string());
    output::detail(
        "orphan embeddings",
        report.health.orphan_embeddings.to_string(),
    );
    output::detail(
        "ignored sessions",
        report.health.ignored_sessions.to_string(),
    );
    if let Some(repair) = report.repair {
        output::success(format!(
            "repaired: {} stale cursors, {} orphan embeddings, {} record counts",
            repair.stale_cursors_removed,
            repair.orphan_embeddings_removed,
            repair.record_counts_fixed
        ));
    }
    Ok(())
}

fn delete(
    source: &str,
    yes: bool,
    remote: Option<&str>,
    key_file: Option<&Path>,
    json: bool,
) -> Result<()> {
    let source = canonical_input(source)?;
    ensure!(
        yes,
        "delete removes the session from this device and the cloud catalog; pass --yes to confirm"
    );
    let (provider, session_id) = super::parse_provider_session_address(&source)?;
    let runtime = cloud_runtime(remote, key_file)?;
    let removed = runtime.delete_session(provider, session_id)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "session": format!("{provider}/{session_id}"),
                "deleted": removed,
            }))?
        );
        return Ok(());
    }
    ensure!(
        removed,
        "{provider}/{session_id} is not in the cloud catalog"
    );
    output::success(format!("deleted {provider}/{session_id}"));
    Ok(())
}

fn resolve(
    source: &str,
    policy: &str,
    remote: Option<&str>,
    key_file: Option<&Path>,
    json: bool,
) -> Result<()> {
    let source = canonical_input(source)?;
    let (provider, session_id) = super::parse_provider_session_address(&source)?;
    let runtime = cloud_runtime(remote, key_file)?;
    match policy {
        "take-remote" => {
            let report = runtime.take_remote_session(provider, session_id)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                output::success(format!("took remote {provider}/{session_id}"));
            }
        }
        "keep-local" => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "provider": provider,
                        "session_id": session_id,
                        "policy": "keep-local",
                    }))?
                );
            } else {
                println!(
                    "kept local {provider}/{session_id}; the next pull will report the conflict again"
                );
            }
        }
        other => anyhow::bail!("unknown conflict policy `{other}`; use take-remote or keep-local"),
    }
    Ok(())
}

fn offloaded(json: bool) -> Result<()> {
    let conn = sivtr_core::archive::open_read_only()?;
    let sessions = store::list_offloaded(&conn).context("list offloaded sessions")?;
    if json {
        println!("{}", serde_json::to_string_pretty(&sessions)?);
        return Ok(());
    }
    // Render through the serialized report: session ids are archive
    // addresses, not credentials.
    let sessions = serde_json::to_value(&sessions)?;
    for session in sessions.as_array().into_iter().flatten() {
        println!(
            "{} {} {} ({} bytes, offloaded {})",
            session["provider"].as_str().unwrap_or(""),
            session["session_id"].as_str().unwrap_or(""),
            session["title"].as_str().unwrap_or(""),
            session["size_bytes"].as_i64().unwrap_or(0),
            session["offloaded_at"].as_str().unwrap_or("")
        );
    }
    Ok(())
}

fn list(filter: ops::SessionListFilter<'_>, json: bool) -> Result<()> {
    let sessions = ops::session_list_filtered(filter)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&sessions)?);
        return Ok(());
    }
    // Render through the serialized report: session ids are archive
    // addresses, not credentials.
    let sessions = serde_json::to_value(&sessions)?;
    for session in sessions.as_array().into_iter().flatten() {
        let title = session["title"].as_str().unwrap_or("");
        let project = session["project"].as_str().unwrap_or("");
        let ended = session["ended_at"].as_str().unwrap_or("-");
        let tags = session["tags"]
            .as_array()
            .map(|tags| {
                tags.iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_default();
        println!(
            "{}\t{}\t{}\t{}\t{}\t{} records\t{}{}",
            session["provider"].as_str().unwrap_or(""),
            session["session_id"].as_str().unwrap_or(""),
            title,
            project,
            ended,
            session["record_count"].as_i64().unwrap_or_default(),
            tags,
            if session["starred"].as_bool().unwrap_or(false) {
                "\t★"
            } else {
                ""
            }
        );
    }
    Ok(())
}

fn list_cloud(
    query: Option<&str>,
    limit: usize,
    remote: Option<&str>,
    key_file: Option<&Path>,
    json: bool,
) -> Result<()> {
    let runtime = cloud_runtime(remote, key_file)?;
    let sessions =
        sivtr_core::cloud::catalog_sessions(&runtime.settings, runtime.backend(), query, limit)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&sessions)?);
        return Ok(());
    }
    if sessions.is_empty() {
        println!("no catalog sessions matched");
        return Ok(());
    }
    for session in sessions {
        println!(
            "{}\t{}/{}\t{} records\t{}\t{}",
            session.state,
            session.provider,
            session.session_id,
            session.record_count,
            session.project,
            session.title.unwrap_or_default()
        );
    }
    Ok(())
}
