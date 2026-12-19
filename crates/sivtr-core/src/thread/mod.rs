//! Thread model: the root product object. A Space owns Threads; a Thread points
//! at an immutable head Version; a Version orders immutable Turns. Runtime
//! bindings are node-local and never replicated.

pub mod binding;
pub mod execute;
pub mod migrate;
pub mod model;
pub mod ops;
pub mod resolve;
pub mod search;
pub mod share;
pub mod store;
pub mod sync;

#[cfg(test)]
mod tests;

pub use binding::{
    bind, continue_plan_json, continue_with_driver, create_live_with_driver, plan_continue, unbind,
    AcpClientDriver, AcpDriver, ContinueMode, ContinuePlan,
};
pub use execute::{error_json, execute};
pub use migrate::{migrate_all, MigrationReport};
pub use model::*;
pub use ops::resolve_legacy_ref;
pub use resolve::{all_head_records, materialize_version_revision, records_for_ref};
pub use search::search;
pub use store::init;

/// Rewrite local legacy capture refs in a WorkSet to their canonical Thread refs.
pub fn map_workset_refs(set: &mut crate::workset::WorkSet) -> anyhow::Result<()> {
    let needs = set
        .anchors()
        .iter()
        .any(|anchor| anchor.is_local() && anchor.path.thread_parts().is_none());
    if !needs {
        return Ok(());
    }
    let conn = crate::archive::open()?;
    migrate::migrate_all(&conn)?;
    set.rewrite_refs(|reference| {
        if !reference.is_local() || reference.path.thread_parts().is_some() {
            return Ok(None);
        }
        if let Some(mapped) = ops::map_legacy_ref(&conn, reference)? {
            return Ok(Some(mapped));
        }
        Err(model::error(
            model::ThreadErrorCode::NotFound,
            format!("legacy ref `{reference}` has no Thread mapping"),
        ))
    })
}

/// Map one legacy capture ref to its Thread ref when a migration mapping exists.
pub fn map_legacy_ref(
    conn: &rusqlite::Connection,
    reference: &crate::record::WorkRef,
) -> anyhow::Result<Option<crate::record::WorkRef>> {
    ops::map_legacy_ref(conn, reference)
}
