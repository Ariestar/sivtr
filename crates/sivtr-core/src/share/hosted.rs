//! Hosted share service client.
//!
//! The service stores one encrypted bundle per capability and decrypts it
//! server-side to render the read-only page. Building the bundle lives in
//! [`crate::cloud`]; this module owns the HTTP boundary so the CLI, the TUI,
//! and the daemon all create and revoke links the same way.

use anyhow::{Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::cloud::{self, HostedShareBundle, ShareSelection};
use crate::share::random_token;

/// Default API origin for the hosted share service.
/// `SIVTR_SHARE_SERVICE_URL` overrides it.
pub const DEFAULT_SERVICE: &str = "https://sivtr-share.wolllf.workers.dev";

/// Default origin used for generated links. Pages keeps the public
/// `sivtr.pages.dev/s/<id>` address; `SIVTR_SHARE_BASE_URL` overrides it.
pub const DEFAULT_PUBLIC_BASE: &str = "https://sivtr.pages.dev";

/// A hosted link created on the share service.
#[derive(Debug, Clone)]
pub struct HostedShare {
    pub id: String,
    pub url: String,
    pub revoke_token: String,
    pub service: String,
    /// Serialized bundle size uploaded to the service.
    pub bytes: u64,
    pub revision: u64,
}

pub fn service_url() -> String {
    std::env::var("SIVTR_SHARE_SERVICE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SERVICE.to_string())
        .trim_end_matches('/')
        .to_string()
}

pub fn share_url(service: &str, id: &str) -> String {
    format!("{}/s/{id}", service.trim_end_matches('/'))
}

/// Display origin for generated links. `SIVTR_SHARE_BASE_URL` overrides the
/// service origin so a proxy or custom domain can front the API.
fn public_base(service: &str) -> String {
    std::env::var("SIVTR_SHARE_BASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.trim_end_matches('/').to_string())
        .unwrap_or_else(|| {
            if service == DEFAULT_SERVICE {
                DEFAULT_PUBLIC_BASE.to_string()
            } else {
                service.to_string()
            }
        })
}

/// Build, upload, and return one hosted link.
pub fn create_hosted(
    selection: &ShareSelection,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    id: Option<String>,
) -> Result<HostedShare> {
    let service = service_url();
    let id = id.unwrap_or_else(|| format!("cap-web-{}", random_token()));
    anyhow::ensure!(
        id.starts_with("cap-web-"),
        "hosted share ids must start with `cap-web-`"
    );
    let service_key = fetch_service_key(&service)?;
    let bundle = cloud::prepare_hosted_share(selection, &service_key, &id, expires_at, 1)?;
    let (revoke_token, bytes) = upload_bundle(&service, &id, &bundle)?;
    Ok(HostedShare {
        url: share_url(&public_base(&service), &id),
        id,
        revoke_token,
        service,
        bytes,
        revision: 1,
    })
}

/// Replace the bundle behind an existing link without changing its URL or
/// revoke token.
pub fn update_hosted(
    service: &str,
    id: &str,
    revoke_token: &str,
    selection: &ShareSelection,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    revision: u64,
    pending_content_hash: Option<&str>,
) -> Result<HostedShare> {
    let service_key = fetch_service_key(service)?;
    let digest = cloud::selection_digest(selection)?;
    let mut revision = revision;
    for _ in 0..2 {
        let bundle =
            cloud::prepare_hosted_share(selection, &service_key, id, expires_at, revision)?;
        match update_bundle(service, id, revoke_token, &bundle)? {
            UpdateOutcome::Stored(bytes) => {
                return Ok(HostedShare {
                    url: share_url(&public_base(service), id),
                    id: id.to_string(),
                    revoke_token: revoke_token.to_string(),
                    service: service.to_string(),
                    bytes,
                    revision,
                });
            }
            UpdateOutcome::Stale {
                revision: remote_revision,
                content_hash,
                bytes,
            } => {
                if content_hash == digest {
                    return Ok(HostedShare {
                        url: share_url(&public_base(service), id),
                        id: id.to_string(),
                        revoke_token: revoke_token.to_string(),
                        service: service.to_string(),
                        bytes,
                        revision: remote_revision,
                    });
                }
                if pending_content_hash.is_some_and(|pending| pending == content_hash) {
                    revision = remote_revision.saturating_add(1);
                    continue;
                }
                anyhow::bail!(
                    "hosted share `{id}` has a newer selection from another refresh; retry after the local selection changes"
                );
            }
        }
    }
    anyhow::bail!("hosted share `{id}` kept advancing while refreshing; retry")
}

/// One receiver access observed by the hosted share service.
///
/// Only the server-side page delivery writes these events. They never carry
/// request headers, the revoke token, or the service recipient key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedAccessEvent {
    pub at: String,
    pub event: String,
}

/// Server-observed access log for one hosted share. Fetched with the revoke
/// token; the token itself is never part of the response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedAccessAudit {
    pub id: String,
    pub origin: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub events: Vec<HostedAccessEvent>,
}

/// Read the server-side access audit for a hosted link.
///
/// The share service returns 404 when the link is gone or the service does not
/// implement access audit. Callers must report that as unavailable rather than
/// inventing server observations.
pub fn fetch_access_audit(service: &str, id: &str, token: &str) -> Result<HostedAccessAudit> {
    let response = agent()
        .get(&format!(
            "{}/api/shares/{id}/audit",
            service.trim_end_matches('/')
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "sivtr-share")
        .call();
    let mut response = match response {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(403)) => {
            anyhow::bail!("access audit for share `{id}` was rejected by the share service")
        }
        Err(ureq::Error::StatusCode(404)) => {
            anyhow::bail!(
                "access audit for share `{id}` is unavailable: the share service returned 404 (missing share or unsupported audit endpoint)"
            )
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read access audit for hosted share `{id}`"))
        }
    };
    let bytes = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .with_context(|| format!("failed to read access audit for hosted share `{id}`"))?;
    let audit: HostedAccessAudit = serde_json::from_slice(&bytes)
        .with_context(|| format!("share service returned an invalid access audit for `{id}`"))?;
    anyhow::ensure!(
        audit.id == id && audit.origin == "server",
        "share service returned an access audit for a different share or origin"
    );
    Ok(audit)
}

/// Delete a hosted link. The revoke token is issued once at creation.
/// A 404 means the service already removed it, so the local registry can
/// still drop its record.
pub fn revoke_hosted(service: &str, id: &str, token: &str) -> Result<()> {
    let response = agent()
        .delete(&format!(
            "{}/api/shares/{id}",
            service.trim_end_matches('/')
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "sivtr-share")
        .call();
    match response {
        Ok(mut response) => {
            let _ = response
                .body_mut()
                .with_config()
                .limit(64 * 1024)
                .read_to_vec();
            Ok(())
        }
        Err(ureq::Error::StatusCode(404)) => Ok(()),
        Err(error) => Err(error).with_context(|| format!("failed to revoke hosted share {id}")),
    }
}

fn fetch_service_key(service: &str) -> Result<[u8; 32]> {
    let mut response = agent()
        .get(&format!("{}/api/key", service.trim_end_matches('/')))
        .header("User-Agent", "sivtr-share")
        .call()
        .with_context(|| format!("failed to fetch the share service key from {service}"))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(16 * 1024)
        .read_to_vec()
        .context("failed to read the share service key")?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).context("share service key response is invalid")?;
    let encoded = value["public_key"]
        .as_str()
        .context("share service key response has no public_key")?;
    let decoded = URL_SAFE_NO_PAD
        .decode(encoded)
        .context("share service public key is not base64url")?;
    decoded
        .try_into()
        .map_err(|_| anyhow::anyhow!("share service public key must be 32 bytes"))
}

fn upload_bundle(service: &str, id: &str, bundle: &HostedShareBundle) -> Result<(String, u64)> {
    let body = serde_json::to_vec(&serde_json::json!({ "id": id, "bundle": bundle }))
        .context("failed to serialize hosted share bundle")?;
    let body_bytes = body.len() as u64;
    let mut response = agent()
        .post(&format!("{}/api/shares", service.trim_end_matches('/')))
        .header("Content-Type", "application/json")
        .header("User-Agent", "sivtr-share")
        .send(body)
        .with_context(|| format!("failed to upload the shared session to {service}"))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_vec()
        .context("failed to read the share service response")?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).context("share service response is invalid")?;
    let token = value["revoke_token"]
        .as_str()
        .map(str::to_string)
        .context("share service did not return a revoke token")?;
    Ok((token, body_bytes))
}

enum UpdateOutcome {
    Stored(u64),
    Stale {
        revision: u64,
        content_hash: String,
        bytes: u64,
    },
}

fn update_bundle(
    service: &str,
    id: &str,
    revoke_token: &str,
    bundle: &HostedShareBundle,
) -> Result<UpdateOutcome> {
    let body = serde_json::to_vec(&serde_json::json!({ "bundle": bundle }))
        .context("failed to serialize hosted share bundle")?;
    let body_bytes = body.len() as u64;
    let mut response = match agent()
        .put(&format!(
            "{}/api/shares/{id}",
            service.trim_end_matches('/')
        ))
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {revoke_token}"))
        .header("User-Agent", "sivtr-share")
        .send(body)
    {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(409)) => {
            let (revision, content_hash) = fetch_revision(service, id, revoke_token)?;
            return Ok(UpdateOutcome::Stale {
                revision,
                content_hash,
                bytes: body_bytes,
            });
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to refresh the hosted share on {service}"));
        }
    };
    // The PUT has already succeeded when a status was returned. A failed body
    // read must not make the caller retry with the same revision, because the
    // worker now stores the newer one.
    let _ = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_vec();
    Ok(UpdateOutcome::Stored(body_bytes))
}

fn fetch_revision(service: &str, id: &str, revoke_token: &str) -> Result<(u64, String)> {
    let mut response = agent()
        .get(&format!(
            "{}/api/shares/{id}",
            service.trim_end_matches('/')
        ))
        .header("Authorization", format!("Bearer {revoke_token}"))
        .header("User-Agent", "sivtr-share")
        .call()
        .with_context(|| format!("failed to read the hosted share revision on {service}"))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(16 * 1024)
        .read_to_vec()
        .context("failed to read the share revision response")?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).context("share revision response is invalid")?;
    let revision = value["revision"]
        .as_u64()
        .context("share revision response has no revision")?;
    let content_hash = value["content_hash"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    Ok((revision, content_hash))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .new_agent()
}
