use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::model::{
    AgentSession, AgentSessionMeta, SessionInfo, SessionListing, WorkspaceMatchTarget,
};

/// Bump when the listing cache layout or meta parsing changes.
const LISTING_CACHE_VERSION: u32 = 4;

/// Directory stamps are trusted only after the filesystem mtime granularity
/// window has passed, so a newly added file inside the same tick is not
/// hidden by a stale cached directory entry.
const DIR_STAMP_SETTLE_SECS: u64 = 3;

fn is_settled(mtime_secs: u64) -> bool {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|now| now.as_secs().saturating_sub(mtime_secs) >= DIR_STAMP_SETTLE_SECS)
        .unwrap_or(false)
}

/// A strong fingerprint for provider-specific auxiliary files (signed mtime, size, and content prefix hash).
/// Returns:
/// - `Some(None)` if the file does not exist (safely tracked as missing).
/// - `Some(Some((secs, nanos, size, hash)))` if the file exists and is stamped (preserving pre-epoch timestamps).
/// - `None` if the file exists but cannot be stamped (caller must treat as cache miss).
fn extra_file_stamp(path: &Path) -> Option<Option<(i64, u32, u64, u64)>> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Some(None),
        Err(_) => return None,
    };
    if !meta.is_file() {
        return None;
    }
    let time = meta.modified().ok()?;
    let (secs, nanos) = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(dur) => (dur.as_secs() as i64, dur.subsec_nanos()),
        Err(err) => {
            let dur = err.duration();
            (-(dur.as_secs() as i64), dur.subsec_nanos())
        }
    };
    // A settled mtime is reliable, so the content prefix only disambiguates
    // rewrites inside the filesystem's mtime granularity window.
    let content_hash = if meta.len() > 0 && !is_settled(secs as u64) {
        use std::hash::{DefaultHasher, Hasher};
        use std::io::Read;
        let mut file = std::fs::File::open(path).ok()?;
        let mut buf = [0u8; 4096];
        let n = file.read(&mut buf).ok()?;
        let mut hasher = DefaultHasher::new();
        hasher.write(&buf[..n]);
        hasher.finish()
    } else {
        0
    };
    Some(Some((secs, nanos, meta.len(), content_hash)))
}

/// One cached session file in a listing: fingerprint + parsed metadata.
#[derive(Clone, Serialize, Deserialize)]
struct ListingEntry {
    mtime_secs: u64,
    mtime_nanos: u32,
    size: u64,
    extra_stamps: Vec<Option<(i64, u32, u64, u64)>>,
    meta: AgentSessionMeta,
}

/// One cached directory: fingerprint + partition of its direct children.
#[derive(Clone, Serialize, Deserialize)]
struct DirEntry {
    mtime_secs: u64,
    mtime_nanos: u32,
    size: u64,
    subdirs: Vec<PathBuf>,
    session_files: Vec<PathBuf>,
}

/// Stamp-validated cache of a provider root's session listing.
///
/// Discovery re-validates every directory stamp on each call but only
/// re-walks directories whose stamp moved and only re-parses session files
/// whose own stamp moved, so steady-state discovery is a stat sweep instead
/// of a walk + read of the session tree.
#[derive(Serialize, Deserialize)]
struct ListingCache {
    version: u32,
    dirs: HashMap<PathBuf, DirEntry>,
    entries: HashMap<PathBuf, ListingEntry>,
}

impl Default for ListingCache {
    fn default() -> Self {
        ListingCache {
            version: LISTING_CACHE_VERSION,
            dirs: HashMap::new(),
            entries: HashMap::new(),
        }
    }
}

pub fn list_recent_jsonl_sessions(
    provider: &str,
    root: &Path,
    cwd: Option<&Path>,
    parse_meta: impl Fn(&Path) -> Result<AgentSessionMeta>,
) -> Result<Vec<SessionInfo>> {
    Ok(list_recent_jsonl_sessions_outcome(provider, root, cwd, parse_meta)?.0)
}

/// Listing plus per-file metadata failures, for sync callers that must keep
/// the archive intact when a file cannot be read.
pub fn list_recent_jsonl_sessions_outcome(
    provider: &str,
    root: &Path,
    cwd: Option<&Path>,
    parse_meta: impl Fn(&Path) -> Result<AgentSessionMeta>,
) -> Result<SessionListing> {
    collect_recent_sessions(
        provider,
        root,
        cwd,
        is_jsonl_leaf,
        |_| Vec::new(),
        parse_meta,
    )
}

/// Like [`list_recent_jsonl_sessions`], with a provider-supplied leaf
/// predicate: true for a direct child that is one session. Used by dsh
/// (`.jsonl.zstd` logs) and Grok (session directories).
///
/// `extra_stamp_paths` names provider-specific auxiliary files whose changes
/// must invalidate the cached metadata of a session leaf.
pub fn list_sessions_matching(
    provider: &str,
    root: &Path,
    cwd: Option<&Path>,
    is_session_leaf: impl Fn(&Path, bool) -> bool,
    extra_stamp_paths: impl Fn(&Path) -> Vec<PathBuf>,
    parse_meta: impl Fn(&Path) -> Result<AgentSessionMeta>,
) -> Result<Vec<SessionInfo>> {
    Ok(list_sessions_matching_outcome(
        provider,
        root,
        cwd,
        is_session_leaf,
        extra_stamp_paths,
        parse_meta,
    )?
    .0)
}

pub fn list_sessions_matching_outcome(
    provider: &str,
    root: &Path,
    cwd: Option<&Path>,
    is_session_leaf: impl Fn(&Path, bool) -> bool,
    extra_stamp_paths: impl Fn(&Path) -> Vec<PathBuf>,
    parse_meta: impl Fn(&Path) -> Result<AgentSessionMeta>,
) -> Result<SessionListing> {
    collect_recent_sessions(
        provider,
        root,
        cwd,
        is_session_leaf,
        extra_stamp_paths,
        parse_meta,
    )
}

/// Walk a chat-recording tmp root: `<tmp>/<project>*/chats/*.json[l]`.
///
/// Shared by Gemini CLI and Qwen Code, which both store one session per
/// file directly under a per-project `chats/` directory inside `tmp/`.
/// Subagent files nested one level deeper under `chats/<parent>/` are
/// skipped, matching what each tool's own session picker shows.
pub fn list_chat_recording_sessions(
    provider: &str,
    tmp_root: &Path,
    cwd: Option<&Path>,
    parse_meta: impl Fn(&Path) -> Result<AgentSessionMeta>,
) -> Result<Vec<SessionInfo>> {
    Ok(list_chat_recording_sessions_outcome(provider, tmp_root, cwd, parse_meta)?.0)
}

pub fn list_chat_recording_sessions_outcome(
    provider: &str,
    tmp_root: &Path,
    cwd: Option<&Path>,
    parse_meta: impl Fn(&Path) -> Result<AgentSessionMeta>,
) -> Result<SessionListing> {
    collect_recent_sessions(
        provider,
        tmp_root,
        cwd,
        is_chat_recording_leaf,
        |_| Vec::new(),
        parse_meta,
    )
}

fn is_jsonl_leaf(path: &Path, is_dir: bool) -> bool {
    !is_dir && path.extension().and_then(|ext| ext.to_str()) == Some("jsonl")
}

fn is_chat_recording_leaf(path: &Path, is_dir: bool) -> bool {
    !is_dir
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext == "json" || ext == "jsonl")
        && path
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            == Some("chats")
}

fn collect_recent_sessions(
    provider: &str,
    root: &Path,
    cwd: Option<&Path>,
    is_session_leaf: impl Fn(&Path, bool) -> bool,
    extra_stamp_paths: impl Fn(&Path) -> Vec<PathBuf>,
    parse_meta: impl Fn(&Path) -> Result<AgentSessionMeta>,
) -> Result<SessionListing> {
    if !root.exists() {
        return Ok((Vec::new(), Vec::new()));
    }

    let wanted = cwd.map(WorkspaceMatchTarget::new);
    let mut cache = load_listing_cache(provider, root);
    let mut dirty = false;
    let mut sessions = Vec::new();
    let mut failures = Vec::new();

    // Incremental walk: a directory whose stamp is unchanged contributes its
    // cached child list without a read_dir; only changed directories are
    // re-walked and re-filtered through the leaf predicate.
    let mut leaves = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let stamp = crate::cache::file_stamp(&dir);
        let hit = stamp.is_some_and(|stamp| {
            cache.dirs.get(&dir).is_some_and(|entry| {
                entry.mtime_secs == stamp.0 && entry.mtime_nanos == stamp.1 && entry.size == stamp.2
            })
        });
        if hit {
            let entry = &cache.dirs[&dir];
            stack.extend(entry.subdirs.iter().cloned());
            leaves.extend(entry.session_files.iter().cloned());
            continue;
        }

        dirty = true;
        let mut subdirs = Vec::new();
        let mut session_files = Vec::new();
        for entry in
            fs::read_dir(&dir).with_context(|| format!("Failed to read {}", dir.display()))?
        {
            let path = entry?.path();
            let is_dir = path.is_dir();
            if is_session_leaf(&path, is_dir) {
                session_files.push(path);
            } else if is_dir {
                subdirs.push(path);
            }
        }
        // A directory written within the settle window may still gain entries
        // in the same mtime tick on coarse-granularity filesystems; leave it
        // uncached so the next call re-walks it.
        if let Some(stamp) = stamp.filter(|stamp| is_settled(stamp.0)) {
            cache.dirs.insert(
                dir,
                DirEntry {
                    mtime_secs: stamp.0,
                    mtime_nanos: stamp.1,
                    size: stamp.2,
                    subdirs: subdirs.clone(),
                    session_files: session_files.clone(),
                },
            );
        }
        stack.extend(subdirs);
        leaves.extend(session_files);
    }

    for path in leaves {
        let stamp = crate::cache::file_stamp(&path);
        let extra_stamps = extra_stamp_paths(&path)
            .iter()
            .map(|path| extra_file_stamp(path))
            .collect::<Option<Vec<_>>>();
        let (Some(stamp), Some(extra_stamps)) = (stamp, extra_stamps) else {
            // Unstampable session or auxiliary file (racing delete, unreadable
            // metadata): parse without caching so the next listing re-reads it.
            match parse_meta(&path) {
                Ok(meta) => push_session(
                    &mut sessions,
                    path,
                    stamp.map_or(SystemTime::UNIX_EPOCH, |stamp| {
                        SystemTime::UNIX_EPOCH + Duration::new(stamp.0, stamp.1)
                    }),
                    meta,
                    wanted.as_ref(),
                ),
                Err(error) => {
                    failures.push((path.clone(), format!("{error:#}")));
                    continue;
                }
            }
            continue;
        };
        let meta = match cache.entries.get(&path) {
            Some(entry)
                if entry.mtime_secs == stamp.0
                    && entry.mtime_nanos == stamp.1
                    && entry.size == stamp.2
                    && entry.extra_stamps == extra_stamps =>
            {
                entry.meta.clone()
            }
            _ => {
                dirty = true;
                match parse_meta(&path) {
                    Ok(meta) => {
                        cache.entries.insert(
                            path.clone(),
                            ListingEntry {
                                mtime_secs: stamp.0,
                                mtime_nanos: stamp.1,
                                size: stamp.2,
                                extra_stamps: extra_stamps.clone(),
                                meta: meta.clone(),
                            },
                        );
                        meta
                    }
                    Err(error) => {
                        failures.push((path.clone(), format!("{error:#}")));
                        continue;
                    }
                }
            }
        };

        push_session(
            &mut sessions,
            path,
            SystemTime::UNIX_EPOCH + Duration::new(stamp.0, stamp.1),
            meta,
            wanted.as_ref(),
        );
    }

    if dirty {
        store_listing_cache(provider, root, &cache);
    }

    sessions.sort_by_key(|session| session.modified);
    sessions.reverse();
    Ok((sessions, failures))
}

fn push_session(
    sessions: &mut Vec<SessionInfo>,
    path: PathBuf,
    modified: SystemTime,
    meta: AgentSessionMeta,
    wanted: Option<&WorkspaceMatchTarget>,
) {
    // Scoped listings require a matching path or repository identity.
    if let Some(wanted) = wanted {
        if !meta
            .cwd_candidates()
            .any(|cwd| wanted.matches(Path::new(cwd)))
        {
            return;
        }
    }

    sessions.push(SessionInfo {
        modified,
        path,
        physical_path: None,
        id: meta.id,
        cwd: meta.cwd,
        title: meta.title,
    });
}

fn load_listing_cache(provider: &str, root: &Path) -> ListingCache {
    let Ok(bytes) = std::fs::read(crate::cache::listing_cache_path(
        provider,
        root,
        LISTING_CACHE_VERSION,
    )) else {
        return ListingCache::default();
    };
    let Ok(cached) = rmp_serde::from_slice::<ListingCache>(&bytes) else {
        return ListingCache::default();
    };
    if cached.version != LISTING_CACHE_VERSION {
        return ListingCache::default();
    }
    cached
}

fn store_listing_cache(provider: &str, root: &Path, cache: &ListingCache) {
    let mut serializer = rmp_serde::encode::Serializer::new(Vec::new()).with_struct_map();
    if cache.serialize(&mut serializer).is_err() {
        return;
    }
    crate::cache::write_cache_atomic(
        &crate::cache::listing_cache_path(provider, root, LISTING_CACHE_VERSION),
        &serializer.into_inner(),
    );
    crate::cache::prune_cache_versions("listing-", LISTING_CACHE_VERSION);
}

fn jsonl_value_from_line(line: &str) -> std::result::Result<Option<Value>, serde_json::Error> {
    if line.trim().is_empty() {
        return Ok(None);
    }
    match serde_json::from_str(line) {
        Ok(value) => Ok(Some(value)),
        // NUL-padded garbage from a crashed write is never valid JSON.
        Err(_) if line.contains('\0') => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn parse_jsonl_session(
    path: &Path,
    provider_name: &str,
    mut apply_event: impl FnMut(&mut AgentSession, &Value),
) -> Result<AgentSession> {
    let file = fs::File::open(path)
        .with_context(|| format!("Failed to read {provider_name} session: {}", path.display()))?;
    let reader = BufReader::new(file);
    let mut session = AgentSession {
        path: path.to_path_buf(),
        id: None,
        cwd: None,
        title: None,
        blocks: Vec::new(),
    };

    for (idx, line) in reader.lines().enumerate() {
        let line = line.with_context(|| {
            format!(
                "Failed to read {provider_name} session line {}: {}",
                idx + 1,
                path.display()
            )
        })?;
        let value = match jsonl_value_from_line(&line) {
            Ok(None) => continue,
            Ok(Some(value)) => value,
            Err(error) if idx > 0 && is_trailing_partial_json_line(&error) => break,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "Failed to parse {provider_name} session line {} as JSON: {}",
                        idx + 1,
                        path.display()
                    )
                });
            }
        };
        apply_event(&mut session, &value);
    }

    Ok(session)
}

pub fn parse_jsonl_meta(
    path: &Path,
    provider_name: &str,
    max_lines: usize,
    mut update_meta: impl FnMut(&mut AgentSessionMeta, &Value),
) -> Result<AgentSessionMeta> {
    let file = fs::File::open(path)
        .with_context(|| format!("Failed to read {provider_name} session: {}", path.display()))?;
    let reader = BufReader::new(file);
    let mut meta = AgentSessionMeta::default();

    for (idx, line) in reader.lines().take(max_lines).enumerate() {
        let line = line.with_context(|| {
            format!(
                "Failed to read {provider_name} session metadata line {}: {}",
                idx + 1,
                path.display()
            )
        })?;
        let value = match jsonl_value_from_line(&line) {
            Ok(None) => continue,
            Ok(Some(value)) => value,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "Failed to parse {provider_name} session metadata as JSON: {}",
                        path.display()
                    )
                });
            }
        };
        update_meta(&mut meta, &value);
    }

    Ok(meta)
}

pub fn jsonl_files(root: &Path) -> Result<Vec<PathBuf>> {
    if !root.exists() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    collect_jsonl_files(root, &mut files)?;
    Ok(files)
}

fn collect_jsonl_files(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("Failed to read {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl_files(&path, files)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            files.push(path);
        }
    }
    Ok(())
}

fn is_trailing_partial_json_line(error: &serde_json::Error) -> bool {
    matches!(error.classify(), serde_json::error::Category::Eof)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        crate::test_env_lock()
    }

    fn session_line(id: &str, cwd: &Path) -> String {
        // json! escapes the path (Windows backslashes are not valid JSON).
        format!("{}\n", json!({ "sessionId": id, "cwd": cwd }))
    }

    #[test]
    fn includes_sessions_with_later_matching_cwd_metadata() {
        let _guard = env_lock();
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", dir.path().join("data"));
        let sessions = dir.path().join("sessions");
        let target = dir.path().join("sivtr");
        let candidate = dir.path().join("sivtr-worktree");
        fs::create_dir_all(&sessions).unwrap();
        crate::test_fixtures::make_repo(&target);
        crate::test_fixtures::make_worktree(&target, &candidate, "sivtr-worktree");
        let transcript = sessions.join("session.jsonl");
        let first_event = serde_json::json!({
            "sessionId": "abc",
            "cwd": dir.path(),
            "customTitle": "Initial",
        });
        let second_event = serde_json::json!({
            "sessionId": "abc",
            "cwd": candidate,
        });
        fs::write(&transcript, format!("{first_event}\n{second_event}\n")).unwrap();

        let sessions = list_recent_jsonl_sessions("Claude", &sessions, Some(&target), |path| {
            parse_jsonl_meta(path, "Claude", 50, |meta, value| {
                if meta.id.is_none() {
                    meta.id = value
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                    meta.add_cwd(cwd);
                }
                if meta.title.is_none() {
                    meta.title = value
                        .get("customTitle")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
            })
        })
        .unwrap();

        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id.as_deref(), Some("abc"));
        assert_eq!(
            sessions[0].cwd.as_deref(),
            Some(dir.path().to_str().unwrap())
        );

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn lists_sessions_without_cwd_only_when_unfiltered() {
        let _guard = env_lock();
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", dir.path().join("data"));
        let sessions = dir.path().join("sessions");
        let target = dir.path().join("repo");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&target).unwrap();

        let no_cwd = sessions.join("no-cwd.jsonl");
        fs::write(
            &no_cwd,
            r#"{"role":"session_meta","platform":"weixin","model":"m"}
{"role":"user","content":"hi"}
"#,
        )
        .unwrap();

        let wrong_cwd = sessions.join("wrong-cwd.jsonl");
        let other = dir.path().join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(
            &wrong_cwd,
            format!(
                "{}\n",
                serde_json::json!({
                    "sessionId": "wrong",
                    "cwd": other,
                })
            ),
        )
        .unwrap();

        fs::write(
            sessions.join("matching.jsonl"),
            session_line("matching", &target),
        )
        .unwrap();
        let parse_meta = |path: &Path| {
            parse_jsonl_meta(path, "Hermes", 5, |meta, value| {
                if meta.id.is_none() {
                    meta.id = value
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| {
                            path.file_stem()
                                .and_then(|name| name.to_str())
                                .map(str::to_string)
                        });
                }
                if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                    meta.add_cwd(cwd);
                }
            })
        };
        let listed =
            list_recent_jsonl_sessions("Hermes", &sessions, Some(&target), parse_meta).unwrap();

        let ids: Vec<_> = listed
            .iter()
            .filter_map(|session| session.id.clone())
            .collect();
        assert_eq!(ids, vec!["matching"]);
        let all = list_recent_jsonl_sessions("Hermes", &sessions, None, parse_meta).unwrap();
        assert_eq!(all.len(), 3);
        assert!(all
            .iter()
            .any(|session| session.id.as_deref() == Some("no-cwd")));

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn listing_cache_reuses_meta_for_unchanged_files() {
        let _guard = env_lock();
        let temp = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", temp.path());

        let sessions = temp.path().join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        for index in 0..3 {
            fs::write(
                sessions.join(format!("s{index}.jsonl")),
                session_line(&format!("s{index}"), temp.path()),
            )
            .unwrap();
        }

        let parses = std::cell::Cell::new(0usize);
        let count_meta = |path: &Path| {
            parses.set(parses.get() + 1);
            parse_jsonl_meta(path, "Test", 50, |meta, value| {
                if meta.id.is_none() {
                    meta.id = value
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                    meta.add_cwd(cwd);
                }
            })
        };

        let first = list_recent_jsonl_sessions("Test", &sessions, None, count_meta).unwrap();
        assert_eq!(first.len(), 3);
        assert_eq!(parses.get(), 3);

        let second = list_recent_jsonl_sessions("Test", &sessions, None, count_meta).unwrap();
        assert_eq!(second.len(), 3);
        assert_eq!(
            parses.get(),
            3,
            "unchanged files must not be meta-parsed again"
        );

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn listing_cache_reparses_changed_files_only() {
        let _guard = env_lock();
        let temp = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", temp.path());

        let sessions = temp.path().join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        let changed = sessions.join("changed.jsonl");
        fs::write(&changed, session_line("one", temp.path())).unwrap();
        let stable = sessions.join("stable.jsonl");
        fs::write(&stable, session_line("stable", temp.path())).unwrap();

        let parses = std::cell::Cell::new(0usize);
        let count_meta = |path: &Path| {
            parses.set(parses.get() + 1);
            parse_jsonl_meta(path, "Test", 50, |meta, value| {
                if meta.id.is_none() {
                    meta.id = value
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                    meta.add_cwd(cwd);
                }
            })
        };

        list_recent_jsonl_sessions("Test", &sessions, None, count_meta).unwrap();
        assert_eq!(parses.get(), 2);

        // Rewrite only one file, with a different size so the stamp differs.
        fs::write(
            &changed,
            format!(
                "{}\n",
                json!({ "sessionId": "two", "cwd": temp.path(), "extra": true })
            ),
        )
        .unwrap();

        let sessions = list_recent_jsonl_sessions("Test", &sessions, None, count_meta).unwrap();
        assert_eq!(parses.get(), 3, "only the changed file is re-parsed");
        let ids: Vec<_> = sessions
            .iter()
            .filter_map(|session| session.id.clone())
            .collect();
        assert!(ids.iter().any(|id| id == "two"));
        assert!(ids.iter().any(|id| id == "stable"));

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn listing_cache_discovers_new_files_via_dir_stamp() {
        let _guard = env_lock();
        let temp = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", temp.path());

        let sessions = temp.path().join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        for index in 0..3 {
            fs::write(
                sessions.join(format!("s{index}.jsonl")),
                session_line(&format!("s{index}"), temp.path()),
            )
            .unwrap();
        }

        let parses = std::cell::Cell::new(0usize);
        let count_meta = |path: &Path| {
            parses.set(parses.get() + 1);
            parse_jsonl_meta(path, "Test", 50, |meta, value| {
                if meta.id.is_none() {
                    meta.id = value
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                    meta.add_cwd(cwd);
                }
            })
        };

        let first = list_recent_jsonl_sessions("Test", &sessions, None, count_meta).unwrap();
        assert_eq!(first.len(), 3);
        assert_eq!(parses.get(), 3);

        // A new session file changes the parent directory stamp, so the next
        // listing re-walks that directory and discovers it; only the new
        // file is meta-parsed.
        std::thread::sleep(Duration::from_millis(10));
        fs::write(sessions.join("s3.jsonl"), session_line("s3", temp.path())).unwrap();

        let second = list_recent_jsonl_sessions("Test", &sessions, None, count_meta).unwrap();
        assert_eq!(second.len(), 4);
        assert_eq!(parses.get(), 4, "only the new file is meta-parsed");
        let ids: Vec<_> = second
            .iter()
            .filter_map(|session| session.id.clone())
            .collect();
        assert!(ids.iter().any(|id| id == "s3"));

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn listing_cache_reparses_when_provider_extra_file_changes() {
        let _guard = env_lock();
        let temp = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", temp.path());

        let root = temp.path().join("sessions");
        let session = root.join("bucket").join("session-1");
        fs::create_dir_all(&session).unwrap();
        let summary = session.join("summary.json");
        let history = session.join("chat_history.jsonl");
        fs::write(&summary, r#"{"generated_title":"first"}"#).unwrap();
        fs::write(&history, "first\n").unwrap();

        let parses = std::cell::Cell::new(0usize);
        let parse_meta = |_: &Path| {
            parses.set(parses.get() + 1);
            Ok(AgentSessionMeta::default())
        };
        let list = || {
            list_sessions_matching(
                "GrokExtraStampTest",
                &root,
                None,
                |path, is_dir| is_dir && path.join("summary.json").exists(),
                |path| vec![path.join("summary.json"), path.join("chat_history.jsonl")],
                parse_meta,
            )
            .unwrap()
        };

        assert_eq!(list().len(), 1);
        assert_eq!(parses.get(), 1);
        assert_eq!(list().len(), 1);
        assert_eq!(
            parses.get(),
            1,
            "unchanged stamps should reuse cached metadata"
        );

        let directory_stamp = crate::cache::file_stamp(&session);
        fs::write(&history, "history updated in place\n").unwrap();
        assert_eq!(crate::cache::file_stamp(&session), directory_stamp);

        assert_eq!(list().len(), 1);
        assert_eq!(
            parses.get(),
            2,
            "changed provider files invalidate metadata"
        );

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }

    #[test]
    fn listing_cache_bypasses_metadata_for_unstampable_extra_file() {
        let _guard = env_lock();
        let temp = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("SIVTR_HOME");
        std::env::set_var("SIVTR_HOME", temp.path());

        let root = temp.path().join("sessions");
        let session = root.join("bucket").join("session-1");
        fs::create_dir_all(&session).unwrap();
        let history = session.join("chat_history.jsonl");
        fs::write(&history, "first\n").unwrap();
        // A directory in place of the auxiliary file cannot be opened, so its
        // stamp fails on every platform.
        let summary = session.join("summary.json");
        fs::create_dir(&summary).unwrap();

        let parses = std::cell::Cell::new(0usize);
        let parse_meta = |_: &Path| {
            parses.set(parses.get() + 1);
            Ok(AgentSessionMeta::default())
        };
        let list = || {
            list_sessions_matching(
                "GrokExtraStampTest",
                &root,
                None,
                |path, is_dir| is_dir && path.join("summary.json").exists(),
                |path| vec![path.join("summary.json"), path.join("chat_history.jsonl")],
                parse_meta,
            )
            .unwrap()
        };

        assert_eq!(list().len(), 1);
        assert_eq!(list().len(), 1);
        assert_eq!(
            parses.get(),
            2,
            "an unstampable auxiliary file must bypass the cached metadata"
        );

        match previous {
            Some(value) => std::env::set_var("SIVTR_HOME", value),
            None => std::env::remove_var("SIVTR_HOME"),
        }
    }
}
