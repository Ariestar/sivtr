//! Share domain: local registry, hosted links, attached devices, and the
//! service boundary used by the CLI and daemon.

pub mod attached;
pub mod hosted;
mod random;
pub mod registry;
pub mod service;

pub use attached::*;
pub use hosted::*;
pub(crate) use random::{random_id, random_token};
pub use registry::*;
pub use service::*;
