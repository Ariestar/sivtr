//! CLI adapter for explicit studio revision replicas.
//!
//! `studio::replica` resolves only a `file://` remote on its own; this adapter
//! owns the `sivtr-cloud` backend so S3-compatible remotes work too. It
//! forwards the request unchanged: the core validates every field and applies
//! the local-only, attachment-floor, confirmation, and revision-protection
//! rules. No identity, remote, or device value from the request is trusted.

use anyhow::{Context, Result};
use serde_json::Value;
use sivtr_core::cloud;
use sivtr_core::studio::replica::{self, ReplicaEnv};

/// Run one `replica_*` request against the configured cloud remote.
pub fn execute(conn: &rusqlite::Connection, request: Value) -> Result<Value> {
    let op = request["op"].as_str().context("missing operation")?;
    let settings = cloud::load_settings()?;
    if matches!(
        op,
        "drive_policy"
            | "drive_policy_set"
            | "drive_policies"
            | "drive_policy_rules"
            | "drive_policy_rule_set"
            | "drive_policy_rule_delete"
    ) || (op == "drive_status" && settings.is_none())
    {
        return sivtr_core::studio::execute(conn, request);
    }
    let settings =
        settings.context("cloud sync is not initialized; run `sivtr sync init` first")?;
    let backend = sivtr_cloud::backend_for_settings(&settings)
        .context("failed to open the configured cloud backend")?;
    let key = cloud::load_library_key(&settings.key_file)
        .context("failed to load the cloud library key")?;
    if op.starts_with("drive_") {
        return cloud::drive_with_conn(conn, &settings, backend.as_ref(), &key, request);
    }
    let env = ReplicaEnv {
        backend: backend.as_ref(),
        key,
        device_id: cloud::device_id()?,
        remote: settings.remote.clone(),
        include_attachments: settings.include_attachments,
    };
    replica::execute_with_env(conn, &env, request)
}
