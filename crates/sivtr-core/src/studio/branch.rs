//! Resolve archive references and materialize derived branches.

use super::{edit::Item, store};
use crate::archive::{session_crud, session_store, SessionOrigin};
use crate::record::{MessageRole, WorkRecord, WorkRef};
use crate::session::{project, Session, SessionEvent, SessionId};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn selection(conn: &Connection, refs: &[WorkRef]) -> Result<String> {
    ensure!(!refs.is_empty(), "empty selection");
    let items = session_store::read_snapshot(conn, || {
        let mut sources = BTreeMap::new();
        let mut items = Vec::with_capacity(refs.len());
        for anchor in refs {
            ensure!(anchor.is_local(), "cannot capture mounted records");
            let source = anchor.session();
            if !sources.contains_key(source) {
                let session = session_store::load_in_snapshot(conn, &SessionId::new(source)?)?
                    .context("missing selected session")?;
                ensure!(
                    session.id.as_str() == source,
                    "a canonical reference is required"
                );
                let row = session_store::SessionQuery::parse(source)?
                    .resolve_row(conn)?
                    .context("missing selected session")?;
                let revision = store::snapshot_revision(conn, row, &session.body)?;
                sources.insert(source, (revision, project(&session)?));
            }
            let (revision, records) = &sources[source];
            let mut record = records
                .iter()
                .find(|r| r.work_ref.index() == anchor.index())
                .context("missing selected record")?
                .clone();
            record.work_ref = anchor.clone();
            if anchor.part().is_some() {
                let part = record
                    .part_for_at(anchor.at)
                    .context("missing selected part")?
                    .clone();
                record.parts = vec![part];
                record.title.clear();
                record.cwd = None;
                record.session.path = None;
            }
            items.push(Item {
                source: source.into(),
                revision: revision.clone(),
                index: anchor.index() as u64,
                kind: "record".into(),
                record_ref: Some(anchor.to_string()),
                value: serde_json::to_value(record)?,
            });
        }
        Ok(items)
    })?;
    store::save(conn, &items)
}

fn branch_target(session: &Session) -> super::drive::policy::Target {
    super::drive::policy::Target {
        canonical_id: crate::record::global_session_id_for(&session.provider, session.id.as_str()),
        provider: session.provider.clone(),
        session_id: session.id.to_string(),
        local: true,
        offloaded: false,
    }
}

/// Studio actions must not implicitly upload a new branch (including one assembled
/// from a local-only or mounted source). Reserve its policy before it becomes visible.
pub(super) fn reserve_local(
    conn: &Connection,
    session: &Session,
) -> Result<super::drive::policy::Target> {
    let target = branch_target(session);
    super::drive::policy::reserve_local(conn, &target)?;
    Ok(target)
}

fn rollback_failed_fork(
    conn: &Connection,
    child: Option<&SessionId>,
    target: &super::drive::policy::Target,
) -> Result<()> {
    if let Some(child) = child {
        session_crud::delete(conn, child, session_crud::DeleteScope::Archive)
            .context("remove partially created fork session")?;
    }
    super::drive::policy::release_reserved(conn, target).context("remove fork policy reservation")
}

pub(super) fn fork(conn: &Connection, revision: &str) -> Result<Value> {
    let items = store::items(conn, revision)?;
    let sources: BTreeSet<_> = items.iter().map(|i| i.source.as_str()).collect();
    let mut events = vec![];
    let mut blobs = BTreeMap::new();
    for (pos, item) in items.iter().enumerate() {
        let event = if item.kind == "record" {
            let record: WorkRecord =
                serde_json::from_value(item.value.clone()).context("invalid derived record")?;
            SessionEvent::Message {
                role: MessageRole::User,
                text: format!("[Quoted record {}]\n{}", pos + 1, record.combined_text()),
                at: None,
            }
        } else {
            serde_json::from_value(item.value.clone())
                .context("invalid derived event; cannot materialize branch")?
        };
        if let SessionEvent::Attachment { hash, bytes, .. } = &event {
            let data = store::blob(conn, hash)?;
            ensure!(data.len() as u64 == *bytes, "attachment length mismatch");
            blobs.insert(hash.clone(), data);
        }
        events.push(event);
    }
    let mut branch = Session::from_events(SessionId::now_v7(), "acp", events);
    branch.attachments = blobs;
    let target = reserve_local(conn, &branch)?;
    let mut child = None;
    let outcome = (|| -> Result<Value> {
        let ingested = session_store::ingest(conn, &branch, None, SessionOrigin::ArchiveFork)?;
        child = Some(ingested.clone());
        if let Some(parent) = sources.first().filter(|_| sources.len() == 1) {
            session_crud::set_lineage(conn, &ingested, &SessionId::new(*parent)?, "fork")?;
        }
        conn.execute(
            "INSERT INTO studio.branches(session,revision) VALUES (?1,?2)",
            params![ingested.as_str(), revision],
        )
        .context("record branch provenance")?;
        Ok(
            json!({"session_id":ingested.as_str(),"revision":revision,"sources":sources,"native":false}),
        )
    })();
    match outcome {
        Ok(value) => Ok(value),
        Err(error) => match rollback_failed_fork(conn, child.as_ref(), &target) {
            Ok(()) => Err(error),
            Err(cleanup) => Err(error.context(format!("fork rollback failed: {cleanup:#}"))),
        },
    }
}

pub(super) fn inspect(conn: &Connection, revision: &str) -> Result<Value> {
    let items = store::items(conn, revision)?;
    let mut stmt=conn.prepare("SELECT 'view',name FROM studio.heads JOIN studio.timeline USING(name,position) WHERE revision=?1 UNION ALL SELECT 'checkpoint',name FROM studio.checkpoints WHERE revision=?1 UNION ALL SELECT 'branch',session FROM studio.branches WHERE revision=?1")?;
    let references = stmt
        .query_map([revision], |r| {
            Ok(json!({"kind":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut size = 0;
    let mut origins = vec![];
    for item in &items {
        let bytes = serde_json::to_vec(&item.value)?.len();
        size += bytes;
        origins.push(json!({"source":item.source,"revision":item.revision,"index":item.index,"kind":item.kind,"bytes":bytes,"attachment":item.value.get("hash")}));
    }
    Ok(
        json!({"revision":revision,"references":references,"origins":origins,"bytes":size,"marks":super::marks(conn,revision)?}),
    )
}
