//! One place to resolve cloud settings and build the backend for CLI, daemon
//! and web adapters. Thread replication and snapshot sharing live in
//! `sivtr-core`.

use anyhow::Result;

use sivtr_core::cloud::{self, CloudBackend, CloudSettings};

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

    pub fn library_key(&self) -> Result<[u8; 32]> {
        cloud::load_library_key(&self.settings.key_file)
    }

    pub fn init(&self) -> Result<()> {
        cloud::init(&self.settings, self.backend(), &cloud::device_id()?)
    }
}
