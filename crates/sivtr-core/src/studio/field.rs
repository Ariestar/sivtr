//! Disclosure placeholders written by explicit field hiding/encryption.
//!
//! The old Studio field command surface was removed; the disclosure projection
//! still recognizes these placeholders so a protected title is never rebuilt
//! from derived content.

/// Placeholder written by field hiding.
pub(crate) const HIDDEN: &str = "[hidden]";

/// Prefix that marks a string as an encrypted field envelope.
pub(crate) const ENVELOPE_PREFIX: &str = "sivtr-field-v1:";
