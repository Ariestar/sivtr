//! One share creation path for CLI and web adapters.

use anyhow::Result;

use sivtr_core::cloud::{CapabilityScope, ShareSelection};
use sivtr_core::record::WorkRef;
use sivtr_core::share::{self, HostedShare};

use sivtr_cloud::CloudRuntime;

pub enum SelectionInput {
    Scope(CapabilityScope),
    Anchors(Vec<WorkRef>),
}

pub enum Delivery {
    Hosted,
    Device(String),
}

pub enum Created {
    Hosted(HostedShare),
    Device(String),
}

pub fn create(
    selection: SelectionInput,
    delivery: Delivery,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
    id: Option<String>,
) -> Result<Created> {
    let conn = sivtr_core::archive::open()?;
    match (selection, delivery) {
        (SelectionInput::Scope(scope), Delivery::Hosted) => {
            let selection = ShareSelection::from_scope(&conn, &scope)?;
            Ok(Created::Hosted(share::create_hosted_share(
                &selection, expires_at, id,
            )?))
        }
        (SelectionInput::Anchors(anchors), Delivery::Hosted) => {
            let selection = ShareSelection::from_anchors(&conn, &anchors)?;
            Ok(Created::Hosted(share::create_hosted_share(
                &selection, expires_at, id,
            )?))
        }
        (SelectionInput::Scope(scope), Delivery::Device(recipient)) => {
            let runtime = CloudRuntime::with_overrides(None, None)?;
            let id = runtime.create_device_share(&recipient, scope, id.as_deref(), expires_at)?;
            Ok(Created::Device(id))
        }
        (SelectionInput::Anchors(anchors), Delivery::Device(recipient)) => {
            let runtime = CloudRuntime::with_overrides(None, None)?;
            let id = runtime.create_device_selection_share(
                &recipient,
                &anchors,
                id.as_deref(),
                expires_at,
            )?;
            Ok(Created::Device(id))
        }
    }
}
