//! Web read models served by the daemon.
//!
//! The queries live in `sivtr-core::archive::web`; this module only opens the
//! archive read-only and adapts the results to the local wire protocol.

use std::time::Duration;

use anyhow::{Context, Result};
use base64::Engine;
use rusqlite::{Connection, OpenFlags};
use sivtr_core::archive::schema::db_path;

use super::protocol::{WebLibraryStats, WebRecordBlob, WebSessionRecords, WebSessionRow};

fn open_read_only() -> Result<Option<Connection>> {
    let path = db_path();
    if !path.exists() {
        return Ok(None);
    }
    let connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Failed to open archive {}", path.display()))?;
    connection.busy_timeout(Duration::from_secs(5))?;
    Ok(Some(connection))
}

pub fn stats() -> Result<WebLibraryStats> {
    let Some(connection) = open_read_only()? else {
        return Ok(WebLibraryStats::default());
    };
    sivtr_core::archive::web::stats(&connection)
}

pub fn sessions() -> Result<Vec<WebSessionRow>> {
    let Some(connection) = open_read_only()? else {
        return Ok(Vec::new());
    };
    sivtr_core::archive::web::sessions(&connection)
}

/// Inline attachments for one session, served separately from record pages.
pub fn attachments(provider: &str, session_id: &str) -> Result<serde_json::Value> {
    let Some(connection) = open_read_only()? else {
        return Ok(serde_json::json!([]));
    };
    let attachments = sivtr_core::archive::web::attachments(&connection, provider, session_id)?
        .unwrap_or_default();
    Ok(serde_json::to_value(attachments)?)
}

pub fn session_records(
    provider: &str,
    session_id: &str,
    offset: u32,
    limit: u32,
) -> Result<Option<WebSessionRecords>> {
    let Some(connection) = open_read_only()? else {
        return Ok(None);
    };
    let Some(page) = sivtr_core::archive::web::session_records(
        &connection,
        provider,
        session_id,
        offset,
        limit,
    )?
    else {
        return Ok(None);
    };
    let records = page
        .records
        .into_iter()
        .map(|row| WebRecordBlob {
            idx: row.idx,
            blob_base64: base64::engine::general_purpose::STANDARD.encode(row.blob),
        })
        .collect();
    Ok(Some(WebSessionRecords {
        total: page.total,
        records,
    }))
}
