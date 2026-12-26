pub mod group;
pub mod mounts;
pub mod origin;
pub mod peer;
pub mod serve;
pub(crate) mod share;
pub mod workspace;

// `sivtr remote` command lives in mounts.rs so the domain module can be `commands::remote`.
pub use mounts::execute;
