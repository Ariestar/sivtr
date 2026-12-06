//! Cloud backend readiness probe and capacity report.

use anyhow::{ensure, Context, Result};
use serde::Serialize;

use super::{CloudBackend, CloudObject};

#[derive(Debug, Clone, Serialize)]
pub struct BackendProbe {
    pub objects: usize,
    pub stored_bytes: u64,
    pub write_ok: bool,
    pub read_ok: bool,
    pub delete_ok: bool,
}

/// Round-trip a tiny object under `_sivtr/probe-*`, then report object count
/// and stored bytes under the backend prefix. This is deliberately explicit:
/// callers run it from `sync doctor` or `sync init`, not on every status poll.
pub fn probe_backend(backend: &dyn CloudBackend) -> Result<BackendProbe> {
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).context("OS random source unavailable")?;
    let suffix: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let key = format!("_sivtr/probe-{suffix}");
    let payload = b"sivtr cloud probe".as_slice();

    backend
        .put(&key, payload)
        .with_context(|| format!("cloud backend refused write probe {key}"))?;
    let read = match backend
        .get(&key)
        .with_context(|| format!("cloud backend failed read probe {key}"))
    {
        Ok(Some(bytes)) if bytes == payload => bytes,
        Ok(Some(_)) => {
            return probe_failure(
                backend,
                &key,
                anyhow::anyhow!("cloud backend returned different probe bytes"),
            )
        }
        Ok(None) => {
            return probe_failure(
                backend,
                &key,
                anyhow::anyhow!("cloud backend lost write probe {key}"),
            )
        }
        Err(error) => return probe_failure(backend, &key, error),
    };
    debug_assert_eq!(read, payload);

    backend
        .delete(&key)
        .with_context(|| format!("cloud backend refused delete probe {key}"))?;
    ensure!(
        backend
            .get(&key)
            .with_context(|| format!("cloud backend failed delete check for {key}"))?
            .is_none(),
        "cloud backend still returns the deleted probe object"
    );

    let objects: Vec<CloudObject> = backend
        .list("")
        .context("cloud backend failed to list objects for the capacity report")?;
    Ok(BackendProbe {
        objects: objects.len(),
        stored_bytes: objects.iter().map(|object| object.size).sum(),
        write_ok: true,
        read_ok: true,
        delete_ok: true,
    })
}

/// Remove a probe object after a failed validation, preserving the original
/// error and surfacing a cleanup failure instead of hiding it.
fn probe_failure(
    backend: &dyn CloudBackend,
    key: &str,
    error: anyhow::Error,
) -> Result<BackendProbe> {
    match backend.delete(key) {
        Ok(()) => Err(error),
        Err(cleanup) => {
            Err(error.context(format!("probe cleanup also failed for {key}: {cleanup:#}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::LocalDirBackend;

    #[test]
    fn probe_round_trips_and_reports_capacity() {
        let directory = tempfile::tempdir().expect("create temporary backend");
        let backend = LocalDirBackend::new(directory.path().to_path_buf());
        backend.put("sessions/a", b"12345").expect("seed object");
        let probe = probe_backend(&backend).expect("probe backend");
        assert!(probe.write_ok && probe.read_ok && probe.delete_ok);
        assert_eq!(probe.objects, 1);
        assert_eq!(probe.stored_bytes, 5);
    }
}
