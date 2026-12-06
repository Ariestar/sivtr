//! Read-only cloud catalog views for browsing and search before hydration.

use std::collections::HashSet;

use anyhow::Result;
use serde::Serialize;

use super::{load_library_key, read_catalog, CloudBackend, CloudSettings};

#[derive(Debug, Clone, Serialize)]
pub struct CatalogSession {
    pub provider: String,
    pub session_id: String,
    pub title: Option<String>,
    pub project: String,
    pub cwd: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub record_count: usize,
    pub chunks: usize,
    pub stored_bytes: u64,
    /// `local`, `cloud`, or `offloaded`.
    pub state: &'static str,
}

/// Browse the remote catalog without downloading session bodies. `query`
/// matches provider, session id, title, project, and preview.
pub fn catalog_sessions(
    settings: &CloudSettings,
    backend: &dyn CloudBackend,
    query: Option<&str>,
    limit: usize,
) -> Result<Vec<CatalogSession>> {
    let key = load_library_key(&settings.key_file)?;
    let catalog = read_catalog(backend, &key)?;
    let conn = crate::archive::open()?;
    let local: HashSet<(String, String)> =
        crate::archive::store::list_session_rows(&conn, None, None, None)?
            .into_iter()
            .map(|row| (row.provider, row.session_id))
            .collect();
    let offloaded = crate::archive::store::offloaded_keys(&conn, None)?;
    let needle = query
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(str::to_ascii_lowercase);

    let mut sessions: Vec<CatalogSession> = catalog
        .sessions
        .into_iter()
        .filter(|entry| {
            let Some(needle) = &needle else {
                return true;
            };
            entry.provider.to_ascii_lowercase().contains(needle)
                || entry.session_id.to_ascii_lowercase().contains(needle)
                || entry
                    .title
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains(needle)
                || entry.project.to_ascii_lowercase().contains(needle)
                || entry.preview.to_ascii_lowercase().contains(needle)
        })
        .map(|entry| {
            let map_key = (entry.provider.clone(), entry.session_id.clone());
            let state = if offloaded.contains(&map_key) {
                "offloaded"
            } else if local.contains(&map_key) {
                "local"
            } else {
                "cloud"
            };
            CatalogSession {
                provider: entry.provider,
                session_id: entry.session_id,
                title: entry.title,
                project: entry.project,
                cwd: entry.cwd,
                started_at: entry.started_at,
                ended_at: entry.ended_at,
                record_count: entry.record_count,
                chunks: entry.chunks.len(),
                stored_bytes: entry.chunks.iter().map(|chunk| chunk.bytes).sum(),
                state,
            }
        })
        .collect();
    sessions.sort_by(|left, right| {
        right
            .started_at
            .cmp(&left.started_at)
            .then_with(|| left.provider.cmp(&right.provider))
            .then_with(|| left.session_id.cmp(&right.session_id))
    });
    sessions.truncate(limit);
    Ok(sessions)
}
