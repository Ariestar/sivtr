//! One place to resolve cloud settings, build the backend, and run library
//! operations for CLI, daemon, and web adapters.

use anyhow::Result;

use sivtr_core::cloud::{
    self, CloudBackend, CloudSettings, GcReport, SyncNowReport, SyncStatusView,
};

use crate::backend_for_settings;

pub struct CloudRuntime {
    pub settings: CloudSettings,
    backend: Box<dyn CloudBackend>,
}

impl CloudRuntime {
    pub fn new(settings: CloudSettings) -> Result<Self> {
        let backend = backend_for_settings(&settings)?;
        Ok(Self { settings, backend })
    }

    pub fn with_overrides(remote: Option<&str>, key_file: Option<&str>) -> Result<Self> {
        Self::new(cloud::settings_with_overrides(remote, key_file)?)
    }

    pub fn optional(remote: Option<&str>, key_file: Option<&str>) -> Result<Option<Self>> {
        let Some(settings) = cloud::settings_with_optional_overrides(remote, key_file)? else {
            return Ok(None);
        };
        Self::new(settings).map(Some)
    }

    pub fn for_share(remote: Option<&str>) -> Result<Self> {
        Self::new(cloud::settings_for_share(remote)?)
    }

    pub fn backend(&self) -> &dyn CloudBackend {
        self.backend.as_ref()
    }

    pub fn sync_now(&self, prune: bool) -> Result<SyncNowReport> {
        cloud::sync_now_with_settings(&self.settings, self.backend(), prune)
    }

    pub fn sync_status(&self) -> Result<SyncStatusView> {
        cloud::sync_status_with_settings(&self.settings, self.backend())
    }

    pub fn gc(&self, grace_hours: u64, dry_run: bool) -> Result<GcReport> {
        cloud::gc_with_settings(&self.settings, self.backend(), grace_hours, dry_run)
    }
}
