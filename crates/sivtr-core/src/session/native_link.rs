//! Canonical session ↔ provider-native identity links.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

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
    let rows: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM sessions
                 WHERE session_id = ?1 OR canonical_id = ?1 LIMIT 2",
            )
            .context("failed to prepare the native session link owner")?;
        let rows = stmt
            .query_map([link.session_id.as_str()], |row| row.get(0))
            .context("failed to resolve the native session link owner")?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("failed to resolve the native session link owner")?
    };
    if rows.len() > 1 {
        anyhow::bail!(
            "session `{}` is ambiguous across providers",
            link.session_id.as_str()
        );
    }
    let session_row = rows
        .into_iter()
        .next()
        .with_context(|| format!("session `{}` is not archived", link.session_id.as_str()))?;
    write_link(conn, session_row, link)
}

pub(crate) fn upsert_in_tx(
    tx: &Transaction<'_>,
    session_row: i64,
    link: &NativeLink,
) -> Result<()> {
    write_link(tx, session_row, link)
}

fn write_link(conn: &Connection, session_row: i64, link: &NativeLink) -> Result<()> {
    conn.execute(
        "INSERT INTO native_links (session_row, provider, native_id, path, content_hash, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(session_row, provider) DO UPDATE SET
             native_id = excluded.native_id,
             path = excluded.path,
             content_hash = excluded.content_hash,
             updated_at = excluded.updated_at",
        params![
            session_row,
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
        "SELECT s.session_id, n.provider, n.native_id, n.path, n.content_hash
         FROM native_links n JOIN sessions s ON s.id = n.session_row
         WHERE s.session_id = ?1 AND n.provider = ?2",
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
            "SELECT s.session_id FROM native_links n JOIN sessions s ON s.id = n.session_row
             WHERE n.provider = ?1 AND n.native_id = ?2",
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
        let other = SessionId::new("0190f000-0000-7000-8000-000000000002").unwrap();
        for id in [&session, &other] {
            conn.execute(
                "INSERT INTO sessions (provider, session_id, source_path, global_id)
                 VALUES ('claude', ?1, ?3, ?2)",
                params![
                    id.as_str(),
                    crate::record::global_session_id(
                        Some(&crate::agents::AgentProvider::Claude),
                        id.as_str()
                    ),
                    format!("<{}>", id.as_str()),
                ],
            )
            .unwrap();
        }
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
