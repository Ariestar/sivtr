//! Cloud object storage transport.
//!
//! `sivtr-cloud` owns the S3-compatible backend and its OS-keychain
//! credentials. It depends on `sivtr-core` for the `CloudBackend` trait and
//! settings model, but never on the CLI or daemon.

mod backend;
mod credentials;
mod runtime;
mod settings;

pub use backend::{backend_for_remote, backend_for_settings, normalize_remote};
pub use credentials::{
    web_credentials_delete, web_credentials_set, web_credentials_status, StoredCredentials,
};
pub use runtime::CloudRuntime;
pub use settings::settings_for_init;
