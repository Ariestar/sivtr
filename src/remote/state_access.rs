use anyhow::Result;
use rusqlite::Connection;

/// The daemon-owned archive handle used by daemon state modules.
pub fn open_archive() -> Result<Connection> {
    sivtr_core::archive::open()
}
