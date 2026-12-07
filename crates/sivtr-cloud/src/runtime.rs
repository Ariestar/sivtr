//! One place to resolve cloud settings, build the backend, and run library
//! operations for CLI, daemon, and web adapters.

use anyhow::{ensure, Context, Result};

use sivtr_core::cloud::{
    self, CloudBackend, CloudSettings, GcReport, RetentionReport, SyncNowReport, SyncStatusView,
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

    pub fn library_key(&self) -> Result<[u8; 32]> {
        cloud::load_library_key(&self.settings.key_file)
    }

    pub fn init(&self) -> Result<()> {
        cloud::init(&self.settings, self.backend(), &cloud::device_id()?)
    }

    pub fn create_device_share(
        &self,
        recipient: &str,
        scope: cloud::CapabilityScope,
        id: Option<&str>,
        expires_at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<String> {
        let key = self.library_key()?;
        sivtr_core::share::create_device_share(
            self.backend(),
            &key,
            recipient,
            scope,
            id,
            expires_at,
        )
    }

    pub fn create_device_selection_share(
        &self,
        recipient: &str,
        anchors: &[sivtr_core::record::WorkRef],
        id: Option<&str>,
        expires_at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<String> {
        sivtr_core::share::create_device_selection_share(
            &self.settings,
            self.backend(),
            recipient,
            anchors,
            id,
            expires_at,
        )
    }

    pub fn attach_capability(
        &self,
        capability_id: &str,
        key_file: Option<&std::path::Path>,
    ) -> Result<cloud::SyncPullReport> {
        let path = sivtr_core::share::recipient_key_path(key_file);
        ensure!(
            path.exists(),
            "recipient key is missing; run `sivtr share register` first"
        );
        let secret = cloud::load_recipient_key(&path)?;
        let conn = sivtr_core::archive::open()?;
        sivtr_core::share::attach_capability(
            &conn,
            self.backend(),
            &self.settings.remote,
            capability_id,
            &secret,
        )
    }

    pub fn sync_now(&self, prune: bool) -> Result<SyncNowReport> {
        cloud::ensure_write_format(&self.settings)?;
        let key = self.library_key()?;
        let mut conn = sivtr_core::archive::open()?;
        let attached = sivtr_core::share::attached::load_sessions()?;
        let report = cloud::sync_now(
            &mut conn,
            self.backend(),
            &key,
            &cloud::device_id()?,
            &attached,
            prune,
        )?;
        sivtr_core::cloud::audit::record_best_effort(
            "sync.now",
            &self.settings.remote,
            Some(format!(
                "pushed {} / pulled {}",
                report.pushed.sessions_written, report.pulled.sessions_added
            )),
        );
        Ok(report)
    }

    pub fn sync_status(&self) -> Result<SyncStatusView> {
        let key = self.library_key()?;
        let conn = sivtr_core::archive::open()?;
        Ok(SyncStatusView {
            remote: self.settings.remote.clone(),
            status: cloud::sync_status(&conn, self.backend(), &key)?,
            auto_sync: cloud::auto_sync_status(&conn)?,
        })
    }

    pub fn gc(&self, grace_hours: u64, dry_run: bool) -> Result<GcReport> {
        let key = self.library_key()?;
        let report = cloud::gc(self.backend(), &key, grace_hours, dry_run)?;
        sivtr_core::cloud::audit::record_best_effort(
            "sync.gc",
            &self.settings.remote,
            Some(format!("deleted {} objects", report.deleted)),
        );
        Ok(report)
    }

    pub fn refresh_share(&self, id: &str) -> Result<sivtr_core::share::RefreshReport> {
        let record = sivtr_core::share::ShareStore::open()
            .get(id)?
            .with_context(|| format!("share `{id}` is not recorded on this device"))?;
        let key = match record.kind {
            sivtr_core::share::ShareKind::Device => Some(self.library_key()?),
            sivtr_core::share::ShareKind::Hosted => None,
        };
        sivtr_core::share::refresh_share(&record, Some(self.backend()), key.as_ref())
    }

    pub fn refresh_live_shares(&self) -> Result<sivtr_core::share::RefreshAllReport> {
        let key = self.library_key().ok();
        sivtr_core::share::refresh_live_shares(Some(self.backend()), key.as_ref())
    }

    pub fn offload(&self, days: u64, apply: bool) -> Result<RetentionReport> {
        cloud::offload_older_than_days(&self.settings, self.backend(), days, apply)
    }

    pub fn delete_session(&self, provider: &str, session_id: &str) -> Result<bool> {
        cloud::ensure_write_format(&self.settings)?;
        let key = self.library_key()?;
        let conn = sivtr_core::archive::open()?;
        let removed =
            cloud::delete_remote_session(&conn, self.backend(), &key, provider, session_id)?;
        if removed {
            sivtr_core::cloud::audit::record_best_effort(
                "sync.delete",
                &format!("{provider}/{session_id}"),
                None,
            );
        }
        Ok(removed)
    }

    pub fn take_remote_session(
        &self,
        provider: &str,
        session_id: &str,
    ) -> Result<cloud::SyncPullReport> {
        let key = self.library_key()?;
        let conn = sivtr_core::archive::open()?;
        let report = cloud::take_remote_session(&conn, self.backend(), &key, provider, session_id)?;
        sivtr_core::archive::store::clear_offloaded(&conn, provider, session_id)?;
        sivtr_core::cloud::audit::record_best_effort(
            "sync.resolve",
            &format!("{provider}/{session_id}"),
            Some("take-remote".to_string()),
        );
        Ok(report)
    }
}
