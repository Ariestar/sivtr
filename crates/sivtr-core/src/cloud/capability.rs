//! Capability scopes, encrypted payloads, pins, and revocation.

use super::*;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityScope {
    All,
    Session(String),
    Provider(String),
    /// Explicit record-level selection, keyed as `provider/session_id`.
    Selection(Vec<String>),
    /// Frozen Thread Version snapshot scope: `version:<thread>@<version>`.
    Version {
        thread: String,
        version: String,
    },
}

impl CapabilityScope {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "all" => Ok(Self::All),
            value if value.starts_with("session:") => {
                let id = value.strip_prefix("session:").unwrap_or_default();
                ensure!(!id.is_empty(), "session scope requires an id");
                Ok(Self::Session(id.to_string()))
            }
            value if value.starts_with("provider:") => {
                let provider = value.strip_prefix("provider:").unwrap_or_default();
                ensure!(!provider.is_empty(), "provider scope requires a name");
                Ok(Self::Provider(provider.to_string()))
            }
            value if value.starts_with("version:") => {
                let raw = value.strip_prefix("version:").unwrap_or_default();
                let (thread, version) = raw.split_once('@').ok_or_else(|| {
                    anyhow::anyhow!("version scope requires `<thread>@<version>`")
                })?;
                ensure!(
                    !thread.is_empty() && !version.is_empty(),
                    "version scope requires non-empty thread and version ids"
                );
                Ok(Self::Version {
                    thread: thread.to_string(),
                    version: version.to_string(),
                })
            }
            _ => anyhow::bail!(
                "scope must be all, session:<id>, provider:<name>, or version:<thread>@<version>"
            ),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::All => "all".to_string(),
            Self::Session(id) => format!("session:{id}"),
            Self::Provider(provider) => format!("provider:{provider}"),
            Self::Selection(ids) => format!("selection:{}", ids.join(",")),
            Self::Version { thread, version } => format!("version:{thread}@{version}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capability {
    pub schema_version: u32,
    pub id: String,
    pub scope: CapabilityScope,
    pub wrapped_payload: Vec<u8>,
    pub ephemeral_public: [u8; 32],
    pub created_at: String,
    pub expires_at: Option<String>,
    /// Bumped every time a live share is republished.
    #[serde(default)]
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopedSession {
    pub entry: SessionEntry,
    pub session_key: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityPayload {
    pub sessions: Vec<ScopedSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CapabilityPin {
    schema_version: u32,
    capability_id: String,
    pub(crate) object_keys: Vec<String>,
}

pub fn register_public_key(
    backend: &dyn CloudBackend,
    device_id: &str,
    public: &[u8; 32],
) -> Result<()> {
    let key = format!("peers/{device_id}.pub");
    if backend.put_if_absent(&key, public)? {
        return Ok(());
    }
    let existing = backend
        .get(&key)?
        .with_context(|| format!("device `{device_id}` has an unreadable public key"))?;
    ensure!(
        existing.as_slice() == public,
        "device `{device_id}` already has a different public key; key rotation requires explicit removal"
    );
    Ok(())
}

pub fn load_public_key(backend: &dyn CloudBackend, device_id: &str) -> Result<[u8; 32]> {
    let bytes = backend
        .get(&format!("peers/{device_id}.pub"))?
        .with_context(|| format!("device `{device_id}` has no registered public key"))?;
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("registered public key has invalid length"))
}

pub fn create_capability(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    scope: CapabilityScope,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Capability> {
    let (lock, _catalog) = acquire_library_write_lock(backend, library_key, None)?;
    let payload = scope_payload(backend, library_key, &scope)?;
    publish_capability_locked(
        backend,
        library_key,
        recipient_public,
        CapabilityDraft {
            payload: &payload,
            scope,
            id,
            expires_at,
            expected_created_at: None,
            replace: false,
        },
        &lock,
    )
}

/// Republish a scope capability under the same id. The recipient key and
/// local share record stay valid; only the encrypted payload and revision
/// change.
pub fn update_capability(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    scope: CapabilityScope,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    expected_created_at: Option<&str>,
) -> Result<Capability> {
    let (lock, _catalog) = acquire_library_write_lock(backend, library_key, None)?;
    let payload = scope_payload(backend, library_key, &scope)?;
    publish_capability_locked(
        backend,
        library_key,
        recipient_public,
        CapabilityDraft {
            payload: &payload,
            scope,
            id,
            expires_at,
            expected_created_at,
            replace: true,
        },
        &lock,
    )
}

fn scope_payload(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    scope: &CapabilityScope,
) -> Result<CapabilityPayload> {
    let catalog = read_catalog(backend, library_key)?;
    let matches = sessions_in_scope(&catalog, scope);
    if let CapabilityScope::Session(session_id) = scope {
        ensure!(
            matches.len() == 1,
            "session `{session_id}` matched {} sessions; expected exactly one",
            matches.len()
        );
    }
    let sessions = matches
        .into_iter()
        .map(|entry| ScopedSession {
            session_key: session_key(library_key, &entry.provider, &entry.session_id),
            entry,
        })
        .collect();
    Ok(CapabilityPayload { sessions })
}

struct CapabilityDraft<'a> {
    payload: &'a CapabilityPayload,
    scope: CapabilityScope,
    id: &'a str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    expected_created_at: Option<&'a str>,
    replace: bool,
}

fn publish_capability_locked(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    draft: CapabilityDraft<'_>,
    lock: &CloudLock<'_>,
) -> Result<Capability> {
    let CapabilityDraft {
        payload,
        scope,
        id,
        expires_at,
        expected_created_at,
        replace,
    } = draft;
    let existing = read_capability(backend, id)?;
    match (&existing, replace) {
        (Some(_), false) => {
            anyhow::bail!("capability `{id}` already exists; revoke it before republishing")
        }
        (None, true) => {
            anyhow::bail!("capability `{id}` is no longer published")
        }
        _ => {}
    }
    let mut created_at = None;
    if let Some(expected) = expected_created_at {
        ensure!(
            existing
                .as_ref()
                .is_some_and(|capability| capability.created_at == expected),
            "capability `{id}` was replaced while refreshing"
        );
        created_at = existing
            .as_ref()
            .map(|capability| capability.created_at.clone());
    }
    let revision = existing
        .as_ref()
        .map_or(1, |capability| capability.revision.saturating_add(1));
    let previous_pin = if replace {
        read_capability_pin(backend, library_key, id)?
    } else {
        None
    };
    let capability = wrap_capability_payload(
        payload,
        recipient_public,
        scope,
        id,
        expires_at,
        revision,
        created_at.as_deref(),
    )?;
    let new_keys = capability_pin_keys(payload)?;
    let pin_keys: Vec<String> = match previous_pin {
        Some(pin) => {
            let mut keys: BTreeSet<String> = pin.object_keys.into_iter().collect();
            keys.extend(new_keys);
            keys.into_iter().collect()
        }
        None => new_keys,
    };
    write_capability_pin_keys(backend, library_key, id, &pin_keys)?;
    let bytes = serde_json::to_vec(&capability).context("Failed to serialize capability")?;
    // The put outcome is ambiguous: the stored capability may be the old or
    // the new payload. Keep the union pin so GC protects both.
    lock.ensure_held()?;
    backend.put(&format!("caps/{id}.enc"), &bytes)?;
    if replace {
        // The new capability is known to be stored; old objects can be
        // released. A failed trim leaves the union pin in place, which is safe.
        let _ = write_capability_pin(backend, library_key, id, payload);
    }
    Ok(capability)
}

pub(crate) fn wrap_capability_payload(
    payload: &CapabilityPayload,
    recipient_public: &[u8; 32],
    scope: CapabilityScope,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    revision: u64,
    created_at: Option<&str>,
) -> Result<Capability> {
    let mut ephemeral_bytes = [0_u8; 32];
    getrandom::fill(&mut ephemeral_bytes).context("OS random source unavailable")?;
    let ephemeral = StaticSecret::from(ephemeral_bytes);
    let shared = ephemeral.diffie_hellman(&PublicKey::from(*recipient_public));
    ensure!(
        shared.was_contributory(),
        "recipient public key is non-contributory"
    );
    let wrapping_key = capability_key(shared.as_bytes(), id);
    let plaintext =
        serde_json::to_vec(payload).context("Failed to serialize capability payload")?;
    let wrapped_payload = encrypt(&plaintext, &wrapping_key, &capability_aad(id))?;
    Ok(Capability {
        schema_version: SCHEMA_VERSION,
        id: id.to_string(),
        scope,
        wrapped_payload,
        ephemeral_public: PublicKey::from(&ephemeral).to_bytes(),
        created_at: created_at.map(str::to_string).unwrap_or_else(now_rfc3339),
        expires_at: expires_at
            .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        revision,
    })
}

pub fn read_capability(backend: &dyn CloudBackend, id: &str) -> Result<Option<Capability>> {
    let Some(bytes) = backend.get(&format!("caps/{id}.enc"))? else {
        return Ok(None);
    };
    let capability: Capability =
        serde_json::from_slice(&bytes).context("Failed to parse capability")?;
    Ok(Some(capability))
}

/// Reject a capability whose expiry has passed. Callers that read a capability
/// from the object store must call this before unwrapping or pulling its
/// scoped sessions; revocation only deletes the object, so time-based expiry
/// needs an explicit check.
pub fn ensure_capability_active(capability: &Capability) -> Result<()> {
    let Some(expires_at) = capability.expires_at.as_deref() else {
        return Ok(());
    };
    let expires_at = chrono::DateTime::parse_from_rfc3339(expires_at)
        .with_context(|| format!("capability `{}` has an invalid expiry", capability.id))?
        .with_timezone(&chrono::Utc);
    ensure!(
        chrono::Utc::now() < expires_at,
        "capability `{}` expired at {expires_at}",
        capability.id
    );
    Ok(())
}

pub fn unwrap_capability(
    capability: &Capability,
    recipient_secret: &[u8; 32],
) -> Result<CapabilityPayload> {
    ensure_capability_active(capability)?;
    let secret = StaticSecret::from(*recipient_secret);
    let public = PublicKey::from(capability.ephemeral_public);
    let shared = secret.diffie_hellman(&public);
    ensure!(
        shared.was_contributory(),
        "capability public key is non-contributory"
    );
    let wrapping_key = capability_key(shared.as_bytes(), &capability.id);
    let bytes = decrypt(
        &capability.wrapped_payload,
        &wrapping_key,
        &capability_aad(&capability.id),
    )?;
    serde_json::from_slice(&bytes).context("Failed to parse capability payload")
}

pub fn revoke_capability(backend: &dyn CloudBackend, id: &str) -> Result<()> {
    let _lock = acquire_cloud_lock(backend)?;
    ensure_no_pending_rekey(backend)?;
    backend.delete(&format!("caps/{id}.enc"))?;
    backend.delete(&capability_pin_key(id))?;
    Ok(())
}

pub fn sessions_in_scope(catalog: &Catalog, scope: &CapabilityScope) -> Vec<SessionEntry> {
    catalog
        .sessions
        .iter()
        .filter(|entry| match scope {
            CapabilityScope::All => true,
            CapabilityScope::Session(session_id) => entry.session_id == *session_id,
            CapabilityScope::Provider(provider) => entry.provider == *provider,
            CapabilityScope::Selection(ids) => ids
                .iter()
                .any(|id| id == &format!("{}/{}", entry.provider, entry.session_id)),
            CapabilityScope::Version { .. } => false,
        })
        .cloned()
        .collect()
}

pub fn cross_session_matches<'a>(catalog: &'a Catalog, query: &str) -> Vec<&'a SessionEntry> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    catalog
        .sessions
        .iter()
        .filter(|entry| {
            entry.preview.to_ascii_lowercase().contains(&needle)
                || entry
                    .title
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains(&needle)
                || entry.session_id.to_ascii_lowercase().contains(&needle)
        })
        .collect()
}

pub(crate) fn capability_key(shared_secret: &[u8], id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(shared_secret);
    hasher.update(b"sivtr-capability-v1");
    hasher.update(id.as_bytes());
    hasher.finalize().into()
}

pub(crate) fn capability_aad(id: &str) -> String {
    format!("sivtr-capability-v{SCHEMA_VERSION}:{id}")
}

pub(crate) fn capability_pin_key(id: &str) -> String {
    format!("pins/{id}.enc")
}

pub(crate) fn capability_pin_aad(id: &str) -> String {
    format!("sivtr-cloud-pin-v{SCHEMA_VERSION}:{id}")
}

pub(crate) fn capability_pin_keys(payload: &CapabilityPayload) -> Result<Vec<String>> {
    let mut keys = Vec::new();
    for scoped in &payload.sessions {
        keys.extend(chunk_keys_for_entry(&scoped.entry, &scoped.session_key)?);
    }
    Ok(keys)
}

pub(crate) fn write_capability_pin(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    id: &str,
    payload: &CapabilityPayload,
) -> Result<()> {
    let object_keys = capability_pin_keys(payload)?;
    write_capability_pin_keys(backend, library_key, id, &object_keys)
}

fn write_capability_pin_keys(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    id: &str,
    object_keys: &[String],
) -> Result<()> {
    let pin = CapabilityPin {
        schema_version: SCHEMA_VERSION,
        capability_id: id.to_string(),
        object_keys: object_keys.to_vec(),
    };
    let plaintext = serde_json::to_vec(&pin).context("Failed to serialize capability pin")?;
    let envelope = encrypt(&plaintext, library_key, &capability_pin_aad(id))?;
    backend.put(&capability_pin_key(id), &envelope)
}

pub(crate) fn read_capability_pin(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    id: &str,
) -> Result<Option<CapabilityPin>> {
    let Some(envelope) = backend.get(&capability_pin_key(id))? else {
        return Ok(None);
    };
    let plaintext = decrypt(&envelope, library_key, &capability_pin_aad(id))?;
    let pin: CapabilityPin =
        serde_json::from_slice(&plaintext).context("Failed to parse capability pin")?;
    ensure!(
        pin.schema_version == SCHEMA_VERSION && pin.capability_id == id,
        "capability pin does not match capability `{id}`"
    );
    Ok(Some(pin))
}

/// Publish a scope capability from a local selection. Refresh uses this so the
/// published payload and the recorded digest always describe the same records.
pub fn create_scope_capability_from_selection(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    selection: &ShareSelection,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Capability> {
    let (lock, _catalog) = acquire_library_write_lock(backend, library_key, None)?;
    let payload = scope_selection_payload(backend, library_key, selection, &lock)?;
    publish_capability_locked(
        backend,
        library_key,
        recipient_public,
        CapabilityDraft {
            payload: &payload,
            scope: selection.scope.clone(),
            id,
            expires_at,
            expected_created_at: None,
            replace: false,
        },
        &lock,
    )
}

pub fn update_scope_capability_from_selection(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    selection: &ShareSelection,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    expected_created_at: Option<&str>,
) -> Result<Capability> {
    let (lock, _catalog) = acquire_library_write_lock(backend, library_key, None)?;
    let payload = scope_selection_payload(backend, library_key, selection, &lock)?;
    publish_capability_locked(
        backend,
        library_key,
        recipient_public,
        CapabilityDraft {
            payload: &payload,
            scope: selection.scope.clone(),
            id,
            expires_at,
            expected_created_at,
            replace: true,
        },
        &lock,
    )
}

fn scope_selection_payload(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    selection: &ShareSelection,
    lock: &CloudLock<'_>,
) -> Result<CapabilityPayload> {
    let mut sessions = Vec::with_capacity(selection.sessions.len());
    for selected in &selection.sessions {
        let row = &selected.row;
        let materialized = materialize_records(
            row,
            &row.session_id,
            &row.source_path,
            &selected.records,
            &selected.attachments,
            library_key,
            ChunkCodec::Zstd,
        )?;
        for (hash, envelope) in &materialized.chunks {
            let object_key = chunk_key(
                hash,
                &chunk_scope(&materialized.session_key, &row.session_id),
            )?;
            lock.ensure_held()?;
            backend.put(&object_key, envelope)?;
        }
        sessions.push(ScopedSession {
            entry: materialized.entry,
            session_key: materialized.session_key,
        });
    }
    Ok(CapabilityPayload { sessions })
}

/// Build a device capability for an explicit record/part selection. The
/// selected records are rewritten under synthetic session ids so attaching
/// the capability cannot overwrite the recipient's full local session.
pub fn create_selection_capability(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    selection: &ShareSelection,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Capability> {
    let (lock, _catalog) = acquire_library_write_lock(backend, library_key, None)?;
    let payload = selection_payload(backend, library_key, selection, id, &lock)?;
    publish_capability_locked(
        backend,
        library_key,
        recipient_public,
        CapabilityDraft {
            payload: &payload,
            scope: selection.scope.clone(),
            id,
            expires_at,
            expected_created_at: None,
            replace: false,
        },
        &lock,
    )
}

/// Republish an explicit record/part selection under the same capability id.
pub fn update_selection_capability(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    recipient_public: &[u8; 32],
    selection: &ShareSelection,
    id: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    expected_created_at: Option<&str>,
) -> Result<Capability> {
    let (lock, _catalog) = acquire_library_write_lock(backend, library_key, None)?;
    let payload = selection_payload(backend, library_key, selection, id, &lock)?;
    publish_capability_locked(
        backend,
        library_key,
        recipient_public,
        CapabilityDraft {
            payload: &payload,
            scope: selection.scope.clone(),
            id,
            expires_at,
            expected_created_at,
            replace: true,
        },
        &lock,
    )
}

fn selection_payload(
    backend: &dyn CloudBackend,
    library_key: &[u8; 32],
    selection: &ShareSelection,
    id: &str,
    lock: &CloudLock<'_>,
) -> Result<CapabilityPayload> {
    let mut sessions = Vec::with_capacity(selection.sessions.len());
    for (index, selected) in selection.sessions.iter().enumerate() {
        let row = &selected.row;
        let session_id = format!("{id}-{}", index + 1);
        let mut records = selected.records.clone();
        for (record_index, record) in records.iter_mut().enumerate() {
            record.work_ref = format!("{}/{}/{}", row.provider, session_id, record_index + 1)
                .parse()
                .context("Failed to rewrite selected WorkRef")?;
            record.session = crate::record::WorkSessionRef {
                canonical_id: Some(session_id.clone()),
                path: None,
                provider: crate::agents::AgentProvider::parse(&row.provider),
            };
        }
        let materialized = materialize_records(
            row,
            &session_id,
            "",
            &records,
            &selected.attachments,
            library_key,
            ChunkCodec::Zstd,
        )?;
        for (hash, envelope) in &materialized.chunks {
            let object_key = chunk_key(hash, &chunk_scope(&materialized.session_key, &session_id))?;
            lock.ensure_held()?;
            backend.put(&object_key, envelope)?;
        }
        sessions.push(ScopedSession {
            entry: materialized.entry,
            session_key: materialized.session_key,
        });
    }
    Ok(CapabilityPayload { sessions })
}

#[cfg(test)]
mod tests {
    use super::{ensure_capability_active, Capability, CapabilityScope};
    use crate::cloud::SCHEMA_VERSION;

    fn capability(expires_at: Option<&str>) -> Capability {
        Capability {
            schema_version: SCHEMA_VERSION,
            id: "cap-test".to_string(),
            scope: CapabilityScope::All,
            wrapped_payload: Vec::new(),
            ephemeral_public: [0; 32],
            created_at: "2026-01-01T00:00:00Z".to_string(),
            expires_at: expires_at.map(str::to_string),
            revision: 1,
        }
    }

    #[test]
    fn expires_and_active_capabilities_are_distinguished() {
        assert!(ensure_capability_active(&capability(Some("2099-01-01T00:00:00Z"))).is_ok());
        assert!(ensure_capability_active(&capability(None)).is_ok());
        assert!(ensure_capability_active(&capability(Some("2000-01-01T00:00:00Z"))).is_err());
        assert!(ensure_capability_active(&capability(Some("not-a-date"))).is_err());
    }
}
