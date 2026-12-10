//! Canonical session ↔ provider-native identity links.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use super::SessionId;

/// One provider-native copy of a canonical session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeLink {
    pub session_id: SessionId,
    pub provider: String,
    pub native_id: String,
    pub path: Option<String>,
    pub content_hash: String,
}

/// Create or replace the link for one (session, provider).
///
/// # Errors
///
/// Returns an error when the native id is already linked to another session.
pub fn upsert(conn: &Connection, link: &NativeLink) -> Result<()> {
    conn.execute(
        "INSERT INTO native_links (session_id, provider, native_id, path, content_hash)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(session_id, provider) DO UPDATE SET
             native_id = excluded.native_id,
             path = excluded.path,
             content_hash = excluded.content_hash",
        params![
            link.session_id.as_str(),
            link.provider,
            link.native_id,
            link.path,
            link.content_hash,
        ],
    )
    .context("failed to store the native session link")?;
    Ok(())
}

/// The native link for one session and provider.
///
/// # Errors
///
/// Returns an error when the row cannot be read.
pub fn for_session(
    conn: &Connection,
    session_id: &SessionId,
    provider: &str,
) -> Result<Option<NativeLink>> {
    conn.query_row(
        "SELECT session_id, provider, native_id, path, content_hash
         FROM native_links WHERE session_id = ?1 AND provider = ?2",
        params![session_id.as_str(), provider],
        row,
    )
    .optional()
    .context("failed to read the native session link")
}

/// Resolve a provider-native id back to its canonical session.
///
/// # Errors
///
/// Returns an error when the row cannot be read.
pub fn session_for_native(
    conn: &Connection,
    provider: &str,
    native_id: &str,
) -> Result<Option<SessionId>> {
    let row: Option<String> = conn
        .query_row(
            "SELECT session_id FROM native_links WHERE provider = ?1 AND native_id = ?2",
            params![provider, native_id],
            |row| row.get(0),
        )
        .optional()
        .context("failed to resolve the native session id")?;
    row.map(SessionId::new).transpose()
}

fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<NativeLink> {
    Ok(NativeLink {
        session_id: SessionId::new(row.get::<_, String>(0)?).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
        })?,
        provider: row.get(1)?,
        native_id: row.get(2)?,
        path: row.get(3)?,
        content_hash: row.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_round_trip_and_reject_duplicate_native_ids() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let session = SessionId::new("0190f000-0000-7000-8000-000000000001").unwrap();
        let link = NativeLink {
            session_id: session.clone(),
            provider: "claude".into(),
            native_id: "abc".into(),
            path: Some("/tmp/abc.jsonl".into()),
            content_hash: "hash".into(),
        };
        upsert(&conn, &link).unwrap();
        assert_eq!(for_session(&conn, &session, "claude").unwrap(), Some(link));
        assert_eq!(
            session_for_native(&conn, "claude", "abc").unwrap(),
            Some(session.clone())
        );

        let other = SessionId::new("0190f000-0000-7000-8000-000000000002").unwrap();
        let error = upsert(
            &conn,
            &NativeLink {
                session_id: other,
                provider: "claude".into(),
                native_id: "abc".into(),
                path: None,
                content_hash: String::new(),
            },
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("UNIQUE"));
    }
}
