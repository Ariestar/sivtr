//! Cloud configuration and capability share command handlers.

use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sivtr_cloud::{
    credentials_delete as keychain_delete, credentials_set as keychain_set,
    credentials_status as keychain_status, normalize_remote, settings_for_init, CloudRuntime,
    StoredCredentials,
};
use sivtr_core::cloud;
use sivtr_core::share;
use sivtr_core::thread::sync::{self as thread_sync, ThreadSyncEnv};

use crate::cli::{
    ShareAcceptArgs, ShareAction, ShareAttachArgs, ShareAuditArgs, ShareCommand, ShareCreateArgs,
    ShareDeviceAction, ShareDeviceCommand, ShareDeviceListArgs, ShareDeviceRevokeArgs,
    ShareListArgs, SharePruneArgs, ShareRegisterArgs, ShareRevokeArgs, SyncAction, SyncCommand,
    SyncCredentialsAction, SyncCredentialsCommand, SyncCredentialsDeleteArgs,
    SyncCredentialsSetArgs, SyncCredentialsStatusArgs, SyncInitArgs, SyncKeyAction, SyncKeyCommand,
    SyncKeyExportArgs, SyncKeyImportArgs, SyncRemoteArgs,
};

pub fn execute_sync(command: &SyncCommand) -> Result<()> {
    match &command.action {
        SyncAction::Init(args) => sync_init(args),
        SyncAction::Status(args) => sync_status(args),
        SyncAction::Doctor(args) => sync_doctor(args),
        SyncAction::Key(command) => sync_key(command),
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
    keychain_set(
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
    let configured = keychain_status(&args.profile)?;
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
    keychain_delete(&args.profile)?;
    if args.json {
        print_json(&serde_json::json!({ "profile": args.profile, "configured": false }))?;
    } else {
        println!("credentials deleted from OS keychain: {}", args.profile);
    }
    Ok(())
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
        ShareAction::Accept(args) => share_accept(args),
        ShareAction::Revoke(args) => share_revoke(args),
        ShareAction::List(args) => share_list(args),
        ShareAction::Audit(args) => share_audit(args),
        ShareAction::Device(command) => share_device(command),
        ShareAction::Grants => crate::commands::remote::share::grants_peer(),
        ShareAction::PruneExpired(args) => share_prune_expired(args),
    }
}

fn share_prune_expired(args: &SharePruneArgs) -> Result<()> {
    let runtime = CloudRuntime::optional(None, None)?;
    let report = share::prune_expired(runtime.as_ref().map(CloudRuntime::backend))?;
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

fn share_audit(args: &ShareAuditArgs) -> Result<()> {
    let report = share::audit_share(&args.capability_id)?;
    if args.json {
        return print_json(&report);
    }
    println!(
        "share: {}\t{}\t{}\t{}",
        report.id,
        report.transport,
        if report.fixed_snapshot {
            "fixed snapshot"
        } else {
            "live"
        },
        report.status
    );
    if let Some(expires) = report.expires_at.as_deref() {
        println!("expires: {expires}");
    }
    println!("local control records (this device, not receiver access):");
    if report.local_events.is_empty() {
        println!("  none");
    } else {
        for event in &report.local_events {
            println!(
                "  {}\t{}\t{}\t{}\t{}",
                event.at,
                event.origin,
                event.kind,
                event.subject,
                event.detail.as_deref().unwrap_or_default()
            );
        }
    }
    println!("server receive access (observed by {}):", report.service);
    if report.server_access.events.is_empty() {
        println!("  none");
    } else {
        for event in &report.server_access.events {
            println!(
                "  {}\t{}\t{}",
                event.at, report.server_access.origin, event.event
            );
        }
        if report.server_access.truncated {
            println!("  (newer events truncated by the share service)");
        }
    }
    Ok(())
}

fn share_register(args: &ShareRegisterArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let runtime = CloudRuntime::for_share(remote.as_deref())?;
    share::register_device_with_key(
        runtime.backend(),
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
    let runtime = CloudRuntime::for_share(remote.as_deref())?;
    let devices = share::list_devices(runtime.backend())?;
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
    let runtime = CloudRuntime::for_share(remote.as_deref())?;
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
    share::revoke_device(runtime.backend(), &args.device)?;
    if args.json {
        print_json(&serde_json::json!({ "device": args.device, "revoked": true }))
    } else {
        println!("disabled device key: {}", args.device);
        Ok(())
    }
}

fn share_create(args: &ShareCreateArgs) -> Result<()> {
    ensure!(
        args.to == "peer",
        "--to `{}` is not supported; use `sivtr thread share` for Version snapshots or `--to peer` for workspace shares",
        args.to
    );
    crate::commands::remote::share::invite_peer(
        args.expires.as_deref().unwrap_or("1d"),
        args.share_name.clone(),
        &args.refs,
    )
}

fn share_attach(args: &ShareAttachArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let runtime = CloudRuntime::for_share(remote.as_deref())?;
    let path = share::recipient_key_path(args.key_file.as_deref().map(Path::new));
    ensure!(
        path.exists(),
        "recipient key is missing; run `sivtr share register` first"
    );
    let secret = cloud::load_recipient_key(&path)?;
    let conn = sivtr_core::archive::open()?;
    let report = share::attach_capability(
        &conn,
        runtime.backend(),
        &runtime.settings.remote,
        &args.capability_id,
        &secret,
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

fn share_accept(args: &ShareAcceptArgs) -> Result<()> {
    let target = args.target.trim();
    ensure!(!target.is_empty(), "share target is empty");
    if target.starts_with("cap-web-") || target.contains("/s/cap-web-") {
        if args.json {
            print_json(&serde_json::json!({
                "kind": "hosted",
                "url": target,
                "accepted": false,
            }))
        } else {
            println!("hosted link: {target}");
            println!("open it in a browser; hosted links are not imported into the archive");
            Ok(())
        }
    } else if args.alias.is_some() || crate::remote::protocol::InviteTicket::parse(target).is_ok() {
        let alias = args
            .alias
            .as_deref()
            .context("peer invites require --as <alias>")?;
        let mount = crate::commands::remote::mounts::accept_invite(alias, target)?;
        if args.json {
            print_json(&serde_json::json!({
                "kind": "peer",
                "alias": mount.alias,
                "peer": mount.peer_name,
                "share": mount.share_name,
                "accepted": true,
            }))
        } else {
            println!("accepted peer share as `{}`", mount.alias);
            println!("peer: {} / share: {}", mount.peer_name, mount.share_name);
            println!("try: sivtr s '{}:agent' --latest 5 --refs", mount.alias);
            Ok(())
        }
    } else {
        let attach = ShareAttachArgs {
            capability_id: target.to_string(),
            remote: args.remote.clone(),
            key_file: args.key_file.clone(),
            json: args.json,
        };
        share_attach(&attach)
    }
}

fn share_list(args: &ShareListArgs) -> Result<()> {
    let mut shares: Vec<share::ShareSummary> = share::list_shares()?
        .iter()
        .map(share::ShareRecord::summary)
        .collect();
    let mut incoming = share::attached::summaries()?;
    shares.append(&mut incoming);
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
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            share.id,
            share.direction.as_str(),
            share.transport.as_str(),
            share.scope.as_deref().unwrap_or("-"),
            target,
            share.status,
            share.expires_at.as_deref().unwrap_or("-"),
            size,
            if share.fixed_snapshot {
                "fixed"
            } else {
                "live"
            }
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
    if let Some(peer) = args.peer.as_deref() {
        ensure!(
            args.capability_id.is_none(),
            "provide either a capability id or --peer, not both"
        );
        return crate::commands::remote::share::revoke_peer(peer);
    }
    let capability_id = args
        .capability_id
        .as_deref()
        .context("provide a capability id or --peer")?;
    if crate::remote::state::StateStore::open_default()
        .is_ok_and(|store| store.share(capability_id).is_ok())
    {
        anyhow::bail!(
            "`{capability_id}` is a peer workspace share; use `sivtr share grants` / `sivtr share revoke --peer`"
        );
    }
    if let Some(token) = args.token.as_deref() {
        let service = args.service.clone().unwrap_or_else(share::service_url);
        let report = share::revoke_hosted_with_token(&service, capability_id, token)?;
        if args.json {
            print_json(&serde_json::json!({
                "capability_id": capability_id,
                "revoked": true,
                "mode": report.mode,
                "local_cleanup_error": report.local_cleanup_error,
            }))?;
        } else {
            println!("revoked capability: {capability_id}");
            if let Some(error) = report.local_cleanup_error {
                eprintln!("warning: local share cleanup failed: {error}");
            }
        }
        return Ok(());
    }
    let runtime =
        if capability_id.starts_with("cap-web-") || share::attached::is_attached(capability_id) {
            None
        } else {
            Some(CloudRuntime::with_overrides(args.remote.as_deref(), None)?)
        };
    let report = share::revoke_share(capability_id, runtime.as_ref().map(CloudRuntime::backend))?;
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": capability_id,
            "revoked": true,
            "mode": report.mode,
            "local_cleanup_error": report.local_cleanup_error,
        }))
    } else {
        println!("revoked capability: {capability_id}");
        Ok(())
    }
}

/// Query the Thread sync catalog against the configured backend.
pub(crate) fn thread_status(runtime: &CloudRuntime) -> Result<Value> {
    let key = runtime.library_key()?;
    let conn = sivtr_core::archive::open()?;
    let env = ThreadSyncEnv {
        backend: runtime.backend(),
        key,
        device_id: sivtr_core::cloud::device_id()?,
        remote: runtime.settings.remote.clone(),
    };
    let mut status = thread_sync::execute_with_env(&conn, &env, "status")?;
    status["device_id"] = json!(sivtr_core::cloud::device_id()?);
    status["auto_sync"] = serde_json::to_value(cloud::auto_sync_status(&conn)?)?;
    Ok(status)
}

fn sync_init(args: &SyncInitArgs) -> Result<()> {
    let settings = settings_for_init(
        &args.remote,
        args.key_file.clone(),
        args.credential_profile.clone(),
        args.s3_region.clone(),
        args.s3_endpoint.clone(),
        !args.no_attachments,
    )?;
    let runtime = CloudRuntime::new(settings)?;
    cloud::probe_backend(runtime.backend()).context("cloud target validation failed")?;
    runtime.init()?;
    if args.json {
        print_json(&runtime.settings)
    } else {
        println!("cloud sync initialized");
        println!("remote: {}", runtime.settings.remote);
        println!("key file: {}", runtime.settings.key_file.display());
        Ok(())
    }
}

fn sync_status(args: &SyncRemoteArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let value = thread_status(&runtime)?;
    if args.json {
        return print_json(&value);
    }
    println!("remote: {}", value["remote"].as_str().unwrap_or("-"));
    println!(
        "remote generation: {}",
        value["generation"].as_u64().unwrap_or(0)
    );
    println!("threads: {}", value["threads"].as_u64().unwrap_or(0));
    println!("tombstones: {}", value["tombstones"].as_u64().unwrap_or(0));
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
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let probe =
        cloud::probe_backend(runtime.backend()).context("cloud target validation failed")?;
    let status = thread_status(&runtime);
    let value = match &status {
        Ok(status) => json!({ "probe": &probe, "status": status }),
        Err(error) => json!({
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
                "thread catalog: generation {}, {} threads, {} tombstones",
                status["generation"].as_u64().unwrap_or(0),
                status["threads"].as_u64().unwrap_or(0),
                status["tombstones"].as_u64().unwrap_or(0)
            );
        }
        Err(error) => println!("catalog: unavailable ({error:#})"),
    }
    Ok(())
}

fn absolute_cli_path(path: &PathBuf) -> Result<String> {
    let absolute = std::path::absolute(path)?;
    absolute
        .to_str()
        .map(str::to_string)
        .context("--key-file path is not valid UTF-8")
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
        assert_eq!(
            cloud::CapabilityScope::parse("all").unwrap(),
            cloud::CapabilityScope::All
        );
        assert_eq!(
            cloud::CapabilityScope::parse("session:abc").unwrap(),
            cloud::CapabilityScope::Session("abc".into())
        );
        assert!(cloud::CapabilityScope::parse("bad").is_err());
    }

    #[test]
    fn rejects_unknown_backend() {
        assert!(sivtr_cloud::backend_for_remote("gs://bucket", None, None, None).is_err());
    }
}
