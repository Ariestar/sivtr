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
    bind, continue_plan_json, continue_with_driver, continue_with_driver_streaming,
    create_live_with_driver, create_live_with_driver_streaming, plan_continue, unbind,
    AcpClientDriver, AcpDriver, ContinueMode, ContinuePlan,
};
pub use execute::{continue_streaming, error_json, execute};
pub use migrate::{migrate_all, migrate_once, MigrationReport};
pub use model::*;
pub use resolve::{all_head_records, query_records, records_for_ref};
pub use search::search;
pub use store::init;
