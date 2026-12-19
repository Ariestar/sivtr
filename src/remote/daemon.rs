use std::fs::OpenOptions;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use base64::Engine;
use chrono::Utc;
use fs2::FileExt;
use iroh::endpoint::presets;
use iroh::endpoint::Connection;
use iroh::Endpoint;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::watch;

use super::context::DaemonContext;
use super::groups;
use super::identity::Identity;
use super::ipc;
use super::net;
use super::protocol::{
    qualify_query_scope, DaemonInfo, DaemonStatus, InviteTicket, LocalEnvelope, LocalRequest,
    LocalResponse, QueryResponse, RemoteEnvelope, RemoteRequest, RemoteResponse, MAX_MESSAGE_SIZE,
    PROTOCOL_VERSION, REMOTE_ALPN,
};
use super::state::{MountInfo, StateStore};
use super::transport::{LocalListener, LocalStream};
use super::web_admin;
use super::web_data;

pub fn run() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("Failed to start daemon runtime")?;
    let result = runtime.block_on(run_async());
    // A stalled capture/cloud push must not keep the process alive after
    // shutdown; fifteen seconds covers an in-flight local pass.
    runtime.shutdown_timeout(std::time::Duration::from_secs(15));
    result
}

async fn run_async() -> Result<()> {
    let lock_path = ipc::daemon_lock_path();
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    lock.try_lock_exclusive()
        .context("sivtr daemon is already running")?;

    let store = StateStore::open_default()?;
    let identity = Identity::load_or_create()?;
    // Tests and offline verification start an isolated daemon without relay
    // or discovery egress. Local control transport stays fully functional.
    let offline = std::env::var_os("SIVTR_DAEMON_OFFLINE")
        .is_some_and(|value| !value.is_empty() && value != "0");
    let endpoint = if offline {
        Endpoint::builder(presets::Minimal)
    } else {
        Endpoint::builder(presets::N0)
    }
    .secret_key(identity.secret_key.clone())
    .alpns(vec![REMOTE_ALPN.to_vec()])
    .bind()
    .await
    .context("Failed to bind iroh endpoint")?;
    if !offline {
        endpoint.online().await;
    }

    let (listener, port, socket) = LocalListener::bind(&sivtr_core::workspace::home_dir()).await?;
    let token = random_token();
    let started_at = Utc::now().to_rfc3339();
    let info = DaemonInfo {
        pid: std::process::id(),
        port,
        token: token.clone(),
        node_id: identity.id(),
        endpoint: endpoint.addr(),
        started_at: started_at.clone(),
        protocol_version: PROTOCOL_VERSION,
        transport: if socket.is_some() {
            if cfg!(windows) {
                "pipe"
            } else {
                "unix"
            }
        } else {
            "tcp"
        }
        .to_string(),
        socket: socket.as_ref().map(|path| path.display().to_string()),
        env_fingerprint: crate::remote::protocol::env_fingerprint(),
    };
    ipc::write_daemon_info(&info)?;
    let _guard = DaemonInfoGuard;

    let context = Arc::new(DaemonContext {
        store,
        endpoint: endpoint.clone(),
        identity,
        started_at,
        control_token: token,
    });
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    match sivtr_core::config::SivtrConfig::load() {
        Ok(config) if config.capture.enabled => {
            spawn_capture(shutdown_tx.subscribe());
        }
        Ok(_) => {}
        Err(error) => {
            crate::output::warning(format!("background capture disabled: {error:#}"));
        }
    }

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let stream = accepted.context("Failed to accept local control connection")?;
                let context = context.clone();
                let shutdown_tx = shutdown_tx.clone();
                tokio::spawn(async move {
                    if let Err(error) = handle_local(stream, context, shutdown_tx).await {
                        crate::output::error(format!("local control error: {error:#}"));
                    }
                });
            }
            connecting = endpoint.accept() => {
                let Some(connecting) = connecting else {
                    break;
                };
                let context = context.clone();
                tokio::spawn(async move {
                    // UDP Initial packets from scanners / stale routes fail the QUIC
                    // handshake with PROTOCOL_VIOLATION("authentication failed"). That is
                    // transport noise, not application auth — drop it.
                    let Ok(connection) = connecting.await else {
                        return;
                    };
                    if let Err(error) = handle_remote(connection, context).await {
                        crate::output::error(format!("remote connection error: {error:#}"));
                    }
                });
            }
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }

    endpoint.close().await;
    drop(_guard);
    FileExt::unlock(&lock)?;
    Ok(())
}

struct DaemonInfoGuard;

impl Drop for DaemonInfoGuard {
    fn drop(&mut self) {
        // Best-effort cleanup: a missing control file is already the goal,
        // but surface real failures instead of hiding them.
        if let Err(error) = ipc::remove_daemon_info() {
            crate::output::error(format!("failed to remove daemon info: {error:#}"));
        }
    }
}

fn spawn_capture(mut shutdown: watch::Receiver<bool>) {
    tokio::spawn(async move {
        let interval_secs = sivtr_core::config::SivtrConfig::load()
            .map(|config| config.capture.interval_secs.max(5))
            .unwrap_or(60);
        let interval = std::time::Duration::from_secs(interval_secs);
        let max_retry = std::time::Duration::from_secs(15 * 60);
        let mut delay = interval;
        let mut reported: std::collections::HashSet<String> = std::collections::HashSet::new();
        loop {
            tokio::select! {
                _ = tokio::time::sleep(delay) => {
                    let outcome = tokio::task::spawn_blocking(capture_once).await;
                    let (warnings, error, cloud_synced) = match outcome {
                        Ok(Ok(outcome)) => (outcome.warnings, None, outcome.cloud_synced),
                        Ok(Err(error)) => (Vec::new(), Some(format!("{error:#}")), true),
                        Err(error) => (Vec::new(), Some(format!("capture task failed: {error}")), true),
                    };
                    for warning in warnings {
                        if reported.insert(warning.clone()) {
                            crate::output::warning(format!("capture: {warning}"));
                        }
                    }
                    if let Some(error) = &error {
                        crate::output::warning(format!("capture pass failed: {error}"));
                    }
                    let next_delay = if error.is_some() {
                        (delay.saturating_mul(2)).min(max_retry)
                    } else {
                        interval
                    };
                    if cloud_synced || error.is_some() {
                        let next_retry = error.as_ref().map(|_| {
                            (Utc::now()
                                + chrono::Duration::from_std(next_delay)
                                    .unwrap_or_else(|_| chrono::Duration::zero()))
                            .to_rfc3339()
                        });
                        let error = error.clone();
                        tokio::task::spawn_blocking(move || {
                            record_auto_sync_status(error.as_deref(), next_retry.as_deref())
                        })
                        .await
                        .ok();
                    }
                    delay = next_delay;
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    });
}

struct CaptureOutcome {
    warnings: Vec<String>,
    cloud_synced: bool,
}

/// One background pass: ingest new provider sessions, then push and pull when
/// cloud sync is configured. Runs on the blocking pool because both sides use
/// SQLite.
fn capture_once() -> Result<CaptureOutcome> {
    let report = sivtr_core::archive::sync::sync_all(false)?;
    // Retention works from archived activity timestamps. A source that failed
    // to scan or parse may hold a session that resumed recently, so prune only
    // after a fully clean pass.
    let sync_failed = report
        .sources
        .iter()
        .any(|source| source.error.is_some() || !source.failures.is_empty());
    let mut warnings = Vec::new();
    for source in report.sources {
        if let Some(error) = source.error {
            warnings.push(format!("{}: {error}", source.source));
        }
        for (path, reason) in source.failures {
            warnings.push(format!("{}: {}: {reason}", source.source, path.display()));
        }
    }
    let config = sivtr_core::config::SivtrConfig::load()?;
    let mut cloud_synced = false;
    let mut cloud_push_active = false;
    let mut push_incomplete = false;
    let mut backend: Option<Box<dyn sivtr_core::cloud::CloudBackend>> = None;
    let mut key = None;
    if let Some(settings) = sivtr_core::cloud::load_settings()? {
        match sivtr_cloud::backend_for_settings(&settings) {
            Ok(opened) => {
                let library_key = match sivtr_core::cloud::load_library_key(&settings.key_file) {
                    Ok(library_key) => Some(library_key),
                    Err(error) => {
                        warnings.push(format!("cloud library key unavailable: {error:#}"));
                        None
                    }
                };
                if config.capture.cloud_push || config.capture.cloud_pull {
                    if let Some(library_key) = &library_key {
                        let conn = sivtr_core::archive::open()?;
                        let mut push_completed = false;
                        let sync_result = (|| -> anyhow::Result<()> {
                            if config.capture.cloud_push {
                                cloud_push_active = true;
                                let result = sivtr_core::cloud::drive_with_conn(
                                    &conn,
                                    &settings,
                                    opened.as_ref(),
                                    library_key,
                                    serde_json::json!({"op":"drive_push","mode":"auto"}),
                                )?;
                                if let Some(errors) = result["version_errors"].as_array() {
                                    warnings.extend(
                                        errors.iter().map(|e| format!("cloud version: {e}")),
                                    );
                                }
                                push_completed = true;
                            }
                            if config.capture.cloud_pull {
                                let pull = sivtr_core::cloud::sync_pull(
                                    &conn,
                                    opened.as_ref(),
                                    library_key,
                                )?;
                                warnings.extend(
                                    pull.conflicts
                                        .into_iter()
                                        .map(|conflict| format!("cloud conflict: {conflict}")),
                                );
                                if !config.capture.cloud_push {
                                    let org_env = sivtr_core::studio::replica::ReplicaEnv {
                                        backend: opened.as_ref(),
                                        key: *library_key,
                                        device_id: sivtr_core::cloud::device_id()?,
                                        remote: settings.remote.clone(),
                                        include_attachments: settings.include_attachments,
                                    };
                                    if let Some(report) =
                                        sivtr_core::studio::replica::org_auto_pull(&conn, &org_env)?
                                    {
                                        if let Some(conflicts) = report["conflicts"].as_array() {
                                            if !conflicts.is_empty() {
                                                warnings.push(format!(
                                                    "organization sync has {} unresolved conflict(s)",
                                                    conflicts.len()
                                                ));
                                            }
                                        }
                                        if let Some(blocked) = report["blocked"].as_array() {
                                            if !blocked.is_empty() {
                                                warnings.push(format!(
                                                    "organization sync blocked {} item(s)",
                                                    blocked.len()
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            Ok(())
                        })();
                        match sync_result {
                            Ok(()) => {
                                cloud_synced = true;
                                if config.capture.cloud_push && !push_completed {
                                    push_incomplete = true;
                                }
                            }
                            Err(error) => {
                                warnings.push(format!("cloud sync failed: {error:#}"));
                                if config.capture.cloud_push {
                                    push_incomplete = true;
                                }
                            }
                        }
                    } else {
                        warnings.push("cloud sync skipped: library key unavailable".to_string());
                        if config.capture.cloud_push {
                            push_incomplete = true;
                        }
                    }
                }
                backend = Some(opened);
                key = library_key;
            }
            Err(error) => {
                warnings.push(format!("cloud backend unavailable: {error:#}"));
                if config.capture.cloud_push {
                    push_incomplete = true;
                }
            }
        }
    }
    match sivtr_core::share::refresh_live_shares(backend.as_deref(), key.as_ref()) {
        Ok(report) => warnings.extend(report.errors),
        Err(error) => warnings.push(format!("share refresh failed: {error:#}")),
    }
    // Retention runs last: sessions from this pass must reach the cloud copy
    // before their local rows are hidden, and a failed push keeps them.
    if config.retention.enabled {
        if sync_failed {
            warnings.push("retention skipped: source sync had failures".to_string());
        } else if push_incomplete {
            warnings.push("retention skipped: cloud push did not complete".to_string());
        } else {
            // With cloud push active, automatic retention may remove only
            // rows verified identical to their cloud replica. Sessions the
            // push skipped (auto_sync off, tombstones, over-limit, conflicts)
            // stay local; without cloud push the local cleanup semantics hold.
            let conn = sivtr_core::archive::open()?;
            match sivtr_core::archive::ops::session_prune_with_conn_with_cloud_copy(
                &conn,
                config.retention.days,
                true,
                config.retention.keep_starred,
                cloud_push_active,
            ) {
                Ok(report) if report.removed > 0 => crate::output::detail(
                    "retention",
                    format!("removed {} local sessions", report.removed),
                ),
                Ok(_) => {}
                Err(error) => warnings.push(format!("retention failed: {error:#}")),
            }
        }
    }
    Ok(CaptureOutcome {
        warnings,
        cloud_synced,
    })
}

fn record_auto_sync_status(error: Option<&str>, next_retry: Option<&str>) {
    let result = sivtr_core::archive::open()
        .and_then(|conn| sivtr_core::cloud::record_auto_sync(&conn, error, next_retry));
    if let Err(error) = result {
        crate::output::warning(format!("failed to record automatic sync state: {error:#}"));
    }
}

async fn handle_local(
    stream: LocalStream,
    context: Arc<DaemonContext>,
    shutdown_tx: watch::Sender<bool>,
) -> Result<()> {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut line = String::new();
    BufReader::new(reader)
        .read_line(&mut line)
        .await
        .context("Failed to read local request")?;
    let envelope: LocalEnvelope =
        serde_json::from_str(&line).context("Invalid local control request")?;
    if envelope.protocol_version != PROTOCOL_VERSION {
        anyhow::bail!(
            "Unsupported control protocol version {} (this build speaks {PROTOCOL_VERSION})",
            envelope.protocol_version
        );
    }
    let (response, shutdown) = if envelope.token != context.control_token {
        (
            LocalResponse::Error {
                message: "unauthorized local control request".to_string(),
            },
            false,
        )
    } else {
        match process_local(&context, envelope.request).await {
            Ok(value) => value,
            Err(error) => (
                LocalResponse::Error {
                    message: format!("{error:#}"),
                },
                false,
            ),
        }
    };
    writer.write_all(&serde_json::to_vec(&response)?).await?;
    writer.write_all(b"\n").await?;
    writer.shutdown().await?;
    if shutdown {
        let _ = shutdown_tx.send(true);
    }
    Ok(())
}

async fn blocking<T, F>(operation: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .context("Local data task failed")?
}

async fn process_local(
    context: &Arc<DaemonContext>,
    request: LocalRequest,
) -> Result<(LocalResponse, bool)> {
    let response = match request {
        LocalRequest::Status => LocalResponse::Status(DaemonStatus {
            node_id: context.identity.id(),
            device_name: context.identity.name.clone(),
            endpoint: context.endpoint.addr(),
            started_at: context.started_at.clone(),
            shares: context.store.shares()?.len(),
            peers: context.store.peers()?.len(),
            protocol_version: PROTOCOL_VERSION,
        }),
        LocalRequest::Shutdown => return Ok((LocalResponse::Ok, true)),
        LocalRequest::WebStats => LocalResponse::WebStats(blocking(web_data::stats).await?),
        LocalRequest::Studio { request } => LocalResponse::WebJson(
            blocking(move || {
                // Local Web capability only; MCP and remote transports stay on
                // the narrower studio::interactive allowlist.
                sivtr_core::studio::web::execute(&sivtr_core::archive::open()?, request)
            })
            .await?,
        ),
        LocalRequest::Thread { request } => LocalResponse::WebJson(
            blocking(move || {
                crate::thread_api::execute_request(&sivtr_core::archive::open()?, request)
            })
            .await?,
        ),
        LocalRequest::StudioCloud { request } => LocalResponse::WebJson(
            blocking(move || {
                crate::remote::studio_cloud::execute(&sivtr_core::archive::open()?, request)
            })
            .await?,
        ),
        LocalRequest::WebSessions(query) => {
            LocalResponse::WebSessions(blocking(move || web_data::sessions(&query)).await?)
        }
        LocalRequest::WebSession {
            provider,
            session_id,
        } => LocalResponse::WebSession(
            blocking(move || web_data::session(&provider, &session_id)).await?,
        ),
        LocalRequest::WebSessionRecords {
            provider,
            session_id,
            offset,
            limit,
        } => LocalResponse::WebSessionRecords(
            blocking(move || web_data::session_records(&provider, &session_id, offset, limit))
                .await?,
        ),
        LocalRequest::WebSessionAttachments {
            provider,
            session_id,
        } => LocalResponse::WebJson(
            blocking(move || web_data::attachments(&provider, &session_id)).await?,
        ),
        LocalRequest::WebConfigRead => {
            LocalResponse::WebJson(blocking(web_admin::config_read).await?)
        }
        LocalRequest::WebConfigWrite { text } => {
            LocalResponse::WebJson(blocking(move || web_admin::config_write(&text)).await?)
        }
        LocalRequest::WebSystem => LocalResponse::WebJson(blocking(web_admin::system_info).await?),
        LocalRequest::WebStorage => {
            LocalResponse::WebJson(blocking(web_admin::storage_report).await?)
        }
        LocalRequest::WebStorageAction {
            action,
            dry_run,
            include_bm25,
            apply,
        } => LocalResponse::WebJson(
            blocking(move || web_admin::storage_action(&action, dry_run, include_bm25, apply))
                .await?,
        ),
        LocalRequest::WebCloudStatus { remote, key_file } => LocalResponse::WebJson(
            blocking(move || web_admin::cloud_status(remote.as_deref(), key_file.as_deref()))
                .await?,
        ),
        LocalRequest::WebCloudCatalog { query, limit } => LocalResponse::WebJson(
            blocking(move || web_admin::cloud_catalog(query.as_deref(), limit)).await?,
        ),
        LocalRequest::WebCloudSync {
            remote,
            key_file,
            prune,
        } => LocalResponse::WebJson(
            blocking(move || web_admin::cloud_sync(remote.as_deref(), key_file.as_deref(), prune))
                .await?,
        ),
        LocalRequest::WebSessionOffload {
            provider,
            session_id,
        } => LocalResponse::WebJson(
            blocking(move || web_admin::session_offload(&provider, &session_id)).await?,
        ),
        LocalRequest::WebSessionRestore {
            provider,
            session_id,
        } => LocalResponse::WebJson(
            blocking(move || web_admin::session_restore(&provider, &session_id)).await?,
        ),

        LocalRequest::WebCredentialsStatus { profile } => {
            LocalResponse::WebJson(blocking(move || web_admin::credentials_status(&profile)).await?)
        }
        LocalRequest::WebCredentialsSet {
            profile,
            access_key_id,
            secret_access_key,
            session_token,
        } => LocalResponse::WebJson(
            blocking(move || {
                web_admin::credentials_set(
                    &profile,
                    &access_key_id,
                    &secret_access_key,
                    session_token.as_deref(),
                )
            })
            .await?,
        ),
        LocalRequest::WebCredentialsDelete { profile } => {
            LocalResponse::WebJson(blocking(move || web_admin::credentials_delete(&profile)).await?)
        }
        LocalRequest::WebCapabilities => {
            LocalResponse::WebJson(blocking(web_admin::capabilities).await?)
        }
        LocalRequest::WebCapabilityCreate {
            scope,
            recipient,
            id,
            expires_at,
            include_attachments,
        } => LocalResponse::WebJson(
            blocking(move || {
                web_admin::capability_create(
                    &scope,
                    &recipient,
                    id.as_deref(),
                    expires_at.as_deref(),
                    include_attachments,
                )
            })
            .await?,
        ),
        LocalRequest::WebHostedShareCreate {
            scope,
            id,
            expires_at,
            include_attachments,
        } => LocalResponse::WebJson(
            blocking(move || {
                web_admin::hosted_share_create(
                    &scope,
                    id.as_deref(),
                    expires_at.as_deref(),
                    include_attachments,
                )
            })
            .await?,
        ),
        LocalRequest::WebCapabilityRevoke { id, remote } => LocalResponse::WebJson(
            blocking(move || web_admin::capability_revoke(&id, remote.as_deref())).await?,
        ),
        LocalRequest::ShareAdd {
            workspace_key,
            root,
            name,
            redact,
            selection,
        } => LocalResponse::Share(context.store.add_share_with_selection(
            &workspace_key,
            &PathBuf::from(root),
            &name,
            redact,
            selection.as_deref(),
        )?),
        LocalRequest::ShareList => LocalResponse::Shares(context.store.shares()?),
        LocalRequest::ShareSetEnabled { share, enabled } => {
            LocalResponse::Share(context.store.set_share_enabled(&share, enabled)?)
        }
        LocalRequest::ShareInvite {
            share,
            valid_for_seconds,
        } => {
            // Use live addr after online(); N0 may still refine paths after this snapshot.
            let invite = context.store.create_invite(&share, valid_for_seconds)?;
            let ticket = InviteTicket {
                version: 1,
                endpoint: context.endpoint.addr(),
                share_id: invite.share_id,
                group_id: None,
                invite_id: invite.id,
                secret: invite.secret,
                expires_at: invite.expires_at,
            }
            .encode()?;
            LocalResponse::Invitation {
                share_name: invite.share_name,
                ticket,
                expires_at: invite.expires_at,
            }
        }
        LocalRequest::ShareGrants { share } => LocalResponse::Grants(context.store.grants(&share)?),
        LocalRequest::ShareRevoke { share, peer } => {
            match context.store.revoke(&share, &peer)? {
                Some(grant) => LocalResponse::Grant(grant),
                // An explicit revoke of a grant that never existed is an error
                // on the CLI path, even though the group paths treat it as an
                // idempotent no-op.
                None => bail!("Peer `{peer}` has no active grant for `{share}`"),
            }
        }
        LocalRequest::PeerList => LocalResponse::Peers(context.store.peers()?),
        LocalRequest::PeerForget { peer } => LocalResponse::Peer(context.store.forget_peer(&peer)?),
        LocalRequest::RemoteAdd {
            workspace_key,
            alias,
            invite,
        } => {
            let mount = redeem_remote(context, &workspace_key, &alias, &invite).await?;
            LocalResponse::RemoteAdded { mount }
        }
        LocalRequest::RemoteList { workspace_key } => {
            LocalResponse::Mounts(context.store.mounts(&workspace_key)?)
        }
        LocalRequest::RemoteRemove {
            workspace_key,
            alias,
        } => LocalResponse::Mount(context.store.remove_mount(&workspace_key, &alias)?),
        LocalRequest::RemoteRename {
            workspace_key,
            alias,
            new_alias,
        } => LocalResponse::Mount(context.store.rename_mount(
            &workspace_key,
            &alias,
            &new_alias,
        )?),
        LocalRequest::RemoteTest {
            workspace_key,
            alias,
        } => {
            let mount = context.store.mount(&workspace_key, &alias)?;
            let response = net::exchange_with_peer(
                &context.store,
                &context.endpoint,
                &mount.peer_id,
                RemoteRequest::Probe {
                    share_id: mount.share_id.clone(),
                },
            )
            .await?;
            match response {
                RemoteResponse::Probe {
                    server_name,
                    share_name,
                } => LocalResponse::RemoteTested {
                    peer_name: server_name,
                    share_name,
                },
                response => bail!("Unexpected remote response: {response:?}"),
            }
        }
        LocalRequest::RemoteQuery {
            workspace_key,
            alias,
            source,
            filter,
        } => {
            let mount = context.store.mount(&workspace_key, &alias)?;
            let response = net::exchange_with_peer(
                &context.store,
                &context.endpoint,
                &mount.peer_id,
                RemoteRequest::Query {
                    share_id: mount.share_id.clone(),
                    source,
                    filter,
                },
            )
            .await?;
            match response {
                RemoteResponse::Query(mut query) => {
                    qualify_query_scope(&mount.alias, &mut query);
                    LocalResponse::Query(query)
                }
                response => bail!("Unexpected remote response: {response:?}"),
            }
        }
        LocalRequest::GroupCreate {
            name,
            share_id,
            share_name,
        } => groups::local_group_create(context, name, share_id, share_name).await?,
        LocalRequest::GroupList => groups::local_group_list(context).await?,
        LocalRequest::GroupMembers { group } => groups::local_group_members(context, group).await?,
        LocalRequest::GroupShares { group } => groups::local_group_shares(context, group).await?,
        LocalRequest::GroupInvite {
            group,
            valid_for_seconds,
            max_uses,
        } => groups::local_group_invite(context, group, valid_for_seconds, max_uses).await?,
        LocalRequest::GroupJoin { invite, shares } => {
            groups::local_group_join(context, invite, shares).await?
        }
        LocalRequest::GroupLeave { group } => groups::local_group_leave(context, group).await?,
        LocalRequest::GroupRemoveMember { group, peer } => {
            groups::local_group_remove_member(context, group, peer).await?
        }
        LocalRequest::GroupRename { group, name } => {
            groups::local_group_rename(context, group, name).await?
        }
        LocalRequest::GroupSync { group } => groups::local_group_sync(context, group).await?,
        LocalRequest::GroupQuery {
            group,
            member,
            share,
            source,
            filter,
        } => groups::local_group_query(context, group, member, share, source, filter).await?,
    };
    Ok((response, false))
}

/// Mount-side join: redeem a share invite with its owner and register the
/// resulting peer + mount locally.
async fn redeem_remote(
    context: &DaemonContext,
    workspace_key: &str,
    alias: &str,
    encoded_invite: &str,
) -> Result<MountInfo> {
    let invite = InviteTicket::parse(encoded_invite)?;
    if invite.expires_at < Utc::now().timestamp() {
        bail!("Invitation is expired");
    }
    let peer_id = invite.endpoint.id.to_string();
    let (response, observed) = net::exchange(
        &context.endpoint,
        invite.endpoint,
        RemoteRequest::RedeemInvite {
            invite_id: invite.invite_id,
            secret: invite.secret,
            peer_name: context.identity.name.clone(),
        },
    )
    .await?;
    let (server_name, share_id, share_name) = match response {
        RemoteResponse::Redeemed {
            server_name,
            share_id,
            share_name,
        } => (server_name, share_id, share_name),
        response => bail!("Unexpected invitation response: {response:?}"),
    };
    let endpoint_json =
        serde_json::to_string(&observed).context("Failed to encode peer endpoint")?;
    context
        .store
        .save_remote_peer(&peer_id, &server_name, &endpoint_json)?;
    context
        .store
        .add_mount(workspace_key, alias, &peer_id, &share_id, &share_name)
}

async fn handle_remote(connection: Connection, context: Arc<DaemonContext>) -> Result<()> {
    let peer_id = connection.remote_id().to_string();
    let (mut send, mut receive) = connection.accept_bi().await?;
    let bytes = receive.read_to_end(MAX_MESSAGE_SIZE).await?;
    let envelope: RemoteEnvelope<RemoteRequest> =
        serde_json::from_slice(&bytes).context("Invalid remote request")?;
    if envelope.protocol_version != PROTOCOL_VERSION {
        anyhow::bail!(
            "Unsupported peer protocol version {} (this build speaks {PROTOCOL_VERSION})",
            envelope.protocol_version
        );
    }
    let response = match process_remote(&context, &peer_id, envelope.kind).await {
        Ok(response) => response,
        Err(error) => RemoteResponse::Error {
            message: format!("{error:#}"),
        },
    };
    let envelope = RemoteEnvelope {
        protocol_version: PROTOCOL_VERSION,
        kind: response,
    };
    send.write_all(&serde_json::to_vec(&envelope)?).await?;
    send.finish()?;
    connection.closed().await;
    Ok(())
}

async fn process_remote(
    context: &Arc<DaemonContext>,
    peer_id: &str,
    request: RemoteRequest,
) -> Result<RemoteResponse> {
    // The access matrix is the single gate: every request is classified once
    // against its role rule, then the arms do domain work only.
    match groups::access_rule(&request) {
        groups::AccessRule::Open => {}
        groups::AccessRule::Owner => {
            let group_id =
                groups::request_group_id(&request).context("Owner rule needs a group")?;
            groups::require_group_owner(&context.store, group_id, peer_id)?;
        }
        groups::AccessRule::Member => {
            let group_id =
                groups::request_group_id(&request).context("Member rule needs a group")?;
            if !context.store.is_member(group_id, peer_id)? {
                bail!("Only group members may send this request");
            }
        }
    }
    match request {
        RemoteRequest::RedeemInvite {
            invite_id,
            secret,
            peer_name,
        } => {
            let redeemed = context
                .store
                .redeem_invite(&invite_id, &secret, peer_id, &peer_name)?;
            Ok(RemoteResponse::Redeemed {
                server_name: context.identity.name.clone(),
                share_id: redeemed.share_id,
                share_name: redeemed.share_name,
            })
        }
        RemoteRequest::Query {
            share_id,
            source,
            filter,
        } => {
            let share = context.store.authorize(peer_id, &share_id, "query")?;
            let selection = share.selection_refs()?;
            let selection = if selection.is_empty() {
                None
            } else {
                Some(selection)
            };
            let response = tokio::task::spawn_blocking(move || {
                let (records, anchors) = sivtr_core::query::run_on_share(
                    std::path::Path::new(&share.root),
                    &source,
                    filter,
                    selection.as_deref(),
                )?;
                Ok::<_, anyhow::Error>(QueryResponse { records, anchors })
            })
            .await??;
            Ok(RemoteResponse::Query(response))
        }
        RemoteRequest::Probe { share_id } => {
            let share = context.store.authorize(peer_id, &share_id, "probe")?;
            Ok(RemoteResponse::Probe {
                server_name: context.identity.name.clone(),
                share_name: share.name,
            })
        }
        RemoteRequest::RedeemGroupInvite {
            invite_id,
            secret,
            peer_name,
            shares,
            endpoint,
        } => {
            let response = groups::handle_redeem_group_invite(
                context, peer_id, &invite_id, &secret, peer_name, shares, endpoint,
            )
            .await?;
            Ok(response)
        }
        RemoteRequest::GroupMemberAdded {
            group_id,
            members,
            roster_epoch,
        } => {
            groups::merge_member(context, &group_id, &members, roster_epoch)?;
            Ok(RemoteResponse::GroupAck)
        }
        RemoteRequest::GroupShareAdded {
            group_id,
            peer_id: contributor,
            peer_name: _,
            share_id,
            share_name,
        } => groups::handle_share_added(
            context,
            &group_id,
            peer_id,
            &contributor,
            &share_id,
            &share_name,
        ),
        RemoteRequest::GroupShareRemoved {
            group_id,
            peer_id: contributor,
            share_id,
        } => groups::handle_share_removed(context, &group_id, peer_id, &contributor, &share_id),
        RemoteRequest::GroupMemberRemoved {
            group_id,
            peer_id: removed_peer,
            peer_name: _,
            roster_epoch,
        } => groups::handle_member_removed(context, &group_id, &removed_peer, roster_epoch).await,
        RemoteRequest::GroupLeave { group_id } => {
            groups::handle_leave(context, &group_id, peer_id).await?;
            Ok(RemoteResponse::GroupAck)
        }
        RemoteRequest::GroupSync { group_id, shares } => {
            let Some((group_name, members)) = groups::roster_for(context, &group_id, peer_id)?
            else {
                return Ok(RemoteResponse::GroupSynced {
                    group_name: group_id.clone(),
                    member: false,
                    members: Vec::new(),
                    roster_epoch: 0,
                });
            };
            let roster_epoch = context.store.roster_epoch(&group_id)?;
            if members.is_empty() {
                return Ok(RemoteResponse::GroupSynced {
                    group_name,
                    member: false,
                    members: Vec::new(),
                    roster_epoch,
                });
            }
            // The member is the authority on its own contributions: repair the
            // roster from the reported list (the add/withdraw broadcast may
            // have been missed while we were offline), then answer with the
            // fresh roster so the member converges immediately.
            groups::sync_member_shares(&context.store, &group_id, peer_id, &shares)?;
            let roster_epoch = context.store.roster_epoch(&group_id)?;
            let (group_name, members) = groups::roster_for(context, &group_id, peer_id)?
                .context("Group disappeared during roster sync")?;
            Ok(RemoteResponse::GroupSynced {
                group_name,
                member: true,
                members,
                roster_epoch,
            })
        }
    }
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS RNG unavailable");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}
