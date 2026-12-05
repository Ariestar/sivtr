//! Share domain: local registry, hosted links, attached devices, and the
//! service boundary used by the CLI and daemon.

pub mod attached;
pub mod hosted;
pub mod registry;
pub mod service;

pub use attached::*;
pub use hosted::*;
pub use registry::*;
pub use service::*;
