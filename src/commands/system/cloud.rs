//! Cloud sync and capability sharing command handlers.

use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use sivtr_cloud::{
    backend_for_settings, normalize_remote, settings_for_init, web_credentials_delete,
    web_credentials_set, web_credentials_status, StoredCredentials,
};
use sivtr_core::cloud::{self, CapabilityScope};
use sivtr_core::share;

use crate::cli::{
    ShareAction, ShareAttachArgs, ShareAuditArgs, ShareCommand, ShareCreateArgs, ShareDeviceAction,
    ShareDeviceCommand, ShareDeviceListArgs, ShareDeviceRevokeArgs, ShareListArgs, SharePruneArgs,
    ShareRegisterArgs, ShareRevokeArgs, SyncAction, SyncCatalogArgs, SyncCommand,
    SyncCredentialsAction, SyncCredentialsCommand, SyncCredentialsDeleteArgs,
    SyncCredentialsSetArgs, SyncCredentialsStatusArgs, SyncDeleteArgs, SyncGcArgs, SyncInitArgs,
    SyncKeyAction, SyncKeyCommand, SyncKeyExportArgs, SyncKeyImportArgs, SyncPullArgs,
    SyncRekeyArgs, SyncRemoteArgs, SyncResolveArgs, SyncRetentionArgs,
};

pub fn execute_sync(command: &SyncCommand) -> Result<()> {
    match &command.action {
        SyncAction::Init(args) => sync_init(args),
        SyncAction::Now(args) => sync_now(args),
        SyncAction::Status(args) => sync_status(args),
        SyncAction::Doctor(args) => sync_doctor(args),
        SyncAction::Catalog(args) => sync_catalog(args),
        SyncAction::Pull(args) => sync_pull_session(args),
        SyncAction::Retention(args) => sync_retention(args),
        SyncAction::Resolve(args) => sync_resolve(args),
        SyncAction::Delete(args) => sync_delete(args),
        SyncAction::Key(command) => sync_key(command),
        SyncAction::Rekey(args) => sync_rekey(args),
        SyncAction::Gc(args) => sync_gc(args),
        SyncAction::Credentials(command) => sync_credentials(command),
    }
}

fn sync_credentials(command: &SyncCredentialsCommand) -> Result<()> {
    match &command.action {
        SyncCredentialsAction::Set(args) => credentials_set(args),
        SyncCredentialsAction::Status(args) => credentials_status(args),
        SyncCredentialsAction::Delete(args) => credentials_delete(args),
    }
}

fn credentials_set(args: &SyncCredentialsSetArgs) -> Result<()> {
    let bytes = std::fs::read(&args.from_file).with_context(|| {
        format!(
            "Failed to read credential file {}",
            args.from_file.display()
        )
    })?;
    let credentials: StoredCredentials =
        serde_json::from_slice(&bytes).context("Credential file must contain JSON")?;
    web_credentials_set(
        &args.profile,
        &credentials.access_key_id,
        &credentials.secret_access_key,
        credentials.session_token.as_deref(),
    )?;
    if args.json {
        print_json(&serde_json::json!({ "profile": args.profile, "configured": true }))?;
    } else {
        println!("credentials stored in OS keychain: {}", args.profile);
    }
    Ok(())
}

fn credentials_status(args: &SyncCredentialsStatusArgs) -> Result<()> {
    let configured = web_credentials_status(&args.profile)?;
    if args.json {
        print_json(&serde_json::json!({ "profile": args.profile, "configured": configured }))?;
    } else {
        println!(
            "{}: {}",
            args.profile,
            if configured {
                "configured"
            } else {
                "not configured"
            }
        );
    }
    Ok(())
}

fn credentials_delete(args: &SyncCredentialsDeleteArgs) -> Result<()> {
    web_credentials_delete(&args.profile)?;
    if args.json {
        print_json(&serde_json::json!({ "profile": args.profile, "configured": false }))?;
    } else {
        println!("credentials deleted from OS keychain: {}", args.profile);
    }
    Ok(())
}

fn sync_catalog(args: &SyncCatalogArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let sessions = cloud::catalog_sessions(
        &settings,
        backend.as_ref(),
        args.query.as_deref(),
        args.limit,
    )?;
    if args.json {
        print_json(&serde_json::json!({ "sessions": sessions }))
    } else if sessions.is_empty() {
        println!("no catalog sessions matched");
        Ok(())
    } else {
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
}

fn sync_pull_session(args: &SyncPullArgs) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(&args.source)?;
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let report =
        cloud::pull_session_with_settings(&settings, backend.as_ref(), provider, session_id)?;
    let value = serde_json::to_value(report)?;
    if args.json {
        print_json(&value)
    } else {
        println!(
            "pulled {}/{}: {} added, {} unchanged",
            provider,
            session_id,
            value["sessions_added"].as_u64().unwrap_or(0),
            value["sessions_unchanged"].as_u64().unwrap_or(0)
        );
        if let Some(conflicts) = value["conflicts"].as_array() {
            for conflict in conflicts {
                if let Some(conflict) = conflict.as_str() {
                    println!("conflict: {conflict}");
                }
            }
        }
        Ok(())
    }
}

fn sync_retention(args: &SyncRetentionArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let report =
        cloud::offload_older_than_days(&settings, backend.as_ref(), args.days, args.apply)?;
    if args.json {
        print_json(&report)
    } else {
        println!(
            "retention ({} days): {} candidates, {} offloaded, {} skipped",
            args.days, report.candidates, report.offloaded, report.skipped
        );
        for error in report.errors {
            eprintln!("error: {error}");
        }
        if !args.apply && report.candidates > 0 {
            println!("re-run with --apply to offload candidates");
        }
        Ok(())
    }
}

fn sync_resolve(args: &SyncResolveArgs) -> Result<()> {
    let (provider, session_id) = super::parse_provider_session_address(&args.source)?;
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    match args.policy.as_str() {
        "take-remote" => {
            let report = cloud::take_remote_session_with_settings(
                &settings,
                backend.as_ref(),
                provider,
                session_id,
            )?;
            if args.json {
                print_json(&report)
            } else {
                println!("took remote {}/{}", provider, session_id);
                Ok(())
            }
        }
        "keep-local" => {
            let value = serde_json::json!({
                "provider": provider,
                "session_id": session_id,
                "policy": "keep-local",
            });
            if args.json {
                print_json(&value)
            } else {
                println!(
                    "kept local {}/{}; the next pull will report the conflict again",
                    provider, session_id
                );
                Ok(())
            }
        }
        other => anyhow::bail!("unknown conflict policy `{other}`; use take-remote or keep-local"),
    }
}

fn sync_delete(args: &SyncDeleteArgs) -> Result<()> {
    ensure!(
        args.yes,
        "delete removes the session from this device and the cloud catalog; pass --yes to confirm"
    );
    let (provider, session_id) = super::parse_provider_session_address(&args.source)?;
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let removed =
        cloud::delete_session_with_settings(&settings, backend.as_ref(), provider, session_id)?;
    if args.json {
        print_json(&serde_json::json!({
            "session": format!("{provider}/{session_id}"),
            "deleted": removed,
        }))
    } else if removed {
        println!("deleted {provider}/{session_id}");
        Ok(())
    } else {
        anyhow::bail!("{provider}/{session_id} is not in the cloud catalog")
    }
}

fn sync_key(command: &SyncKeyCommand) -> Result<()> {
    match &command.action {
        SyncKeyAction::Export(args) => key_export(args),
        SyncKeyAction::Import(args) => key_import(args),
    }
}

fn key_path(override_path: Option<&PathBuf>) -> Result<PathBuf> {
    if let Some(path) = override_path {
        return Ok(path.clone());
    }
    cloud::load_settings()?
        .map(|settings| settings.key_file)
        .context("cloud sync is not initialized; pass --key-file")
}

fn key_export(args: &SyncKeyExportArgs) -> Result<()> {
    let source = key_path(args.key_file.as_ref())?;
    cloud::export_library_key(&source, &args.path)?;
    if args.json {
        print_json(&serde_json::json!({
            "source": source,
            "path": args.path,
        }))
    } else {
        println!("library key exported: {}", args.path.display());
        println!("store this file offline; it decrypts the entire cloud library");
        Ok(())
    }
}

fn sync_rekey(args: &SyncRekeyArgs) -> Result<()> {
    ensure!(
        args.yes,
        "rekey re-encrypts the entire remote library; pass --yes to confirm"
    );
    let mut settings = cloud::load_settings()?.context("cloud sync is not initialized")?;
    if let Some(path) = &args.key_file {
        settings.key_file = path.clone();
    }
    let backend = backend_for_settings(&settings)?;
    let old_key = cloud::load_library_key(&settings.key_file)?;
    let next_path = settings.key_file.with_extension("key.next");
    let backup_path = settings.key_file.with_extension("key.bak");
    ensure!(
        !next_path.exists(),
        "temporary key already exists: {}",
        next_path.display()
    );
    ensure!(
        !backup_path.exists(),
        "key backup already exists: {}",
        backup_path.display()
    );
    let new_key = cloud::create_library_key(&next_path)?;
    let outcome = match cloud::rekey(backend.as_ref(), &old_key, &new_key) {
        Ok(outcome) => outcome,
        Err(error) => {
            let _ = std::fs::remove_file(&next_path);
            return Err(error);
        }
    };
    let installed = std::fs::rename(&settings.key_file, &backup_path)
        .with_context(|| format!("failed to back up {}", settings.key_file.display()))
        .and_then(|()| {
            std::fs::rename(&next_path, &settings.key_file)
                .with_context(|| format!("failed to install {}", settings.key_file.display()))
        });
    if let Err(error) = installed {
        let _ = std::fs::rename(&backup_path, &settings.key_file);
        let _ = std::fs::remove_file(&next_path);
        cloud::restore_catalog(backend.as_ref(), outcome.previous_catalog.as_deref())?;
        return Err(error.context("rekey was rolled back; the old key still decrypts the catalog"));
    }
    let report = outcome.report;
    if args.json {
        print_json(&serde_json::json!({
            "key_file": settings.key_file,
            "backup": backup_path,
            "generation": report.generation,
            "sessions": report.sessions,
            "chunks_uploaded": report.chunks_uploaded,
            "bytes_uploaded": report.bytes_uploaded,
        }))
    } else {
        println!(
            "rekeyed {} sessions to generation {} ({} chunks, {} bytes)",
            report.sessions, report.generation, report.chunks_uploaded, report.bytes_uploaded
        );
        println!("new key: {}", settings.key_file.display());
        println!("old key backup: {}", backup_path.display());
        println!("run `sivtr sync gc` after verifying the new key works");
        Ok(())
    }
}

fn key_import(args: &SyncKeyImportArgs) -> Result<()> {
    let destination = key_path(args.key_file.as_ref())?;
    cloud::import_library_key(&args.path, &destination)?;
    if args.json {
        print_json(&serde_json::json!({
            "path": args.path,
            "key_file": destination,
        }))
    } else {
        println!("library key installed: {}", destination.display());
        Ok(())
    }
}

pub fn execute_share(command: &ShareCommand) -> Result<()> {
    match &command.action {
        ShareAction::Register(args) => share_register(args),
        ShareAction::Create(args) => share_create(args),
        ShareAction::Attach(args) => share_attach(args),
        ShareAction::Revoke(args) => share_revoke(args),
        ShareAction::List(args) => share_list(args),
        ShareAction::Device(command) => share_device(command),
        ShareAction::Audit(args) => share_audit(args),
        ShareAction::PruneExpired(args) => share_prune_expired(args),
    }
}

fn share_audit(args: &ShareAuditArgs) -> Result<()> {
    let events = cloud::audit::read(args.limit)?;
    if args.json {
        print_json(&serde_json::json!({ "events": events }))
    } else if events.is_empty() {
        println!("no audit events");
        Ok(())
    } else {
        for event in events {
            println!(
                "{}\t{}\t{}\t{}",
                event.at,
                event.kind,
                event.subject,
                event.detail.unwrap_or_default()
            );
        }
        Ok(())
    }
}

fn share_prune_expired(args: &SharePruneArgs) -> Result<()> {
    let backend = match cloud::load_settings()? {
        Some(settings) => Some(backend_for_settings(&settings)?),
        None => None,
    };
    let report = share::prune_expired(backend.as_deref())?;
    if args.json {
        print_json(&report)
    } else {
        println!(
            "pruned expired shares: {} hosted, {} device, {} errors",
            report.hosted,
            report.device,
            report.errors.len()
        );
        for error in report.errors {
            eprintln!("error: {error}");
        }
        Ok(())
    }
}

fn sync_init(args: &SyncInitArgs) -> Result<()> {
    let settings = settings_for_init(
        &args.remote,
        args.key_file.clone(),
        args.credential_profile.clone(),
        args.s3_region.clone(),
        args.s3_endpoint.clone(),
    )?;
    let backend = backend_for_settings(&settings)?;
    cloud::probe_backend(backend.as_ref()).context("cloud target validation failed")?;
    cloud::init_with_settings(&settings, backend.as_ref())?;
    if args.json {
        print_json(&settings)
    } else {
        println!("cloud sync initialized");
        println!("remote: {}", settings.remote);
        println!("key file: {}", settings.key_file.display());
        Ok(())
    }
}

fn absolute_cli_path(path: &PathBuf) -> Result<String> {
    let absolute = std::path::absolute(path)?;
    absolute
        .to_str()
        .map(str::to_string)
        .context("--key-file path is not valid UTF-8")
}

fn sync_now(args: &SyncRemoteArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let report = cloud::sync_now_with_settings(&settings, backend.as_ref(), args.prune)?;
    let value = serde_json::to_value(report)?;
    if args.json {
        print_json(&value)?;
        return Ok(());
    }
    let pushed = &value["pushed"];
    let pulled = &value["pulled"];
    println!(
        "sync generation {}: {} pushed, {} removed, {} added, {} unchanged",
        pushed["generation"].as_u64().unwrap_or(0),
        pushed["sessions_written"].as_u64().unwrap_or(0),
        pushed["sessions_removed"].as_u64().unwrap_or(0),
        pulled["sessions_added"].as_u64().unwrap_or(0),
        pulled["sessions_unchanged"].as_u64().unwrap_or(0)
    );
    if let Some(conflicts) = pulled["conflicts"].as_array() {
        for conflict in conflicts {
            if let Some(conflict) = conflict.as_str() {
                println!("conflict: {conflict}");
            }
        }
    }
    Ok(())
}

fn sync_status(args: &SyncRemoteArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let view = cloud::sync_status_with_settings(&settings, backend.as_ref())?;
    let value = serde_json::to_value(view)?;
    if args.json {
        print_json(&value)?;
        return Ok(());
    }
    println!(
        "remote generation: {}",
        value["generation"].as_u64().unwrap_or(0)
    );
    println!(
        "sessions: {} local, {} remote",
        value["local_sessions"].as_u64().unwrap_or(0),
        value["remote_sessions"].as_u64().unwrap_or(0)
    );
    println!(
        "storage: {} bytes referenced by the catalog, {} bytes logical, {} unique chunks",
        value["stored_bytes"].as_u64().unwrap_or(0),
        value["logical_bytes"].as_u64().unwrap_or(0),
        value["unique_chunks"].as_u64().unwrap_or(0)
    );
    for missing in value["missing"].as_array().into_iter().flatten() {
        if let Some(missing) = missing.as_str() {
            println!("missing: {missing}");
        }
    }
    for changed in value["changed"].as_array().into_iter().flatten() {
        if let Some(changed) = changed.as_str() {
            println!("changed: {changed}");
        }
    }
    let auto = &value["auto_sync"];
    if let Some(last) = auto["last_success"].as_str() {
        println!("auto sync: last success {last}");
    }
    if let Some(error) = auto["last_error"].as_str() {
        println!("auto sync: last error {error}");
    }
    if let Some(retry) = auto["next_retry"].as_str() {
        println!("auto sync: next retry {retry}");
    }
    Ok(())
}

fn sync_doctor(args: &SyncRemoteArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let probe = cloud::probe_backend(backend.as_ref()).context("cloud target validation failed")?;
    let status = cloud::sync_status_with_settings(&settings, backend.as_ref());
    let value = match &status {
        Ok(status) => serde_json::json!({ "probe": &probe, "status": status }),
        Err(error) => serde_json::json!({
            "probe": &probe,
            "status_error": format!("{error:#}"),
        }),
    };
    if args.json {
        print_json(&value)?;
        return Ok(());
    }
    println!(
        "backend: reachable (write={}, read={}, delete={})",
        probe.write_ok, probe.read_ok, probe.delete_ok
    );
    println!(
        "storage: {} objects, {} bytes",
        probe.objects, probe.stored_bytes
    );
    match status {
        Ok(status) => {
            println!(
                "catalog: generation {}, {} local sessions, {} remote sessions",
                status.status.generation,
                status.status.local_sessions,
                status.status.remote_sessions
            );
            if !status.status.missing.is_empty() {
                println!("missing: {}", status.status.missing.join(", "));
            }
            if !status.status.changed.is_empty() {
                println!("changed: {}", status.status.changed.join(", "));
            }
        }
        Err(error) => println!("catalog: unavailable ({error:#})"),
    }
    Ok(())
}

fn sync_gc(args: &SyncGcArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let settings = cloud::settings_with_overrides(remote.as_deref(), key_file.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let report =
        cloud::gc_with_settings(&settings, backend.as_ref(), args.grace_hours, args.dry_run)?;
    let value = serde_json::to_value(report)?;
    if args.json {
        print_json(&value)
    } else {
        println!(
            "generation {}: {} scanned, {} referenced, {} orphaned, {} retained",
            value["generation"].as_u64().unwrap_or(0),
            value["scanned"].as_u64().unwrap_or(0),
            value["referenced"].as_u64().unwrap_or(0),
            value["orphaned"].as_u64().unwrap_or(0),
            value["retained"].as_u64().unwrap_or(0)
        );
        if args.dry_run {
            println!(
                "eligible for deletion: {} objects, {} bytes",
                value["deleted"].as_u64().unwrap_or(0),
                value["bytes_deleted"].as_u64().unwrap_or(0)
            );
        } else {
            println!(
                "deleted: {} objects, {} bytes",
                value["deleted"].as_u64().unwrap_or(0),
                value["bytes_deleted"].as_u64().unwrap_or(0)
            );
        }
        Ok(())
    }
}

fn share_register(args: &ShareRegisterArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let settings = cloud::settings_for_share(remote.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    share::register_device_with_key(
        backend.as_ref(),
        &args.device,
        args.key_file.as_deref().map(Path::new),
    )?;
    if args.json {
        print_json(&serde_json::json!({ "device": args.device }))
    } else {
        println!("registered device: {}", args.device);
        Ok(())
    }
}

fn share_device(command: &ShareDeviceCommand) -> Result<()> {
    match &command.action {
        ShareDeviceAction::List(args) => device_list(args),
        ShareDeviceAction::Revoke(args) => device_revoke(args),
    }
}

fn device_list(args: &ShareDeviceListArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let settings = cloud::settings_for_share(remote.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let devices = share::list_devices(backend.as_ref())?;
    if args.json {
        print_json(&serde_json::json!({ "devices": devices }))
    } else if devices.is_empty() {
        println!("no registered devices");
        Ok(())
    } else {
        for device in devices {
            println!("{}\t{}", device.device, device.key_fingerprint);
        }
        Ok(())
    }
}

fn device_revoke(args: &ShareDeviceRevokeArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let settings = cloud::settings_for_share(remote.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    if !args.force {
        let live: Vec<String> = share::list_shares()?
            .into_iter()
            .filter(|record| record.recipient.as_deref() == Some(args.device.as_str()))
            .filter(|record| record.status() == "active")
            .map(|record| record.id)
            .collect();
        if !live.is_empty() {
            anyhow::bail!(
                "device `{}` has live capabilities: {}; revoke them first or pass --force",
                args.device,
                live.join(", ")
            );
        }
    }
    share::revoke_device(backend.as_ref(), &args.device)?;
    if args.json {
        print_json(&serde_json::json!({ "device": args.device, "revoked": true }))
    } else {
        println!("disabled device key: {}", args.device);
        Ok(())
    }
}

fn share_create(args: &ShareCreateArgs) -> Result<()> {
    let expires_at = args
        .expires
        .as_deref()
        .map(share::parse_share_expiry)
        .transpose()?;
    let anchors = resolve_share_anchors(&args.refs)?;
    if !anchors.is_empty() {
        if let Some(recipient) = &args.to {
            let sessions: std::collections::BTreeSet<String> = anchors
                .iter()
                .map(|anchor| format!("{}/{}", anchor.path.namespace(), anchor.session()))
                .collect();
            let scope = CapabilityScope::Selection(sessions.into_iter().collect());
            return device_share_create(args, recipient, scope, expires_at);
        }
        let conn = sivtr_core::archive::open()?;
        let share =
            share::create_hosted_share_with_anchors(&conn, &anchors, expires_at, args.id.clone())?;
        return print_hosted_share(args, &share);
    }
    let scope =
        CapabilityScope::parse(args.scope.as_deref().context("provide --scope or --refs")?)?;
    if let Some(recipient) = &args.to {
        return device_share_create(args, recipient, scope, expires_at);
    }
    let conn = sivtr_core::archive::open()?;
    let share = share::create_hosted_share_with_scope(&conn, &scope, expires_at, args.id.clone())?;
    print_hosted_share(args, &share)
}

fn resolve_share_anchors(refs: &[String]) -> Result<Vec<sivtr_core::record::WorkRef>> {
    let mut anchors = Vec::new();
    for reference in refs {
        if reference.starts_with('@') {
            let set = crate::app::workset::load_reference(reference)?;
            anchors.extend(set.anchors().iter().cloned());
        } else {
            anchors.push(
                reference
                    .parse()
                    .with_context(|| format!("invalid WorkRef `{reference}`"))?,
            );
        }
    }
    Ok(crate::app::workset::unique_anchors(anchors))
}

fn print_hosted_share(args: &ShareCreateArgs, share: &share::HostedShare) -> Result<()> {
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": share.id,
            "url": share.url,
            "mode": "hosted",
        }))
    } else {
        println!("capability created: {}", share.id);
        println!("url: {}", share.url);
        Ok(())
    }
}

fn device_share_create(
    args: &ShareCreateArgs,
    recipient: &str,
    scope: CapabilityScope,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<()> {
    let settings = cloud::settings_with_overrides(None, None)?;
    let backend = backend_for_settings(&settings)?;
    let id = share::create_device_share_with_settings(
        &settings,
        backend.as_ref(),
        recipient,
        scope,
        args.id.as_deref(),
        expires_at,
    )?;
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": id,
            "expires_at": expires_at.map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        }))?;
    } else {
        println!("capability created: {id}");
        println!("attach with: sivtr share attach {id}");
    }
    Ok(())
}

/// Create a hosted read-only web link for one archived session using the
/// configured TUI default lifetime.
pub(crate) fn share_session_to_web(session_id: &str) -> Result<(String, String, String)> {
    ensure!(!session_id.is_empty(), "session id is required");
    let (expires_at, label) = share_expiry()?;
    let conn = sivtr_core::archive::open()?;
    let share = share::create_hosted_share_with_scope(
        &conn,
        &CapabilityScope::Session(session_id.to_string()),
        Some(expires_at),
        None,
    )?;
    Ok((share.id, share.url, label))
}

/// Create a hosted read-only web link for an explicit record/part selection.
pub(crate) fn share_selection_to_web(
    anchors: &[sivtr_core::record::WorkRef],
) -> Result<(String, String, String)> {
    ensure!(!anchors.is_empty(), "share selection is empty");
    let (expires_at, label) = share_expiry()?;
    let conn = sivtr_core::archive::open()?;
    let share = share::create_hosted_share_with_anchors(&conn, anchors, Some(expires_at), None)?;
    Ok((share.id, share.url, label))
}

fn share_expiry() -> Result<(chrono::DateTime<chrono::Utc>, String)> {
    let config = sivtr_core::config::SivtrConfig::load()?;
    let label = config.share.expires;
    let expires_at = share::parse_share_expiry(&label)
        .with_context(|| format!("invalid share.expires `{label}` in config.toml"))?;
    Ok((expires_at, label))
}

fn share_attach(args: &ShareAttachArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let settings = cloud::settings_for_share(remote.as_deref())?;
    let backend = backend_for_settings(&settings)?;
    let report = share::attach_capability_with_settings(
        &settings,
        backend.as_ref(),
        &args.capability_id,
        args.key_file.as_deref().map(Path::new),
    )?;
    let value = serde_json::to_value(report)?;
    if args.json {
        print_json(&value)
    } else {
        println!(
            "attached {}: {} sessions added, {} unchanged",
            args.capability_id,
            value["sessions_added"].as_u64().unwrap_or(0),
            value["sessions_unchanged"].as_u64().unwrap_or(0)
        );
        if let Some(conflicts) = value["conflicts"].as_array() {
            for conflict in conflicts {
                if let Some(conflict) = conflict.as_str() {
                    println!("conflict: {conflict}");
                }
            }
        }
        Ok(())
    }
}

fn share_list(args: &ShareListArgs) -> Result<()> {
    let mut shares: Vec<share::ShareSummary> = share::list_shares()?
        .iter()
        .map(share::ShareRecord::summary)
        .collect();
    if crate::remote::ipc::running() {
        match crate::remote::ipc::call(crate::remote::protocol::LocalRequest::ShareList) {
            Ok(crate::remote::protocol::LocalResponse::Shares(peers)) => {
                shares.extend(peers.iter().map(|peer| peer.summary()));
            }
            Ok(response) => {
                eprintln!("warning: unexpected daemon share response: {response:?}");
            }
            Err(error) => {
                eprintln!("warning: could not read peer shares: {error:#}");
            }
        }
    }
    shares.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    if args.json {
        print_json(&serde_json::json!({
            "shares": shares,
            "recovery": share::recovery_records()?
                .into_iter()
                .map(|(path, record)| serde_json::json!({
                    "id": record.id,
                    "path": path.display().to_string(),
                    "service": record.service,
                }))
                .collect::<Vec<_>>(),
        }))?;
        return Ok(());
    }
    if shares.is_empty() {
        println!("no shares on this device");
    }
    for share in shares {
        let target = share
            .target
            .as_deref()
            .or(share.name.as_deref())
            .unwrap_or("-");
        let size = share
            .size_bytes
            .map(|bytes| format!("{} bytes", bytes))
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            share.id,
            share.transport.as_str(),
            share.scope.as_deref().unwrap_or("-"),
            target,
            share.status,
            share.expires_at.as_deref().unwrap_or("-"),
            size
        );
    }
    for (path, record) in share::recovery_records()? {
        println!(
            "{}\trecovery\t-\t{}\tunrecorded\t-\t{}",
            record.id,
            record.service.as_deref().unwrap_or("-"),
            path.display()
        );
    }
    Ok(())
}

fn share_revoke(args: &ShareRevokeArgs) -> Result<()> {
    if let Some(token) = args.token.as_deref() {
        let service = args.service.clone().unwrap_or_else(share::service_url);
        let report = share::revoke_hosted_with_token(&service, &args.capability_id, token)?;
        if args.json {
            print_json(&serde_json::json!({
                "capability_id": args.capability_id,
                "revoked": true,
                "mode": report.mode,
                "local_cleanup_error": report.local_cleanup_error,
            }))?;
        } else {
            println!("revoked capability: {}", args.capability_id);
            if let Some(error) = report.local_cleanup_error {
                eprintln!("warning: local share cleanup failed: {error}");
            }
        }
        return Ok(());
    }
    let backend = if args.capability_id.starts_with("cap-web-") {
        None
    } else {
        let settings = cloud::settings_with_overrides(args.remote.as_deref(), None)?;
        Some(backend_for_settings(&settings)?)
    };
    let report = share::revoke_share(&args.capability_id, backend.as_deref())?;
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": args.capability_id,
            "revoked": true,
            "mode": report.mode,
            "local_cleanup_error": report.local_cleanup_error,
        }))
    } else {
        println!("revoked capability: {}", args.capability_id);
        Ok(())
    }
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scopes() {
        assert_eq!(CapabilityScope::parse("all").unwrap(), CapabilityScope::All);
        assert_eq!(
            CapabilityScope::parse("session:abc").unwrap(),
            CapabilityScope::Session("abc".into())
        );
        assert!(CapabilityScope::parse("bad").is_err());
    }

    #[test]
    fn rejects_unknown_backend() {
        assert!(sivtr_cloud::backend_for_remote("gs://bucket", None, None, None).is_err());
    }
}
