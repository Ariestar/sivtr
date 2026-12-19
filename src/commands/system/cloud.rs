//! Cloud sync and capability sharing command handlers.

use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use sivtr_cloud::{
    normalize_remote, settings_for_init, web_credentials_delete, web_credentials_set,
    web_credentials_status, CloudRuntime, StoredCredentials,
};
use sivtr_core::cloud::{self, CapabilityScope};
use sivtr_core::share;

use crate::app::share::{Delivery, SelectionInput};

use crate::cli::{
    ShareAcceptArgs, ShareAction, ShareAttachArgs, ShareAuditArgs, ShareCommand, ShareCreateArgs,
    ShareDeviceAction, ShareDeviceCommand, ShareDeviceListArgs, ShareDeviceRevokeArgs,
    ShareListArgs, SharePruneArgs, ShareRefreshArgs, ShareRegisterArgs, ShareRevokeArgs,
    SyncAction, SyncCommand, SyncCredentialsAction, SyncCredentialsCommand,
    SyncCredentialsDeleteArgs, SyncCredentialsSetArgs, SyncCredentialsStatusArgs, SyncGcArgs,
    SyncInitArgs, SyncKeyAction, SyncKeyCommand, SyncKeyExportArgs, SyncKeyImportArgs,
    SyncPruneArgs, SyncRekeyArgs, SyncRemoteArgs, SyncRetentionArgs,
};

pub fn execute_sync(command: &SyncCommand) -> Result<()> {
    match &command.action {
        SyncAction::Init(args) => sync_init(args),
        SyncAction::Now(args) => sync_now(args),
        SyncAction::Status(args) => sync_status(args),
        SyncAction::Doctor(args) => sync_doctor(args),
        SyncAction::Retention(args) => sync_retention(args),
        SyncAction::Key(command) => sync_key(command),
        SyncAction::Rekey(args) => sync_rekey(args),
        SyncAction::Gc(args) => sync_gc(args),
        SyncAction::Prune(args) => sync_prune(args),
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

fn sync_retention(args: &SyncRetentionArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let report = cloud::offload_older_than_days(
        &runtime.settings,
        runtime.backend(),
        args.days,
        args.apply,
    )?;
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

fn sync_prune(args: &SyncPruneArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let mut request = serde_json::Map::new();
    request.insert("op".to_string(), serde_json::json!("drive_prune_versions"));
    request.insert("session".to_string(), serde_json::json!(args.session));
    request.insert("versions".to_string(), serde_json::json!(args.versions));
    request.insert(
        "grace_hours".to_string(),
        serde_json::json!(args.grace_hours),
    );
    request.insert("apply".to_string(), serde_json::json!(args.apply));
    request.insert(
        "reclaim_orphans".to_string(),
        serde_json::json!(!args.no_reclaim),
    );
    if let Some(preview) = &args.preview {
        request.insert("preview".to_string(), serde_json::json!(preview));
    }
    let value = runtime.drive(serde_json::Value::Object(request))?;
    if args.json {
        print_json(&value)?;
        return Ok(());
    }
    if args.apply {
        println!(
            "deleted {} version(s) ({} bytes), {} orphan object(s) ({} bytes); {} version(s) remain",
            value["deleted_versions"]
                .as_array()
                .map_or(0, Vec::len),
            value["deleted_version_bytes"].as_u64().unwrap_or(0),
            value["deleted_orphans"].as_array().map_or(0, Vec::len),
            value["deleted_orphan_bytes"].as_u64().unwrap_or(0),
            value["remaining_versions"].as_u64().unwrap_or(0)
        );
    } else {
        println!(
            "version cleanup preview: generation {}, {} to delete, {} protected, {} orphan object(s) ({} bytes)",
            value["generation"].as_u64().unwrap_or(0),
            value["delete"].as_array().map_or(0, Vec::len),
            value["protected"].as_array().map_or(0, Vec::len),
            value["orphans"].as_array().map_or(0, Vec::len),
            value["orphan_bytes"].as_u64().unwrap_or(0)
        );
        for protected in value["protected"].as_array().into_iter().flatten() {
            println!(
                "protected: {}/{} ({})",
                protected["content_hash"].as_str().unwrap_or_default(),
                protected["canonical_id"].as_str().unwrap_or_default(),
                protected["reasons"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        println!(
            "re-run with --apply --preview {} to delete exactly this set",
            value["preview"].as_str().unwrap_or_default()
        );
    }
    Ok(())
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
    let runtime = CloudRuntime::new(settings)?;
    let key_path = runtime.settings.key_file.clone();
    let next_path = key_path.with_extension("key.next");
    let backup_path = key_path.with_extension("key.bak");
    run_rekey_command(
        runtime.backend(),
        &key_path,
        &next_path,
        &backup_path,
        args.json,
    )
}

fn optional_library_key(path: &Path) -> Result<Option<[u8; 32]>> {
    if path.exists() {
        Ok(Some(cloud::load_library_key(path)?))
    } else {
        Ok(None)
    }
}

fn remove_key_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("failed to remove key file {}", path.display()))
        }
    }
}

fn report_from_verification(verification: &cloud::LibraryVerification) -> cloud::RekeyReport {
    cloud::RekeyReport {
        sessions: verification.sessions,
        chunks_uploaded: 0,
        chunks_reused: 0,
        bytes_uploaded: 0,
        generation: verification.generation,
        versions: verification.versions,
        replicas: verification.replicas,
        snapshots: verification.snapshots,
        org_documents: verification.org_documents,
    }
}

/// Extract the two distinct keys from the key files for pending recovery.
fn locate_recovery_keys(
    key_path: &Path,
    next_path: &Path,
    backup_path: &Path,
) -> Result<([u8; 32], [u8; 32])> {
    let key_at = optional_library_key(key_path)?;
    let next_at = optional_library_key(next_path)?;
    let backup_at = optional_library_key(backup_path)?;
    let pair = if let Some(next) = next_at {
        if let Some(current) = key_at {
            if current != next {
                Some((current, next))
            } else if let Some(backup) = backup_at {
                (backup != next).then_some((backup, next))
            } else {
                None
            }
        } else if let Some(backup) = backup_at {
            (backup != next).then_some((backup, next))
        } else {
            None
        }
    } else if let (Some(current), Some(backup)) = (key_at, backup_at) {
        (backup != current).then_some((backup, current))
    } else {
        None
    };
    pair.context(
        "pending rekey requires both old and new key files; keep the key backup and pending key file for recovery",
    )
}

fn install_new_key_files(
    key_path: &Path,
    next_path: &Path,
    backup_path: &Path,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
) -> Result<()> {
    if let Some(current) = optional_library_key(key_path)? {
        if current == *new_key {
            if optional_library_key(next_path)? == Some(*new_key) {
                remove_key_file(next_path)?;
            }
            return Ok(());
        }
        ensure!(
            current == *old_key,
            "current key file {} does not match the rekey key pair; preserving key files",
            key_path.display()
        );
        if let Some(backup) = optional_library_key(backup_path)? {
            ensure!(
                backup == *old_key,
                "key backup {} already contains a different key; preserving key files",
                backup_path.display()
            );
            remove_key_file(backup_path)?;
        }
        std::fs::rename(key_path, backup_path)
            .with_context(|| format!("failed to back up {}", key_path.display()))?;
    } else {
        match optional_library_key(backup_path)? {
            Some(backup) => ensure!(
                backup == *old_key,
                "key backup {} does not match the old library key; preserving key files",
                backup_path.display()
            ),
            None => anyhow::bail!(
                "current library key is missing and no old-key backup exists; preserving {}",
                next_path.display()
            ),
        }
    }
    let next_key = optional_library_key(next_path)?
        .with_context(|| format!("pending new key file is missing: {}", next_path.display()))?;
    ensure!(
        next_key == *new_key,
        "pending key file {} does not match the recovered new key",
        next_path.display()
    );
    std::fs::rename(next_path, key_path)
        .with_context(|| format!("failed to install {}", key_path.display()))?;
    ensure!(
        optional_library_key(key_path)? == Some(*new_key),
        "installed key {} did not load as the new library key",
        key_path.display()
    );
    Ok(())
}

fn restore_old_key_files(
    key_path: &Path,
    next_path: &Path,
    backup_path: &Path,
    old_key: &[u8; 32],
    new_key: &[u8; 32],
) -> Result<()> {
    match optional_library_key(key_path)? {
        Some(current) if current == *old_key => {
            if optional_library_key(next_path)? == Some(*new_key) {
                remove_key_file(next_path)?;
            }
            Ok(())
        }
        Some(current) if current == *new_key => {
            let backup = optional_library_key(backup_path)?
                .context("old key backup is missing; cannot restore the previous library key")?;
            ensure!(
                backup == *old_key,
                "key backup does not match the previous library key"
            );
            if let Some(next) = optional_library_key(next_path)? {
                ensure!(
                    next == *new_key,
                    "pending key file does not match the rekey key pair; preserving key files"
                );
                remove_key_file(next_path)?;
            }
            remove_key_file(key_path)?;
            std::fs::rename(backup_path, key_path)
                .with_context(|| format!("failed to restore {}", key_path.display()))?;
            ensure!(
                optional_library_key(key_path)? == Some(*old_key),
                "restored key {} did not load as the previous library key",
                key_path.display()
            );
            Ok(())
        }
        Some(_) => anyhow::bail!(
            "current key file does not match the rekey key pair; preserving key files"
        ),
        None => {
            let backup = optional_library_key(backup_path)?.context(
                "current and backup library key files are missing; cannot restore the previous key",
            )?;
            ensure!(
                backup == *old_key,
                "key backup does not match the previous library key"
            );
            if optional_library_key(next_path)? == Some(*new_key) {
                remove_key_file(next_path)?;
            }
            std::fs::rename(backup_path, key_path)
                .with_context(|| format!("failed to restore {}", key_path.display()))?;
            ensure!(
                optional_library_key(key_path)? == Some(*old_key),
                "restored key {} did not load as the previous library key",
                key_path.display()
            );
            Ok(())
        }
    }
}

fn ensure_current_key_file(key_path: &Path, backup_path: &Path, old_key: &[u8; 32]) -> Result<()> {
    match optional_library_key(key_path)? {
        Some(current) => ensure!(
            current == *old_key,
            "current key file does not match the pending rekey old key"
        ),
        None => {
            let backup = optional_library_key(backup_path)?
                .context("old library key file is missing; keep the key backup for recovery")?;
            ensure!(
                backup == *old_key,
                "key backup does not match the pending rekey old key"
            );
            std::fs::rename(backup_path, key_path)
                .with_context(|| format!("failed to restore {}", key_path.display()))?;
        }
    }
    Ok(())
}

fn run_rekey_command(
    backend: &dyn cloud::CloudBackend,
    key_path: &Path,
    next_path: &Path,
    backup_path: &Path,
    json: bool,
) -> Result<()> {
    let mut discarded_old_key = None;
    if cloud::pending_rekey(backend)? {
        let (old_key, new_key) = locate_recovery_keys(key_path, next_path, backup_path)?;
        match cloud::recover_rekey(backend, &old_key, &new_key)? {
            cloud::RekeyRecovery::Completed(outcome) => {
                install_new_key_files(key_path, next_path, backup_path, &old_key, &new_key)
                    .context(
                        "recovered rekey under the new key, but key file installation failed",
                    )?;
                return print_rekey_output(key_path, backup_path, &outcome.report, true, json);
            }
            cloud::RekeyRecovery::RolledBack => {
                restore_old_key_files(key_path, next_path, backup_path, &old_key, &new_key)
                    .context("recovered rekey rollback under the old key, but restoring the key files failed")?;
                return print_rekey_rollback(key_path, json);
            }
            cloud::RekeyRecovery::Discarded | cloud::RekeyRecovery::None => {
                ensure_current_key_file(key_path, backup_path, &old_key)?;
                discarded_old_key = Some(old_key);
            }
        }
    }

    // A crash can lose the key file between the two swap renames or before the
    // swap starts. Resolve the key files by verifying the full remote state,
    // never by catalog readability alone (a missing catalog reads as empty).
    if !key_path.exists() {
        let backup_at = optional_library_key(backup_path)?;
        let next_at = optional_library_key(next_path)?;
        match (backup_at, next_at) {
            (Some(old_key), Some(new_key)) if old_key != new_key => {
                match cloud::verify_library_consistent(backend, &new_key) {
                    Ok(verification) => {
                        install_new_key_files(
                            key_path,
                            next_path,
                            backup_path,
                            &old_key,
                            &new_key,
                        )
                        .context(
                            "interrupted rekey verified under the new key, but installing the key files failed",
                        )?;
                        let report = report_from_verification(&verification);
                        return print_rekey_output(key_path, backup_path, &report, true, json);
                    }
                    Err(new_error) => match cloud::verify_library_consistent(backend, &old_key) {
                        Ok(_) => {
                            std::fs::rename(backup_path, key_path).with_context(|| {
                                format!("failed to restore {}", key_path.display())
                            })?;
                        }
                        Err(old_error) => {
                            anyhow::bail!(
                                "interrupted rekey left the cloud library inconsistent; no key file \
                                 was changed. new-key verification failed: {new_error:#}; \
                                 current-key verification failed: {old_error:#}; keep {} and {} \
                                 or restore a verified remote backup before retrying",
                                backup_path.display(),
                                next_path.display()
                            );
                        }
                    },
                }
            }
            (Some(old_key), Some(new_key)) => {
                ensure!(
                    old_key == new_key,
                    "key files do not form a recoverable rekey key pair"
                );
                std::fs::rename(backup_path, key_path)
                    .with_context(|| format!("failed to restore {}", key_path.display()))?;
                if optional_library_key(next_path)? == Some(old_key) {
                    remove_key_file(next_path)?;
                }
            }
            (Some(old_key), None) => {
                let _ = old_key;
                std::fs::rename(backup_path, key_path)
                    .with_context(|| format!("failed to restore {}", key_path.display()))?;
            }
            (None, Some(_)) => anyhow::bail!(
                "current library key file is missing and no backup exists; preserving {}",
                next_path.display()
            ),
            (None, None) => anyhow::bail!(
                "current library key file is missing: {}",
                key_path.display()
            ),
        }
    }

    let current_key = cloud::load_library_key(key_path)?;
    if next_path.exists() {
        let next_key = cloud::load_library_key(next_path)?;
        if next_key != current_key {
            match cloud::verify_library_consistent(backend, &next_key) {
                Ok(verification) => {
                    install_new_key_files(key_path, next_path, backup_path, &current_key, &next_key)
                        .context(
                            "interrupted rekey verified under the new key, but installing the key files failed",
                        )?;
                    let report = report_from_verification(&verification);
                    return print_rekey_output(key_path, backup_path, &report, true, json);
                }
                Err(next_error) => match cloud::verify_library_consistent(backend, &current_key) {
                    Ok(_) => {}
                    Err(current_error) => {
                        anyhow::bail!(
                            "interrupted rekey left the cloud library inconsistent; refusing to \
                             install {}. new-key verification failed: {next_error:#}; \
                             current-key verification failed: {current_error:#}; keep {} and {} \
                             for recovery",
                            next_path.display(),
                            key_path.display(),
                            next_path.display()
                        );
                    }
                },
            }
        }
    }

    ensure!(
        !backup_path.exists(),
        "key backup already exists: {}",
        backup_path.display()
    );
    let old_key = cloud::load_library_key(key_path)?;
    if let Some(previous) = discarded_old_key {
        ensure!(
            previous == old_key,
            "pending rekey old key does not match the current key file"
        );
    }
    let new_key = if next_path.exists() {
        cloud::load_library_key(next_path)?
    } else {
        cloud::create_library_key(next_path)?
    };
    ensure!(
        old_key != new_key,
        "temporary key already exists and matches the current key: {}",
        next_path.display()
    );
    let outcome = cloud::rekey(backend, &old_key, &new_key)?;
    let report = outcome.report.clone();
    if let Err(verify_error) = cloud::verify_library_consistent(backend, &new_key) {
        return match cloud::rollback_rekey(
            backend,
            &old_key,
            &new_key,
            outcome.previous_catalog.as_deref(),
        ) {
            Ok(()) => {
                let _ = std::fs::remove_file(next_path);
                Err(verify_error.context(
                    "rekey verification failed; the remote library was rolled back to the old key",
                ))
            }
            Err(rollback) => Err(verify_error.context(format!(
                "rekey verification failed and remote rollback did not complete: {rollback:#}; \
                 keep {} and {}; rerun `sivtr sync rekey --yes` to recover",
                key_path.display(),
                next_path.display()
            ))),
        };
    }
    if let Err(error) = install_new_key_files(key_path, next_path, backup_path, &old_key, &new_key)
    {
        if !key_path.exists() {
            if let Ok(Some(backup)) = optional_library_key(backup_path) {
                if backup == old_key {
                    let _ = std::fs::rename(backup_path, key_path);
                }
            }
        }
        return match cloud::rollback_rekey(
            backend,
            &old_key,
            &new_key,
            outcome.previous_catalog.as_deref(),
        ) {
            Ok(()) => {
                let _ = std::fs::remove_file(next_path);
                Err(error.context(
                    "rekey key swap failed; remote was rolled back and the old key remains current",
                ))
            }
            Err(rollback) => Err(error.context(format!(
                "rekey key swap failed and remote rollback also failed: {rollback:#}; \
                 the pending key remains at {}; rerun `sivtr sync rekey --yes` with the old and \
                 new key files to recover",
                next_path.display()
            ))),
        };
    }
    print_rekey_output(key_path, backup_path, &report, outcome.recovered, json)
}

fn print_rekey_rollback(key_path: &Path, json: bool) -> Result<()> {
    if json {
        print_json(&serde_json::json!({
            "key_file": key_path,
            "rolled_back": true,
        }))
    } else {
        println!("completed an interrupted rekey rollback; the old key remains current");
        Ok(())
    }
}

fn print_rekey_output(
    key_path: &Path,
    backup_path: &Path,
    report: &cloud::RekeyReport,
    recovered: bool,
    json: bool,
) -> Result<()> {
    if json {
        print_json(&serde_json::json!({
            "key_file": key_path,
            "backup": backup_path,
            "generation": report.generation,
            "sessions": report.sessions,
            "chunks_uploaded": report.chunks_uploaded,
            "chunks_reused": report.chunks_reused,
            "bytes_uploaded": report.bytes_uploaded,
            "versions": report.versions,
            "replicas": report.replicas,
            "snapshots": report.snapshots,
            "org_documents": report.org_documents,
            "recovered": recovered,
        }))
    } else {
        if recovered {
            println!("completed an interrupted rekey");
        }
        println!(
            "rekeyed {} sessions to generation {} ({} chunks, {} bytes; {} versions, {} replicas, {} snapshots, {} organization documents)",
            report.sessions,
            report.generation,
            report.chunks_uploaded,
            report.bytes_uploaded,
            report.versions,
            report.replicas,
            report.snapshots,
            report.org_documents
        );
        println!("new key: {}", key_path.display());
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
        ShareAction::Accept(args) => share_accept(args),
        ShareAction::Revoke(args) => share_revoke(args),
        ShareAction::List(args) => share_list(args),
        ShareAction::Audit(args) => share_audit(args),
        ShareAction::Refresh(args) => share_refresh(args),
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

fn share_refresh(args: &ShareRefreshArgs) -> Result<()> {
    let remote = args.remote.as_deref().map(normalize_remote).transpose()?;
    let key_file = args.key_file.as_ref().map(absolute_cli_path).transpose()?;
    let value = match &args.capability_id {
        Some(id) => {
            let record = share::ShareStore::open()
                .get(id)?
                .with_context(|| format!("share `{id}` is not recorded on this device"))?;
            let runtime = match record.kind {
                share::ShareKind::Device => Some(
                    CloudRuntime::optional(remote.as_deref(), key_file.as_deref())?
                        .context("cloud sync is not initialized")?,
                ),
                share::ShareKind::Hosted => None,
            };
            let key = runtime
                .as_ref()
                .map(CloudRuntime::library_key)
                .transpose()?;
            let report = share::refresh_share(
                &record,
                runtime.as_ref().map(CloudRuntime::backend),
                key.as_ref(),
            )?;
            serde_json::to_value(report)?
        }
        None => {
            let records = share::ShareStore::open().list()?;
            let needs_backend = records.iter().any(|record| {
                record.kind == share::ShareKind::Device
                    && record.refreshable()
                    && record.status() == "active"
            });
            let mut errors = Vec::new();
            let runtime = if needs_backend {
                match CloudRuntime::optional(remote.as_deref(), key_file.as_deref()) {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        errors.push(format!("cloud backend unavailable: {error:#}"));
                        None
                    }
                }
            } else {
                None
            };
            let key = runtime
                .as_ref()
                .and_then(|runtime| runtime.library_key().ok());
            let mut report = share::refresh_live_shares(
                runtime.as_ref().map(CloudRuntime::backend),
                key.as_ref(),
            )?;
            if !errors.is_empty() {
                errors.append(&mut report.errors);
                report.errors = errors;
            }
            serde_json::to_value(report)?
        }
    };
    if args.json {
        print_json(&value)
    } else if args.capability_id.is_some() {
        let changed = value["changed"].as_bool().unwrap_or(false);
        println!(
            "{} {}: revision {}{}",
            if changed { "refreshed" } else { "unchanged" },
            value["id"].as_str().unwrap_or_default(),
            value["revision"].as_u64().unwrap_or(0),
            value["bytes"]
                .as_u64()
                .map(|bytes| format!(", {bytes} bytes"))
                .unwrap_or_default()
        );
        Ok(())
    } else {
        println!(
            "live shares: {} refreshed, {} unchanged, {} skipped",
            value["refreshed"].as_u64().unwrap_or(0),
            value["unchanged"].as_u64().unwrap_or(0),
            value["skipped"].as_u64().unwrap_or(0)
        );
        if let Some(errors) = value["errors"].as_array() {
            for error in errors {
                if let Some(error) = error.as_str() {
                    eprintln!("error: {error}");
                }
            }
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
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let report = runtime.sync_now(args.prune)?;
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
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let view = runtime.sync_status()?;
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
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let probe =
        cloud::probe_backend(runtime.backend()).context("cloud target validation failed")?;
    let status = runtime.sync_status();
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
    let runtime = CloudRuntime::with_overrides(remote.as_deref(), key_file.as_deref())?;
    let report = runtime.gc(args.grace_hours, args.dry_run)?;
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
    if args.to.as_deref() == Some("peer") {
        return crate::commands::remote::share::invite_peer(
            args.expires.as_deref().unwrap_or("1d"),
            args.share_name.clone(),
            &args.refs,
        );
    }
    let recipient = match args.to.as_deref() {
        None | Some("link") => None,
        Some(value) => Some(
            value
                .strip_prefix("device:")
                .filter(|name| !name.is_empty())
                .with_context(|| format!("--to `{value}` must be link, peer, or device:<name>"))?,
        ),
    };
    let expires_at = args
        .expires
        .as_deref()
        .map(share::parse_share_expiry)
        .transpose()?;
    let selection = if args.refs.is_empty() {
        SelectionInput::Scope(CapabilityScope::parse(
            args.scope.as_deref().context("provide --scope or --refs")?,
        )?)
    } else {
        SelectionInput::Anchors(resolve_share_anchors(&args.refs)?)
    };
    let delivery = match recipient {
        Some(recipient) => Delivery::Device(recipient.to_string()),
        None => Delivery::Hosted,
    };
    match crate::app::share::create(
        selection,
        delivery,
        !args.no_attachments,
        expires_at,
        args.id.clone(),
    )? {
        crate::app::share::Created::Hosted(share) => print_hosted_share(args, &share),
        crate::app::share::Created::Device(id) => print_device_share(args, &id, expires_at),
    }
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

fn print_device_share(
    args: &ShareCreateArgs,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<()> {
    if args.json {
        print_json(&serde_json::json!({
            "capability_id": id,
            "expires_at": expires_at.map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        }))
    } else {
        println!("capability created: {id}");
        println!("attach with: sivtr share attach {id}");
        Ok(())
    }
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

/// Create a hosted read-only web link for one archived session using the
/// configured TUI default lifetime.
pub(crate) fn share_session_to_web_with(
    session_id: &str,
    include_attachments: bool,
) -> Result<(String, String, String)> {
    ensure!(!session_id.is_empty(), "session id is required");
    let (expires_at, label) = share_expiry()?;
    let created = crate::app::share::create(
        SelectionInput::Scope(CapabilityScope::Session(session_id.to_string())),
        Delivery::Hosted,
        include_attachments,
        Some(expires_at),
        None,
    )?;
    let crate::app::share::Created::Hosted(share) = created else {
        anyhow::bail!("hosted share returned a device capability");
    };
    Ok((share.id, share.url, label))
}

/// Create a hosted read-only web link for an explicit record/part selection.
pub(crate) fn share_selection_to_web_with(
    anchors: &[sivtr_core::record::WorkRef],
    include_attachments: bool,
) -> Result<(String, String, String)> {
    ensure!(!anchors.is_empty(), "share selection is empty");
    let (expires_at, label) = share_expiry()?;
    let created = crate::app::share::create(
        SelectionInput::Anchors(anchors.to_vec()),
        Delivery::Hosted,
        include_attachments,
        Some(expires_at),
        None,
    )?;
    let crate::app::share::Created::Hosted(share) = created else {
        anyhow::bail!("hosted share returned a device capability");
    };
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
    let runtime = CloudRuntime::for_share(remote.as_deref())?;
    let report =
        runtime.attach_capability(&args.capability_id, args.key_file.as_deref().map(Path::new))?;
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

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use sivtr_core::cloud::CloudBackend;
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};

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

    fn cli_record(session_id: &str, text: &str) -> sivtr_core::record::WorkRecord {
        use sivtr_core::record::{
            MessageRole, WorkContent, WorkPart, WorkPartBody, WorkRecord, WorkSessionRef, WorkTime,
            RECORD_SCHEMA_VERSION,
        };
        WorkRecord {
            schema_version: RECORD_SCHEMA_VERSION,
            work_ref: sivtr_core::record::WorkRef::terminal(session_id, 1),
            session: WorkSessionRef {
                canonical_id: Some(session_id.to_string()),
                path: None,
                provider: None,
            },
            cwd: None,
            time: WorkTime::default(),
            status: None,
            title: session_id.to_string(),
            parts: vec![WorkPart {
                seq: 1,
                occurred_at: None,
                body: WorkPartBody::Message {
                    role: MessageRole::Assistant,
                    label: None,
                    content: WorkContent::Text {
                        content: text.to_string(),
                        ansi: None,
                    },
                },
            }],
        }
    }

    fn configure_cli_cloud(
        home: &Path,
        remote: &Path,
        old_key: &[u8; 32],
    ) -> (
        PathBuf,
        PathBuf,
        PathBuf,
        sivtr_core::cloud::LocalDirBackend,
    ) {
        let key_path = home.join("cloud.key");
        let next_path = key_path.with_extension("key.next");
        let backup_path = key_path.with_extension("key.bak");
        std::fs::write(&key_path, old_key).expect("write initial key");
        let remote_url = format!("file://{}", remote.display().to_string().replace('\\', "/"));
        cloud::save_settings(&sivtr_core::cloud::CloudSettings {
            remote: remote_url,
            key_file: key_path.clone(),
            credential_profile: None,
            s3_region: None,
            s3_endpoint: None,
            include_attachments: true,
        })
        .expect("save cloud settings");
        (
            key_path,
            next_path,
            backup_path,
            sivtr_core::cloud::LocalDirBackend::new(remote.to_path_buf()),
        )
    }

    fn seed_cli_library(
        backend: &sivtr_core::cloud::LocalDirBackend,
        key: &[u8; 32],
    ) -> (String, String) {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        sivtr_core::archive::schema::init_schema(&conn).expect("archive schema");
        let records = vec![cli_record("cli-rekey", "cli rekey payload")];
        sivtr_core::archive::store::upsert_session(
            &conn,
            &sivtr_core::archive::store::SessionUpsert {
                provider: "terminal",
                session_id: "cli-rekey",
                source_path: Path::new("memory://cli-rekey"),
                cwd: None,
                workspace_key: "",
                title: Some("cli-rekey"),
                stamp: (0, 0, 1),
                fingerprint: 1,
                records: &records,
                usage_events: &[],
            },
        )
        .expect("seed archive session");
        sivtr_core::cloud::sync_push_excluding_with(
            &conn,
            backend,
            key,
            "cli-device",
            &BTreeSet::new(),
            true,
        )
        .expect("initial push");
        let catalog = sivtr_core::cloud::read_catalog(backend, key).expect("catalog");
        let entry = catalog
            .sessions
            .iter()
            .find(|entry| entry.provider == "terminal" && entry.session_id == "cli-rekey")
            .expect("catalog entry")
            .clone();
        let canonical_id =
            sivtr_core::record::global_session_id_for(&entry.provider, &entry.session_id);
        sivtr_core::cloud::publish_version(
            backend,
            key,
            "cli-device",
            &canonical_id,
            catalog.generation,
            &entry,
        )
        .expect("publish version");
        (canonical_id, entry.content_hash)
    }

    fn rekey_args(key_path: &Path) -> SyncRekeyArgs {
        SyncRekeyArgs {
            key_file: Some(key_path.to_path_buf()),
            yes: true,
            json: false,
        }
    }

    #[test]
    fn cli_rekey_install_refuses_missing_catalog_and_mixed_objects() {
        let _env = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let home = tempfile::tempdir().expect("home");
        std::env::set_var("SIVTR_HOME", home.path());
        let remote = tempfile::tempdir().expect("remote");
        let old_key = [71_u8; 32];
        let new_key = [72_u8; 32];
        let (key_path, next_path, backup_path, backend) =
            configure_cli_cloud(home.path(), remote.path(), &old_key);
        let (canonical_id, content_hash) = seed_cli_library(&backend, &old_key);
        let version_key = format!(
            "{}{}/{}.enc",
            sivtr_core::cloud::VERSION_PREFIX,
            canonical_id,
            content_hash
        );
        let old_version = backend
            .get(&version_key)
            .expect("read old version")
            .expect("old version exists");

        sivtr_core::cloud::rekey(&backend, &old_key, &new_key).expect("rekey remote");
        backend
            .put(&version_key, &old_version)
            .expect("mix one old-key version into the new-key library");
        std::fs::write(&next_path, new_key).expect("write pending new key");
        let args = rekey_args(&key_path);

        let error = sync_rekey(&args).expect_err("mixed library must not install key.next");
        assert!(format!("{error:#}").contains("inconsistent"), "{error:#}");
        assert_eq!(std::fs::read(&key_path).expect("key read"), old_key);
        assert_eq!(std::fs::read(&next_path).expect("next read"), new_key);
        assert!(!backup_path.exists(), "refusal must not create a backup");

        // Crash between the two key-swap renames with a missing catalog must
        // not be mistaken for an empty readable library.
        std::fs::remove_file(&key_path).expect("remove current key");
        std::fs::write(&backup_path, old_key).expect("write old key backup");
        backend.delete("catalog.json.enc").expect("delete catalog");
        let error = sync_rekey(&args).expect_err("missing catalog must not install key.next");
        assert!(format!("{error:#}").contains("inconsistent"), "{error:#}");
        assert!(
            !key_path.exists(),
            "missing catalog must not install the pending key"
        );
        assert_eq!(std::fs::read(&backup_path).expect("backup read"), old_key);
        assert_eq!(std::fs::read(&next_path).expect("next read"), new_key);
    }

    struct CatalogFailBackend {
        inner: sivtr_core::cloud::LocalDirBackend,
        fail_catalog: AtomicBool,
    }

    impl CatalogFailBackend {
        fn new(inner: sivtr_core::cloud::LocalDirBackend) -> Self {
            Self {
                inner,
                fail_catalog: AtomicBool::new(true),
            }
        }
    }

    impl sivtr_core::cloud::CloudBackend for CatalogFailBackend {
        fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
            if key == "catalog.json.enc" && self.fail_catalog.swap(false, Ordering::SeqCst) {
                anyhow::bail!("injected rollback catalog failure");
            }
            self.inner.put(key, bytes)
        }

        fn put_if_absent(&self, key: &str, bytes: &[u8]) -> Result<bool> {
            self.inner.put_if_absent(key, bytes)
        }

        fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
            self.inner.get(key)
        }

        fn delete(&self, key: &str) -> Result<()> {
            self.inner.delete(key)
        }

        fn list(&self, prefix: &str) -> Result<Vec<sivtr_core::cloud::CloudObject>> {
            self.inner.list(prefix)
        }
    }

    #[test]
    fn cli_rekey_finishes_verified_interrupted_key_swap() {
        let _env = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let home = tempfile::tempdir().expect("home");
        std::env::set_var("SIVTR_HOME", home.path());
        let remote = tempfile::tempdir().expect("remote");
        let old_key = [75_u8; 32];
        let new_key = [76_u8; 32];
        let (key_path, next_path, backup_path, backend) =
            configure_cli_cloud(home.path(), remote.path(), &old_key);
        let (canonical_id, content_hash) = seed_cli_library(&backend, &old_key);
        sivtr_core::cloud::rekey(&backend, &old_key, &new_key).expect("rekey remote");
        std::fs::remove_file(&key_path).expect("simulate crash after backing up key");
        std::fs::write(&backup_path, old_key).expect("write old key backup");
        std::fs::write(&next_path, new_key).expect("write pending new key");
        let args = rekey_args(&key_path);
        sync_rekey(&args).expect("finish verified interrupted key swap");
        assert_eq!(std::fs::read(&key_path).expect("key read"), new_key);
        assert_eq!(std::fs::read(&backup_path).expect("backup read"), old_key);
        assert!(!next_path.exists());
        sivtr_core::cloud::verify_remote(&backend, &new_key).expect("new key verifies");
        sivtr_core::cloud::load_version(&backend, &new_key, &canonical_id, &content_hash)
            .expect("new version readable");
        assert!(
            sivtr_core::cloud::load_version(&backend, &old_key, &canonical_id, &content_hash)
                .is_err()
        );
    }

    #[test]
    fn cli_rekey_retry_completes_journaled_rollback_after_catalog_failure() {
        let _env = crate::test_fixtures::EnvGuard::capture(&["SIVTR_HOME"]);
        let home = tempfile::tempdir().expect("home");
        std::env::set_var("SIVTR_HOME", home.path());
        let remote = tempfile::tempdir().expect("remote");
        let old_key = [73_u8; 32];
        let new_key = [74_u8; 32];
        let (key_path, next_path, _backup_path, backend) =
            configure_cli_cloud(home.path(), remote.path(), &old_key);
        let (canonical_id, content_hash) = seed_cli_library(&backend, &old_key);
        let outcome = sivtr_core::cloud::rekey(&backend, &old_key, &new_key).expect("rekey");
        let previous = outcome.previous_catalog.expect("previous catalog");
        let fault = CatalogFailBackend::new(backend.clone());
        let rollback = sivtr_core::cloud::rollback_rekey(
            &fault,
            &old_key,
            &new_key,
            Some(previous.as_slice()),
        );
        assert!(
            rollback.is_err(),
            "injected catalog failure must fail rollback"
        );
        assert!(
            sivtr_core::cloud::pending_rekey(&backend).expect("pending check"),
            "failed rollback must retain its journal"
        );
        std::fs::write(&next_path, new_key).expect("write pending new key");
        let args = rekey_args(&key_path);
        sync_rekey(&args).expect("retry completes the journaled rollback");
        assert_eq!(
            std::fs::read(&key_path).expect("key read"),
            old_key,
            "retry must keep the old key, not install the new key"
        );
        assert!(
            !next_path.exists(),
            "pending new key removed after rollback"
        );
        assert!(!sivtr_core::cloud::pending_rekey(&backend).expect("pending after"));
        assert!(sivtr_core::cloud::read_catalog(&backend, &old_key).is_ok());
        assert!(sivtr_core::cloud::read_catalog(&backend, &new_key).is_err());
        sivtr_core::cloud::verify_remote(&backend, &old_key).expect("old key verifies");
        sivtr_core::cloud::load_version(&backend, &old_key, &canonical_id, &content_hash)
            .expect("old version readable");
        assert!(
            sivtr_core::cloud::load_version(&backend, &new_key, &canonical_id, &content_hash)
                .is_err()
        );

        // A fresh rotation after the recovered rollback must produce a fully
        // readable new-key library.
        sync_rekey(&args).expect("fresh rekey after recovered rollback");
        let rotated_key = sivtr_core::cloud::load_library_key(&key_path).expect("load rotated key");
        assert_ne!(rotated_key, old_key);
        assert!(sivtr_core::cloud::read_catalog(&backend, &rotated_key).is_ok());
        assert!(sivtr_core::cloud::read_catalog(&backend, &old_key).is_err());
        sivtr_core::cloud::verify_remote(&backend, &rotated_key)
            .expect("fresh rotated key verifies");
        sivtr_core::cloud::load_version(&backend, &rotated_key, &canonical_id, &content_hash)
            .expect("fresh rotated version readable");
    }
}
