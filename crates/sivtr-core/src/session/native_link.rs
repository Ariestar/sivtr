//! Provider-native identity link value.

use super::SessionId;

/// One provider-native copy of a canonical session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeLink {
    pub session_id: SessionId,
    pub provider: String,
    pub native_id: String,
    pub path: Option<String>,
}
