//! OS-keychain credentials for S3-compatible cloud remotes.

use anyhow::{ensure, Context, Result};
use keyring::Entry;
use serde::{Deserialize, Serialize};

const CREDENTIAL_SERVICE: &str = "sivtr-cloud";

#[derive(Debug, Serialize, Deserialize)]
pub struct StoredCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    #[serde(default)]
    pub session_token: Option<String>,
}

fn credential_entry(profile: &str) -> Result<Entry> {
    Entry::new(CREDENTIAL_SERVICE, profile)
        .with_context(|| format!("Failed to open OS keychain profile `{profile}`"))
}

pub(crate) fn load_credentials(profile: &str) -> Result<Option<StoredCredentials>> {
    match credential_entry(profile)?.get_password() {
        Ok(secret) => Ok(Some(
            serde_json::from_str(&secret).context("Stored cloud credentials are invalid")?,
        )),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => {
            Err(error).with_context(|| format!("Failed to read keychain profile `{profile}`"))
        }
    }
}

pub fn web_credentials_status(profile: &str) -> Result<bool> {
    Ok(load_credentials(profile)?.is_some())
}

pub fn web_credentials_set(
    profile: &str,
    access_key_id: &str,
    secret_access_key: &str,
    session_token: Option<&str>,
) -> Result<()> {
    ensure!(
        !access_key_id.trim().is_empty(),
        "access_key_id is required"
    );
    ensure!(
        !secret_access_key.trim().is_empty(),
        "secret_access_key is required"
    );
    let credentials = StoredCredentials {
        access_key_id: access_key_id.trim().to_string(),
        secret_access_key: secret_access_key.trim().to_string(),
        session_token: session_token
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
    };
    credential_entry(profile)?
        .set_password(&serde_json::to_string(&credentials)?)
        .with_context(|| format!("Failed to store keychain profile `{profile}`"))?;
    Ok(())
}

pub fn web_credentials_delete(profile: &str) -> Result<()> {
    match credential_entry(profile)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error).context("Failed to delete keychain profile"),
    }
}
