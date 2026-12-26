//! Canonical session ↔ provider-native identity links.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::session::{NativeLink, SessionId};

/// Create or replace the link for one (session, provider).
///
/// # Errors
///
/// Returns an error when the native id is already linked to another session.
pub fn upsert(conn: &Connection, link: &NativeLink) -> Result<()> {
    let rows: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM sessions_native
                 WHERE global_id = ?1 OR session_id = ?1 LIMIT 2",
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

/// Create the link only when the row has no link for that provider yet.
pub(crate) fn insert_ignore_in_tx(
    tx: &Transaction<'_>,
    session_row: i64,
    link: &NativeLink,
) -> Result<()> {
    tx.execute(
        "INSERT INTO native_links (session_row, provider, native_id, path, updated_at)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT DO NOTHING",
        params![session_row, link.provider, link.native_id, link.path],
    )
    .context("failed to create the native session link")?;
    Ok(())
}

fn write_link(conn: &Connection, session_row: i64, link: &NativeLink) -> Result<()> {
    conn.execute(
        "INSERT INTO native_links (session_row, provider, native_id, path, updated_at)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(session_row, provider) DO UPDATE SET
             native_id = excluded.native_id,
             path = excluded.path,
             updated_at = excluded.updated_at",
        params![session_row, link.provider, link.native_id, link.path,],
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
        "SELECT s.global_id, n.provider, n.native_id, n.path
         FROM native_links n JOIN sessions_native s ON s.id = n.session_row
         WHERE (s.global_id = ?1 OR s.session_id = ?1) AND n.provider = ?2",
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
            "SELECT s.global_id FROM native_links n JOIN sessions_native s ON s.id = n.session_row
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
                "INSERT INTO sessions (provider, global_id, source_path)
                 VALUES ('claude', ?1, ?2)",
                params![id.as_str(), format!("<{}>", id.as_str())],
            )
            .unwrap();
        }
        let link = NativeLink {
            session_id: session.clone(),
            provider: "claude".into(),
            native_id: "abc".into(),
            path: Some("/tmp/abc.jsonl".into()),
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
            },
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("UNIQUE"));
    }
}
