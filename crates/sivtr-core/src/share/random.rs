//! One random-id helper for hosted share ids, revoke tokens, and capabilities.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

pub(crate) fn random_id(prefix: &str) -> String {
    let mut data = [0_u8; 12];
    if getrandom::fill(&mut data).is_err() {
        return format!("{prefix}{}", uuid::Uuid::new_v4().simple());
    }
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(data))
}

pub(crate) fn random_token() -> String {
    random_id("")
}
