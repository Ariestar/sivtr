//! Workspace checkpoints for Session Studio.
//!
//! A checkpoint records a Git baseline (`HEAD` commit and branch), the tracked
//! diff against that baseline, the current bytes of every tracked file, and the
//! content of explicitly selected untracked files. It restores into a new empty
//! directory that is independent of the source work tree; the source index,
//! work tree, refs, and object database are only read, never written.
//!
//! Requests use the `workspace_*` operation family:
//!
//! ```json
//! {"op":"workspace_capture","repo":"/abs/repo","revision":"<hash>","label":"before refactor","untracked":["notes/local.md"],"max_bytes":67108864}
//! {"op":"workspace_show","checkpoint":"<id>","include_diff":false}
//! {"op":"workspace_list","revision":"<hash>"}
//! {"op":"workspace_restore","checkpoint":"<id>","target":"/abs/new-dir","apply":false}
//! ```
//!
//! `revision` is an optional Session Studio revision hash associated with the
//! checkpoint; `workspace_list` filters by it. `workspace_restore` previews by
//! default, reports `target_ready` and any `overwrites`, and only writes files
//! when `apply` is `true`; applying requires an empty target because a
//! workspace checkpoint never overwrites existing content.
//!
//! Failure semantics:
//!
//! - unknown operation, unknown field, or a malformed request is rejected before
//!   any Git or filesystem work;
//! - `repo` must be the canonical top level of a non-bare Git work tree with a
//!   commit; a subdirectory, bare repository, or unborn `HEAD` is rejected;
//! - tracked symbolic links, submodules, unmerged index entries, and
//!   skip-worktree / assume-unchanged entries are rejected;
//! - an untracked selection that is absolute, contains `..`, addresses `.git`,
//!   is already tracked, uses a symbolic link or junction, or is not a regular
//!   file is rejected;
//! - content plus diff may not exceed `max_bytes` (default 64 MiB, hard cap
//!   256 MiB); oversized input fails instead of being truncated;
//! - restore rejects a relative target, a target inside the captured repository
//!   or any other Git work tree, and checkpoint entries that collide with each
//!   other; preview reports overwrites and `target_ready`, while `apply`
//!   requires an empty target;
//! - restore verifies every entry's size and sha256 before writing; a corrupted
//!   row fails the restore.
//!
//! Capture sanitizes the Git environment: hooks, external diff drivers,
//! textconv, fsmonitor, pagers, and system/global config are disabled, and no
//! environment variables are stored in the checkpoint.
//!
//! Limitations: the checkpoint stores working-tree bytes, not `.git` history,
//! so a restored directory is a plain file tree rather than a Git repository;
//! tracked symbolic links, junctions, and submodules are rejected instead of
//! being approximated; untracked input is an explicit list of regular files,
//! never a directory walk.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{anyhow, bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

/// Default ceiling for content plus tracked diff stored in one checkpoint.
const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Absolute ceiling regardless of the request.
const HARD_MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Longest accepted revision, label, or checkpoint identifier.
const MAX_TEXT_CHARS: usize = 256;
/// Longest accepted checkpoint identifier.
const MAX_CHECKPOINT_ID_CHARS: usize = 128;

/// Regular file mode as recorded by Git.
const MODE_FILE: u32 = 0o100644;
/// Executable file mode as recorded by Git.
const MODE_EXEC: u32 = 0o100755;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS studio.studio_workspace_checkpoints (
    checkpoint_id TEXT PRIMARY KEY,
    revision TEXT,
    label TEXT,
    repo_root TEXT NOT NULL,
    repo_git_dir TEXT NOT NULL,
    head_commit TEXT NOT NULL,
    head_branch TEXT,
    tracked_diff BLOB NOT NULL,
    diff_sha256 TEXT NOT NULL,
    content_bytes INTEGER NOT NULL,
    diff_bytes INTEGER NOT NULL,
    tracked_files INTEGER NOT NULL,
    deleted_files INTEGER NOT NULL,
    untracked_files INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS studio.studio_workspace_checkpoints_revision
    ON studio_workspace_checkpoints (revision);
CREATE TABLE IF NOT EXISTS studio.studio_workspace_entries (
    checkpoint_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    path TEXT NOT NULL,
    mode INTEGER NOT NULL,
    present INTEGER NOT NULL,
    size INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    content BLOB,
    PRIMARY KEY (checkpoint_id, path)
);
";

const META_COLUMNS: &str = "checkpoint_id, revision, label, repo_root, head_commit, \
     head_branch, content_bytes, diff_bytes, diff_sha256, tracked_files, \
     deleted_files, untracked_files, created_at";

/// One structured `workspace_*` request.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Request {
    #[serde(rename = "workspace_capture")]
    Capture {
        repo: String,
        #[serde(default)]
        revision: Option<String>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        untracked: Vec<String>,
        #[serde(default)]
        max_bytes: Option<u64>,
    },
    #[serde(rename = "workspace_show")]
    Show {
        checkpoint: String,
        #[serde(default)]
        include_diff: bool,
    },
    #[serde(rename = "workspace_list")]
    List {
        #[serde(default)]
        revision: Option<String>,
    },
    #[serde(rename = "workspace_restore")]
    Restore {
        checkpoint: String,
        target: String,
        #[serde(default)]
        apply: bool,
    },
}

/// Execute one `workspace_*` request. Unknown operations and fields are
/// rejected before touching Git or the filesystem.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let request: Request =
        serde_json::from_value(request).context("invalid workspace checkpoint request")?;
    match request {
        Request::Capture {
            repo,
            revision,
            label,
            untracked,
            max_bytes,
        } => capture(
            conn,
            &repo,
            revision.as_deref(),
            label.as_deref(),
            &untracked,
            max_bytes,
        ),
        Request::Show {
            checkpoint,
            include_diff,
        } => show(conn, &checkpoint, include_diff),
        Request::List { revision } => list(conn, revision.as_deref()),
        Request::Restore {
            checkpoint,
            target,
            apply,
        } => restore(conn, &checkpoint, &target, apply),
    }
}

#[derive(Clone, Copy)]
enum EntryKind {
    Tracked,
    Untracked,
}

impl EntryKind {
    fn as_str(self) -> &'static str {
        match self {
            EntryKind::Tracked => "tracked",
            EntryKind::Untracked => "untracked",
        }
    }
}

fn parse_entry_kind(value: &str) -> Result<EntryKind> {
    match value {
        "tracked" => Ok(EntryKind::Tracked),
        "untracked" => Ok(EntryKind::Untracked),
        _ => bail!("unknown workspace checkpoint entry kind: {value}"),
    }
}

struct CapturedEntry {
    path: String,
    kind: EntryKind,
    mode: u32,
    present: bool,
    content: Option<Vec<u8>>,
    sha256: String,
}

impl CapturedEntry {
    fn size(&self) -> u64 {
        self.content.as_ref().map_or(0, |bytes| bytes.len() as u64)
    }
}

fn capture(
    conn: &Connection,
    repo_input: &str,
    revision: Option<&str>,
    label: Option<&str>,
    selections: &[String],
    max_bytes: Option<u64>,
) -> Result<Value> {
    let revision = validate_optional_text(revision, "revision")?;
    let label = validate_optional_text(label, "label")?;
    let max_bytes = resolve_max_bytes(max_bytes)?;
    let repo = Repo::open(repo_input)?;
    let mut budget = Budget::new(max_bytes);
    let tracked = repo.collect_tracked(&mut budget)?;
    let untracked = collect_untracked(&repo, selections, &tracked, &mut budget)?;
    let diff = repo.tracked_diff(&mut budget)?;

    let checkpoint_id = uuid::Uuid::now_v7().to_string();
    let created_at = chrono::Utc::now().to_rfc3339();
    let tracked_files = tracked.len();
    let deleted_files = tracked.iter().filter(|entry| !entry.present).count();
    let untracked_files = untracked.len();
    let content_bytes = tracked
        .iter()
        .chain(untracked.iter())
        .map(CapturedEntry::size)
        .sum::<u64>();
    let diff_bytes = diff.len();

    ensure_schema(conn)?;
    let transaction = conn
        .unchecked_transaction()
        .context("failed to start workspace checkpoint transaction")?;
    transaction
        .execute(
            "INSERT INTO studio.studio_workspace_checkpoints (
            checkpoint_id, revision, label, repo_root, repo_git_dir, head_commit,
            head_branch, tracked_diff, diff_sha256, content_bytes, diff_bytes,
            tracked_files, deleted_files, untracked_files, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                checkpoint_id,
                revision,
                label,
                repo.root.to_string_lossy(),
                repo.git_dir.to_string_lossy(),
                repo.head,
                repo.branch,
                diff,
                sha256_hex(&diff),
                sqlite_i64(content_bytes, "checkpoint content size")?,
                sqlite_i64(diff_bytes as u64, "checkpoint diff size")?,
                sqlite_i64(tracked_files as u64, "tracked file count")?,
                sqlite_i64(deleted_files as u64, "deleted file count")?,
                sqlite_i64(untracked_files as u64, "untracked file count")?,
                created_at,
            ],
        )
        .context("failed to store workspace checkpoint metadata")?;
    for entry in tracked.iter().chain(untracked.iter()) {
        transaction
            .execute(
                "INSERT INTO studio.studio_workspace_entries (
                    checkpoint_id, kind, path, mode, present, size, sha256, content
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    checkpoint_id,
                    entry.kind.as_str(),
                    entry.path,
                    i64::from(entry.mode),
                    i64::from(u8::from(entry.present)),
                    sqlite_i64(entry.size(), "entry size")?,
                    entry.sha256,
                    entry.content.as_deref(),
                ],
            )
            .with_context(|| format!("failed to store checkpoint entry {}", entry.path))?;
    }
    transaction
        .commit()
        .context("failed to commit workspace checkpoint")?;

    Ok(json!({
        "checkpoint": checkpoint_id,
        "revision": revision,
        "label": label,
        "repo": repo.root.to_string_lossy(),
        "git_dir": repo.git_dir.to_string_lossy(),
        "head": repo.head,
        "branch": repo.branch,
        "tracked_files": tracked_files,
        "deleted_files": deleted_files,
        "untracked_files": untracked_files,
        "content_bytes": content_bytes,
        "diff_bytes": diff_bytes,
        "diff_sha256": sha256_hex(&diff),
        "created_at": created_at,
    }))
}

struct Repo {
    root: PathBuf,
    git_dir: PathBuf,
    head: String,
    branch: Option<String>,
}

impl Repo {
    fn open(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            bail!("repo path must not be empty");
        }
        let root = fs::canonicalize(input)
            .with_context(|| format!("workspace repo does not exist: {input}"))?;
        if !root.is_dir() {
            bail!("workspace repo is not a directory: {}", root.display());
        }

        let top_level = git_stdout(
            &root,
            &["rev-parse", "--show-toplevel"],
            "rev-parse --show-toplevel",
        )?;
        let top_level = fs::canonicalize(top_level.trim())
            .with_context(|| format!("failed to resolve Git top level for {}", root.display()))?;
        if !same_path(&root, &top_level) {
            bail!(
                "workspace repo must be the Git work tree root: {} (repository root is {})",
                root.display(),
                top_level.display()
            );
        }

        let bare = git_stdout(
            &root,
            &["rev-parse", "--is-bare-repository"],
            "rev-parse --is-bare-repository",
        )?;
        if bare.trim() == "true" {
            bail!("workspace repo must be a work tree, not a bare repository");
        }

        let head_output = git_command(&root)
            .args(["rev-parse", "--verify", "HEAD^{commit}"])
            .output()
            .context("failed to run git rev-parse HEAD")?;
        if !head_output.status.success() {
            bail!(
                "workspace checkpoint requires a Git commit: {}",
                stderr_excerpt(&head_output)
            );
        }
        let head = String::from_utf8(head_output.stdout)
            .context("git rev-parse HEAD produced non-UTF-8 output")?
            .trim()
            .to_string();
        if head.len() < 40 || !head.chars().all(|character| character.is_ascii_hexdigit()) {
            bail!("git rev-parse HEAD returned an unexpected object id: {head}");
        }

        let branch = git_optional_stdout(
            &root,
            &["symbolic-ref", "--quiet", "--short", "HEAD"],
            "symbolic-ref HEAD",
        )?;

        let git_dir = git_stdout(
            &root,
            &["rev-parse", "--absolute-git-dir"],
            "rev-parse --absolute-git-dir",
        )?;
        let git_dir = fs::canonicalize(git_dir.trim())
            .with_context(|| format!("failed to resolve Git directory for {}", root.display()))?;

        Ok(Repo {
            root,
            git_dir,
            head,
            branch,
        })
    }

    fn tracked_diff(&self, budget: &mut Budget) -> Result<Vec<u8>> {
        let output = run_git(
            &self.root,
            &[
                "diff",
                "--binary",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=all",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "HEAD",
                "--",
            ],
            "diff HEAD",
        )?;
        budget.consume(output.stdout.len(), "tracked diff")?;
        Ok(output.stdout)
    }

    fn collect_tracked(&self, budget: &mut Budget) -> Result<Vec<CapturedEntry>> {
        let flags = git_bytes(&self.root, &["ls-files", "-v", "-z"], "ls-files -v")?;
        let stages = git_bytes(
            &self.root,
            &["ls-files", "--stage", "-z"],
            "ls-files --stage",
        )?;
        let flagged = parse_index_flags(&flags)?;
        let staged = parse_index_stages(&stages)?;
        if flagged.len() != staged.len() || flagged.iter().any(|path| !staged.contains_key(path)) {
            bail!("Git index changed while capturing the workspace; retry the checkpoint");
        }

        let mut entries = Vec::with_capacity(staged.len());
        let mut seen = HashSet::new();
        for (path, index_mode) in staged {
            let (relative, display) = relative_path(&path, "tracked path")?;
            if !seen.insert(fold_key(&display)) {
                bail!("duplicate tracked path in checkpoint: {display}");
            }
            let joined = self.root.join(&relative);
            ensure_no_link_components(&self.root, &relative)?;
            match fs::symlink_metadata(&joined) {
                Ok(metadata) => {
                    if is_link_like(&metadata) {
                        bail!(
                            "tracked path is a symbolic link or junction and is not captured: {display}"
                        );
                    }
                    if !metadata.is_file() {
                        bail!("tracked path is not a regular file: {display}");
                    }
                    ensure_within_root(&self.root, &joined, &display)?;
                    let bytes =
                        read_regular_limited(&joined, budget, &format!("tracked file {display}"))?;
                    entries.push(CapturedEntry {
                        path: display,
                        kind: EntryKind::Tracked,
                        mode: worktree_mode(&metadata, index_mode),
                        present: true,
                        sha256: sha256_hex(&bytes),
                        content: Some(bytes),
                    });
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    entries.push(CapturedEntry {
                        path: display,
                        kind: EntryKind::Tracked,
                        mode: index_mode,
                        present: false,
                        sha256: String::new(),
                        content: None,
                    });
                }
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("failed to inspect tracked path {display}"));
                }
            }
        }
        Ok(entries)
    }
}

fn collect_untracked(
    repo: &Repo,
    selections: &[String],
    tracked: &[CapturedEntry],
    budget: &mut Budget,
) -> Result<Vec<CapturedEntry>> {
    let tracked_keys: HashSet<String> = tracked.iter().map(|entry| fold_key(&entry.path)).collect();
    let mut selected_keys = HashSet::new();
    let mut entries = Vec::with_capacity(selections.len());
    for selection in selections {
        let (relative, display) = relative_path(selection, "untracked selection")?;
        let folded = fold_key(&display);
        if tracked_keys.contains(&folded) {
            bail!("untracked selection is already tracked: {display}");
        }
        if !selected_keys.insert(folded) {
            bail!("duplicate untracked selection: {display}");
        }
        let joined = repo.root.join(&relative);
        ensure_no_link_components(&repo.root, &relative)?;
        let metadata = fs::symlink_metadata(&joined)
            .with_context(|| format!("untracked selection does not exist: {display}"))?;
        if is_link_like(&metadata) {
            bail!("untracked selection is a symbolic link or junction: {display}");
        }
        if !metadata.is_file() {
            bail!("untracked selection is not a regular file: {display}");
        }
        ensure_within_root(&repo.root, &joined, &display)?;
        let bytes = read_regular_limited(&joined, budget, &format!("untracked file {display}"))?;
        entries.push(CapturedEntry {
            path: display,
            kind: EntryKind::Untracked,
            mode: worktree_mode(&metadata, MODE_FILE),
            present: true,
            sha256: sha256_hex(&bytes),
            content: Some(bytes),
        });
    }
    Ok(entries)
}

struct Budget {
    remaining: u64,
}

impl Budget {
    fn new(max_bytes: u64) -> Self {
        Budget {
            remaining: max_bytes,
        }
    }

    fn consume(&mut self, bytes: usize, what: &str) -> Result<()> {
        let bytes = u64::try_from(bytes).context("checkpoint payload size does not fit in u64")?;
        if bytes > self.remaining {
            bail!(
                "workspace checkpoint exceeds max_bytes: {what} needs {bytes} bytes but only \
                 {} remain (raise max_bytes, hard limit is {HARD_MAX_BYTES})",
                self.remaining
            );
        }
        self.remaining -= bytes;
        Ok(())
    }
}

fn resolve_max_bytes(value: Option<u64>) -> Result<u64> {
    let value = value.unwrap_or(DEFAULT_MAX_BYTES);
    if value == 0 {
        bail!("max_bytes must be greater than zero");
    }
    if value > HARD_MAX_BYTES {
        bail!("max_bytes exceeds the hard limit of {HARD_MAX_BYTES} bytes");
    }
    Ok(value)
}

fn read_regular_limited(path: &Path, budget: &mut Budget, what: &str) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("failed to inspect {what}: {}", path.display()))?;
    if is_link_like(&metadata) || !metadata.is_file() {
        bail!("{what} is not a regular file: {}", path.display());
    }
    let file =
        File::open(path).with_context(|| format!("failed to open {what}: {}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(budget.remaining.saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(|| format!("failed to read {what}: {}", path.display()))?;
    budget.consume(bytes.len(), what)?;
    Ok(bytes)
}

fn parse_index_flags(bytes: &[u8]) -> Result<BTreeSet<String>> {
    let mut paths = BTreeSet::new();
    for field in bytes
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
    {
        let (&tag, rest) = field
            .split_first()
            .ok_or_else(|| anyhow!("malformed git ls-files -v output"))?;
        if tag != b'H' {
            let path = String::from_utf8_lossy(rest).trim_start().to_string();
            bail!(
                "unsupported Git index state '{}' for {path}: workspace checkpoints reject \
                 skip-worktree, assume-unchanged and unmerged entries",
                char::from(tag)
            );
        }
        if rest.first() != Some(&b' ') {
            bail!("malformed git ls-files -v output");
        }
        let path =
            std::str::from_utf8(&rest[1..]).context("Git tracked path is not valid UTF-8")?;
        paths.insert(path.to_string());
    }
    Ok(paths)
}

fn parse_index_stages(bytes: &[u8]) -> Result<BTreeMap<String, u32>> {
    let mut stages = BTreeMap::new();
    for field in bytes
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
    {
        let tab = field
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or_else(|| anyhow!("malformed git ls-files --stage output"))?;
        let metadata = &field[..tab];
        let path_bytes = &field[tab + 1..];
        let path =
            std::str::from_utf8(path_bytes).context("Git tracked path is not valid UTF-8")?;
        let mut parts = metadata.split(|byte| *byte == b' ');
        let mode_bytes = parts
            .next()
            .ok_or_else(|| anyhow!("malformed git ls-files --stage output"))?;
        let object = parts
            .next()
            .ok_or_else(|| anyhow!("malformed git ls-files --stage output"))?;
        let stage_bytes = parts
            .next()
            .ok_or_else(|| anyhow!("malformed git ls-files --stage output"))?;
        if parts.next().is_some() || object.is_empty() {
            bail!("malformed git ls-files --stage output for {path}");
        }
        let mode_text =
            std::str::from_utf8(mode_bytes).context("Git file mode is not valid UTF-8")?;
        let mode = u32::from_str_radix(mode_text, 8)
            .with_context(|| format!("invalid Git file mode: {mode_text}"))?;
        let stage =
            std::str::from_utf8(stage_bytes).context("Git index stage is not valid UTF-8")?;
        if stage != "0" {
            bail!("workspace checkpoints reject unmerged Git index entries: {path}");
        }
        match mode {
            MODE_FILE | MODE_EXEC => {}
            0o120000 => bail!("tracked symbolic link is not supported: {path}"),
            0o160000 => bail!("tracked submodule is not supported: {path}"),
            _ => bail!("unsupported Git file mode {mode:o}: {path}"),
        }
        stages.insert(path.to_string(), mode);
    }
    Ok(stages)
}

fn show(conn: &Connection, checkpoint: &str, include_diff: bool) -> Result<Value> {
    let checkpoint = validate_checkpoint_id(checkpoint)?;
    ensure_schema(conn)?;
    let meta = load_meta(conn, &checkpoint)?;
    let mut entries = Vec::new();
    let mut statement = conn
        .prepare(
            "SELECT path, kind, mode, present, size, sha256 FROM studio.studio_workspace_entries
             WHERE checkpoint_id = ?1 ORDER BY kind, path",
        )
        .context("failed to read workspace checkpoint entries")?;
    let mut rows = statement
        .query([&checkpoint])
        .context("failed to query workspace checkpoint entries")?;
    while let Some(row) = rows
        .next()
        .context("failed to read workspace checkpoint entry")?
    {
        let mode: i64 = row.get(2)?;
        entries.push(json!({
            "path": row.get::<_, String>(0)?,
            "kind": row.get::<_, String>(1)?,
            "mode": format!("{mode:o}"),
            "present": row.get::<_, i64>(3)? != 0,
            "size": row.get::<_, i64>(4)?,
            "sha256": row.get::<_, String>(5)?,
        }));
    }

    let mut response = meta_json(&meta);
    response["entries"] = Value::Array(entries);
    if include_diff {
        let diff: Vec<u8> = conn
            .query_row(
                "SELECT tracked_diff FROM studio.studio_workspace_checkpoints WHERE checkpoint_id = ?1",
                [&checkpoint],
                |row| row.get(0),
            )
            .context("failed to load workspace checkpoint diff")?;
        if diff.len() as i64 != meta.diff_bytes || sha256_hex(&diff) != meta.diff_sha256 {
            bail!("workspace checkpoint diff failed its integrity check");
        }
        use base64::Engine as _;
        response["diff_base64"] = json!(base64::engine::general_purpose::STANDARD.encode(&diff));
    }
    Ok(response)
}

fn list(conn: &Connection, revision: Option<&str>) -> Result<Value> {
    let revision = validate_optional_text(revision, "revision")?;
    ensure_schema(conn)?;
    let filter = if revision.is_some() {
        "WHERE revision = ?1"
    } else {
        ""
    };
    let sql = format!(
        "SELECT {META_COLUMNS} FROM studio.studio_workspace_checkpoints
         {filter} ORDER BY created_at DESC, checkpoint_id DESC"
    );
    let mut statement = conn
        .prepare(&sql)
        .context("failed to read workspace checkpoints")?;
    let mut rows = match revision {
        Some(revision) => statement.query([revision]),
        None => statement.query([]),
    }
    .context("failed to query workspace checkpoints")?;
    let mut checkpoints = Vec::new();
    while let Some(row) = rows.next().context("failed to read workspace checkpoint")? {
        checkpoints.push(meta_json(&CheckpointMeta::from_row(row)?));
    }
    Ok(Value::Array(checkpoints))
}

fn restore(conn: &Connection, checkpoint: &str, target: &str, apply: bool) -> Result<Value> {
    let checkpoint = validate_checkpoint_id(checkpoint)?;
    ensure_schema(conn)?;
    let meta = load_meta(conn, &checkpoint)?;
    let entries = load_restore_entries(conn, &checkpoint)?;
    let plan = plan_restore(&meta, target, &entries, apply)?;
    let manifest = entries.iter().map(entry_json).collect::<Vec<_>>();
    let files = entries.iter().filter(|entry| entry.present).count();
    let content_bytes = entries
        .iter()
        .filter(|entry| entry.present)
        .map(|entry| entry.size)
        .sum::<u64>();

    if apply {
        apply_restore(&plan, &entries)?;
    }

    Ok(json!({
        "checkpoint": checkpoint,
        "target": plan.target.to_string_lossy(),
        "applied": apply,
        "target_ready": plan.target_ready,
        "files": files,
        "directories": plan.directories.len(),
        "content_bytes": content_bytes,
        "overwrites": plan.overwrites,
        "entries": manifest,
    }))
}

struct CheckpointMeta {
    checkpoint_id: String,
    revision: Option<String>,
    label: Option<String>,
    repo_root: String,
    head_commit: String,
    head_branch: Option<String>,
    content_bytes: i64,
    diff_bytes: i64,
    diff_sha256: String,
    tracked_files: i64,
    deleted_files: i64,
    untracked_files: i64,
    created_at: String,
}

impl CheckpointMeta {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(CheckpointMeta {
            checkpoint_id: row.get(0)?,
            revision: row.get(1)?,
            label: row.get(2)?,
            repo_root: row.get(3)?,
            head_commit: row.get(4)?,
            head_branch: row.get(5)?,
            content_bytes: row.get(6)?,
            diff_bytes: row.get(7)?,
            diff_sha256: row.get(8)?,
            tracked_files: row.get(9)?,
            deleted_files: row.get(10)?,
            untracked_files: row.get(11)?,
            created_at: row.get(12)?,
        })
    }
}

fn meta_json(meta: &CheckpointMeta) -> Value {
    json!({
        "checkpoint": &meta.checkpoint_id,
        "revision": &meta.revision,
        "label": &meta.label,
        "repo": &meta.repo_root,
        "head": &meta.head_commit,
        "branch": &meta.head_branch,
        "content_bytes": meta.content_bytes,
        "diff_bytes": meta.diff_bytes,
        "diff_sha256": &meta.diff_sha256,
        "tracked_files": meta.tracked_files,
        "deleted_files": meta.deleted_files,
        "untracked_files": meta.untracked_files,
        "created_at": &meta.created_at,
    })
}

struct RestoreEntry {
    path: String,
    relative: PathBuf,
    kind: EntryKind,
    mode: u32,
    present: bool,
    size: u64,
    sha256: String,
    content: Option<Vec<u8>>,
}

fn entry_json(entry: &RestoreEntry) -> Value {
    json!({
        "path": &entry.path,
        "kind": entry.kind.as_str(),
        "mode": format!("{:o}", entry.mode),
        "present": entry.present,
        "size": entry.size,
        "sha256": &entry.sha256,
    })
}

fn load_restore_entries(conn: &Connection, checkpoint: &str) -> Result<Vec<RestoreEntry>> {
    let mut statement = conn
        .prepare(
            "SELECT kind, path, mode, present, size, sha256, content
             FROM studio.studio_workspace_entries WHERE checkpoint_id = ?1 ORDER BY path",
        )
        .context("failed to read workspace checkpoint entries")?;
    let mut rows = statement
        .query([checkpoint])
        .context("failed to query workspace checkpoint entries")?;
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut total = 0u64;
    while let Some(row) = rows
        .next()
        .context("failed to read workspace checkpoint entry")?
    {
        let kind = parse_entry_kind(&row.get::<_, String>(0)?)?;
        let path: String = row.get(1)?;
        let mode: i64 = row.get(2)?;
        let present: i64 = row.get(3)?;
        let size: i64 = row.get(4)?;
        let sha256: String = row.get(5)?;
        let content: Option<Vec<u8>> = row.get(6)?;

        let (relative, display) = relative_path(&path, "checkpoint entry")?;
        let mode = u32::try_from(mode)
            .with_context(|| format!("invalid mode for checkpoint entry {display}"))?;
        if mode != MODE_FILE && mode != MODE_EXEC {
            bail!("unsupported mode {mode:o} for checkpoint entry {display}");
        }
        let present = match present {
            0 => false,
            1 => true,
            _ => bail!("invalid present flag for checkpoint entry {display}"),
        };
        let size = u64::try_from(size)
            .with_context(|| format!("invalid size for checkpoint entry {display}"))?;
        if !seen.insert(rel_key(&relative)) {
            bail!("duplicate checkpoint entry: {display}");
        }
        match (present, content) {
            (true, Some(bytes)) => {
                let actual = u64::try_from(bytes.len())
                    .context("checkpoint entry size does not fit in u64")?;
                if actual != size {
                    bail!("checkpoint entry {display} size does not match its content");
                }
                if sha256_hex(&bytes) != sha256 {
                    bail!("checkpoint entry {display} failed its sha256 integrity check");
                }
                total = total
                    .checked_add(actual)
                    .ok_or_else(|| anyhow!("checkpoint content size overflow"))?;
                if total > HARD_MAX_BYTES {
                    bail!("workspace checkpoint exceeds the hard size limit of {HARD_MAX_BYTES} bytes");
                }
                entries.push(RestoreEntry {
                    path: display,
                    relative,
                    kind,
                    mode,
                    present,
                    size,
                    sha256,
                    content: Some(bytes),
                });
            }
            (true, None) => bail!("checkpoint entry {display} is present without content"),
            (false, Some(_)) => bail!("checkpoint entry {display} is absent but has content"),
            (false, None) => {
                if size != 0 || !sha256.is_empty() {
                    bail!("checkpoint entry {display} has inconsistent absent metadata");
                }
                entries.push(RestoreEntry {
                    path: display,
                    relative,
                    kind,
                    mode,
                    present,
                    size,
                    sha256,
                    content: None,
                });
            }
        }
    }
    Ok(entries)
}

struct RestorePlan {
    target: PathBuf,
    target_exists: bool,
    target_ready: bool,
    overwrites: Vec<String>,
    directories: Vec<PathBuf>,
}

fn plan_restore(
    meta: &CheckpointMeta,
    target_input: &str,
    entries: &[RestoreEntry],
    require_empty: bool,
) -> Result<RestorePlan> {
    let target = absolute_target(target_input)?;
    let resolved = resolve_existing_prefix(&target)?;
    ensure_target_outside_repo(&resolved, &meta.repo_root)?;
    ensure_target_outside_git_worktree(&resolved)?;

    let mut target_exists = false;
    let mut target_ready = true;
    match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            if is_link_like(&metadata) {
                bail!(
                    "restore target must not be a symbolic link or junction: {}",
                    target.display()
                );
            }
            if !metadata.is_dir() {
                bail!("restore target is not a directory: {}", target.display());
            }
            target_exists = true;
            let mut existing = fs::read_dir(&target)
                .with_context(|| format!("failed to read restore target: {}", target.display()))?;
            target_ready = existing
                .next()
                .transpose()
                .with_context(|| format!("failed to read restore target: {}", target.display()))?
                .is_none();
            if require_empty && !target_ready {
                bail!(
                    "restore target must be empty; workspace checkpoints never overwrite files: {}",
                    target.display()
                );
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| {
                format!("failed to inspect restore target: {}", target.display())
            });
        }
    }

    let mut overwrites = Vec::new();
    if target_exists {
        for entry in entries.iter().filter(|entry| entry.present) {
            let destination = target.join(&entry.relative);
            match fs::symlink_metadata(&destination) {
                Ok(_) => overwrites.push(entry.path.clone()),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "failed to inspect restore target entry {}",
                            destination.display()
                        )
                    });
                }
            }
        }
    }

    let mut file_keys = HashSet::new();
    for entry in entries.iter().filter(|entry| entry.present) {
        file_keys.insert(rel_key(&entry.relative));
    }
    for entry in entries.iter().filter(|entry| entry.present) {
        let mut parent = entry.relative.parent();
        while let Some(path) = parent {
            if path.as_os_str().is_empty() {
                break;
            }
            if file_keys.contains(&rel_key(path)) {
                bail!(
                    "checkpoint entry {} collides with checkpoint file {}",
                    entry.path,
                    path.display()
                );
            }
            parent = path.parent();
        }
    }

    let mut directory_set = BTreeSet::new();
    for entry in entries.iter().filter(|entry| entry.present) {
        let mut parent = entry.relative.parent();
        while let Some(path) = parent {
            if path.as_os_str().is_empty() {
                break;
            }
            directory_set.insert(path.to_path_buf());
            parent = path.parent();
        }
    }
    let mut directories = directory_set.into_iter().collect::<Vec<_>>();
    directories.sort_by_key(|path| path.components().count());

    Ok(RestorePlan {
        target,
        target_exists,
        target_ready,
        overwrites,
        directories,
    })
}

fn apply_restore(plan: &RestorePlan, entries: &[RestoreEntry]) -> Result<()> {
    if !plan.target_exists {
        fs::create_dir_all(&plan.target).with_context(|| {
            format!("failed to create restore target: {}", plan.target.display())
        })?;
    }
    let mut journal = RestoreJournal::new(&plan.target, plan.target_exists);
    if let Err(error) = write_restore(plan, entries, &mut journal) {
        let failures = journal.rollback();
        if failures.is_empty() {
            return Err(error);
        }
        return Err(error.context(format!(
            "restore rollback also encountered: {}",
            failures.join("; ")
        )));
    }
    Ok(())
}

fn write_restore(
    plan: &RestorePlan,
    entries: &[RestoreEntry],
    journal: &mut RestoreJournal,
) -> Result<()> {
    for relative in &plan.directories {
        let destination = plan.target.join(relative);
        match fs::symlink_metadata(&destination) {
            Ok(metadata) => {
                if is_link_like(&metadata) {
                    bail!(
                        "restore path uses a symbolic link or junction: {}",
                        destination.display()
                    );
                }
                if !metadata.is_dir() {
                    bail!("restore path is not a directory: {}", destination.display());
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::create_dir(&destination).with_context(|| {
                    format!(
                        "failed to create restore directory: {}",
                        destination.display()
                    )
                })?;
                journal.directories.push(destination);
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("failed to inspect restore path: {}", destination.display())
                });
            }
        }
    }

    for entry in entries.iter().filter(|entry| entry.present) {
        ensure_no_link_components(&plan.target, &entry.relative)?;
        let content = entry.content.as_deref().ok_or_else(|| {
            anyhow!(
                "checkpoint entry {} is marked present without content",
                entry.path
            )
        })?;
        let destination = plan.target.join(&entry.relative);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .with_context(|| {
                format!("failed to create restored file: {}", destination.display())
            })?;
        journal.files.push(destination.clone());
        file.write_all(content)
            .with_context(|| format!("failed to write restored file: {}", destination.display()))?;
        drop(file);
        set_restored_mode(&destination, entry.mode)?;
    }
    Ok(())
}

struct RestoreJournal {
    target: PathBuf,
    target_created: bool,
    files: Vec<PathBuf>,
    directories: Vec<PathBuf>,
}

impl RestoreJournal {
    fn new(target: &Path, target_existed: bool) -> Self {
        RestoreJournal {
            target: target.to_path_buf(),
            target_created: !target_existed,
            files: Vec::new(),
            directories: Vec::new(),
        }
    }

    /// Best-effort rollback of everything this restore created. Returns the
    /// failures so the caller can surface them instead of hiding them.
    fn rollback(&mut self) -> Vec<String> {
        let mut failures = Vec::new();
        for file in self.files.iter().rev() {
            match fs::remove_file(file) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => failures.push(format!("{}: {error}", file.display())),
            }
        }
        for directory in self.directories.iter().rev() {
            match fs::remove_dir(directory) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => failures.push(format!("{}: {error}", directory.display())),
            }
        }
        if self.target_created {
            match fs::remove_dir(&self.target) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => failures.push(format!("{}: {error}", self.target.display())),
            }
        }
        failures
    }
}

#[cfg(unix)]
fn set_restored_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let permissions = if mode == MODE_EXEC { 0o755 } else { 0o644 };
    let mut current = fs::metadata(path)
        .with_context(|| format!("failed to read restored file mode: {}", path.display()))?
        .permissions();
    current.set_mode(permissions);
    fs::set_permissions(path, current)
        .with_context(|| format!("failed to set restored file mode: {}", path.display()))
}

#[cfg(not(unix))]
fn set_restored_mode(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

fn load_meta(conn: &Connection, checkpoint: &str) -> Result<CheckpointMeta> {
    let sql = format!(
        "SELECT {META_COLUMNS} FROM studio.studio_workspace_checkpoints WHERE checkpoint_id = ?1"
    );
    conn.query_row(&sql, [checkpoint], CheckpointMeta::from_row)
        .optional()
        .context("failed to load workspace checkpoint")?
        .ok_or_else(|| anyhow!("workspace checkpoint not found: {checkpoint}"))
}

fn ensure_schema(conn: &Connection) -> Result<()> {
    crate::studio::store::init(conn)?;
    conn.execute_batch(SCHEMA)
        .context("failed to initialize workspace checkpoint tables")
}

fn validate_checkpoint_id(value: &str) -> Result<String> {
    validate_text(value, "checkpoint", MAX_CHECKPOINT_ID_CHARS)
}

fn validate_optional_text(value: Option<&str>, field: &str) -> Result<Option<String>> {
    value
        .map(|value| validate_text(value, field, MAX_TEXT_CHARS))
        .transpose()
}

fn validate_text(value: &str, field: &str, max: usize) -> Result<String> {
    if value.is_empty() {
        bail!("{field} must not be empty");
    }
    if value.chars().count() > max {
        bail!("{field} must be at most {max} characters");
    }
    if value.chars().any(char::is_control) {
        bail!("{field} must not contain control characters");
    }
    Ok(value.to_string())
}

fn sqlite_i64(value: u64, what: &str) -> Result<i64> {
    i64::try_from(value).with_context(|| format!("{what} does not fit in a SQLite integer"))
}

fn absolute_target(input: &str) -> Result<PathBuf> {
    if input.is_empty() {
        bail!("restore target must not be empty");
    }
    if input.contains('\0') {
        bail!("restore target must not contain NUL");
    }
    let path = Path::new(input);
    if !path.is_absolute() {
        bail!("restore target must be an absolute path: {input}");
    }
    for component in path.components() {
        match component {
            Component::ParentDir => bail!("restore target must not contain '..': {input}"),
            Component::CurDir => bail!("restore target must not contain '.': {input}"),
            _ => {}
        }
    }
    Ok(path.to_path_buf())
}

fn resolve_existing_prefix(path: &Path) -> Result<PathBuf> {
    let mut current = path.to_path_buf();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !current.exists() {
        let name = current
            .file_name()
            .ok_or_else(|| anyhow!("restore target cannot be resolved: {}", path.display()))?
            .to_os_string();
        tail.push(name);
        current = current
            .parent()
            .ok_or_else(|| anyhow!("restore target cannot be resolved: {}", path.display()))?
            .to_path_buf();
    }
    let mut resolved = fs::canonicalize(&current)
        .with_context(|| format!("failed to resolve restore target: {}", path.display()))?;
    for name in tail.iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

fn ensure_target_outside_repo(target: &Path, repo_root: &str) -> Result<()> {
    if repo_root.trim().is_empty() {
        bail!("workspace checkpoint has an invalid repository root");
    }
    let repo_path = Path::new(repo_root);
    if !repo_path.is_absolute() {
        bail!("workspace checkpoint has an invalid repository root");
    }
    if !repo_path.exists() {
        // The checkpoint is self-contained; a removed source repository cannot
        // be damaged by restoring into its old location.
        return Ok(());
    }
    let canonical = fs::canonicalize(repo_path)
        .with_context(|| format!("failed to resolve captured repository root: {repo_root}"))?;
    if path_starts_with(target, &canonical) || path_starts_with(&canonical, target) {
        bail!(
            "restore target must be outside the captured repository: {}",
            target.display()
        );
    }
    Ok(())
}

fn ensure_target_outside_git_worktree(target: &Path) -> Result<()> {
    for ancestor in target.ancestors() {
        if ancestor.join(".git").exists() {
            bail!(
                "restore target is inside a Git work tree ({}); choose an independent directory",
                ancestor.display()
            );
        }
    }
    Ok(())
}

fn relative_path(raw: &str, what: &str) -> Result<(PathBuf, String)> {
    if raw.is_empty() {
        bail!("{what} must not be empty");
    }
    if raw.contains('\0') {
        bail!("{what} must not contain NUL");
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        bail!("{what} must be relative to the repository: {raw}");
    }
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                if part.to_string_lossy().eq_ignore_ascii_case(".git") {
                    bail!("{what} must not address Git metadata: {raw}");
                }
                relative.push(part);
            }
            Component::CurDir => bail!("{what} must not contain '.' components: {raw}"),
            Component::ParentDir => bail!("{what} must not escape the repository: {raw}"),
            Component::RootDir | Component::Prefix(_) => {
                bail!("{what} must be relative to the repository: {raw}");
            }
        }
    }
    if relative.as_os_str().is_empty() {
        bail!("{what} must name a file: {raw}");
    }
    let display = if cfg!(windows) {
        relative.to_string_lossy().replace('\\', "/")
    } else {
        relative.to_string_lossy().into_owned()
    };
    Ok((relative, display))
}

fn ensure_no_link_components(root: &Path, relative: &Path) -> Result<()> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component.as_os_str());
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if is_link_like(&metadata) {
                    bail!(
                        "workspace path uses a symbolic link or junction: {}",
                        current.display()
                    );
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to inspect path: {}", current.display()));
            }
        }
    }
    Ok(())
}

fn ensure_within_root(root: &Path, path: &Path, what: &str) -> Result<()> {
    let canonical_root = fs::canonicalize(root)
        .with_context(|| format!("failed to resolve repository root: {}", root.display()))?;
    let canonical_path =
        fs::canonicalize(path).with_context(|| format!("failed to resolve {what}"))?;
    if !path_starts_with(&canonical_path, &canonical_root) {
        bail!("{what} resolves outside the repository: {}", path.display());
    }
    Ok(())
}

fn path_starts_with(path: &Path, base: &Path) -> bool {
    let mut path_components = path.components();
    for base_component in base.components() {
        match path_components.next() {
            Some(path_component) if components_eq(path_component, base_component) => {}
            _ => return false,
        }
    }
    true
}

fn components_eq(left: Component<'_>, right: Component<'_>) -> bool {
    if cfg!(windows) {
        left.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&right.as_os_str().to_string_lossy())
    } else {
        left == right
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    if cfg!(windows) {
        let left = left.to_string_lossy();
        let right = right.to_string_lossy();
        left.eq_ignore_ascii_case(right.as_ref())
    } else {
        left == right
    }
}

fn fold_key(value: &str) -> String {
    if cfg!(windows) {
        value.to_lowercase()
    } else {
        value.to_string()
    }
}

fn rel_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/").to_lowercase()
    } else {
        text.into_owned()
    }
}

#[cfg(windows)]
fn is_link_like(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_type().is_symlink()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link_like(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(unix)]
fn worktree_mode(metadata: &fs::Metadata, _index_mode: u32) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    if metadata.permissions().mode() & 0o111 != 0 {
        MODE_EXEC
    } else {
        MODE_FILE
    }
}

#[cfg(not(unix))]
fn worktree_mode(_metadata: &fs::Metadata, index_mode: u32) -> u32 {
    if index_mode == MODE_EXEC {
        MODE_EXEC
    } else {
        MODE_FILE
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    crate::session::attachment_hash(bytes)
}

fn git_command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .arg("-c")
        .arg("core.fsmonitor=false")
        .arg("-c")
        .arg("core.hooksPath=")
        .arg("-c")
        .arg("diff.external=")
        .arg("-c")
        .arg("core.pager=cat")
        .arg("--no-pager");
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
        "GIT_PREFIX",
        "GIT_CONFIG",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_EXEC_PATH",
        "GIT_TEMPLATE_DIR",
        "GIT_ATTR_NOSYSTEM",
        "GIT_CEILING_DIRECTORIES",
        "GIT_DISCOVERY_ACROSS_FILESYSTEM",
        "GIT_EXTERNAL_DIFF",
        "GIT_DIFF_OPTS",
        "GIT_PAGER",
    ] {
        command.env_remove(variable);
    }
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_PAGER", "cat")
        .stdin(Stdio::null());
    command
}

fn null_device() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

fn run_git(root: &Path, arguments: &[&str], what: &str) -> Result<Output> {
    let output = git_command(root)
        .args(arguments)
        .output()
        .with_context(|| format!("failed to run git {what}"))?;
    if !output.status.success() {
        bail!("git {what} failed: {}", stderr_excerpt(&output));
    }
    Ok(output)
}

fn git_stdout(root: &Path, arguments: &[&str], what: &str) -> Result<String> {
    let output = run_git(root, arguments, what)?;
    String::from_utf8(output.stdout)
        .with_context(|| format!("git {what} produced non-UTF-8 output"))
}

fn git_optional_stdout(root: &Path, arguments: &[&str], what: &str) -> Result<Option<String>> {
    let output = git_command(root)
        .args(arguments)
        .output()
        .with_context(|| format!("failed to run git {what}"))?;
    if output.status.success() {
        let value = String::from_utf8(output.stdout)
            .with_context(|| format!("git {what} produced non-UTF-8 output"))?;
        return Ok(Some(value.trim().to_string()));
    }
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    bail!("git {what} failed: {}", stderr_excerpt(&output))
}

fn git_bytes(root: &Path, arguments: &[&str], what: &str) -> Result<Vec<u8>> {
    run_git(root, arguments, what).map(|output| output.stdout)
}

fn stderr_excerpt(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    let text = text.trim();
    if text.is_empty() {
        return format!("exit status {}", output.status);
    }
    if text.chars().count() > 400 {
        let truncated = text.chars().take(400).collect::<String>();
        return format!("{truncated}...");
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;

    struct Fixture {
        temp: tempfile::TempDir,
        repo: PathBuf,
    }

    impl Fixture {
        fn repo_str(&self) -> &str {
            self.repo.to_str().expect("UTF-8 repository path")
        }

        fn write(&self, relative: &str, content: &[u8]) {
            let path = self.repo.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create fixture parent");
            }
            fs::write(path, content).expect("write fixture file");
        }
    }

    fn init_fixture() -> Fixture {
        let temp = tempfile::TempDir::new().expect("create fixture temp dir");
        let repo = temp.path().join("repo");
        fs::create_dir(&repo).expect("create fixture repo dir");
        git_ok(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("README.md"), b"hello\n").expect("write initial file");
        git_ok(&repo, &["add", "-A"]);
        git_ok(&repo, &["commit", "-q", "-m", "init"]);
        Fixture { temp, repo }
    }

    fn git_process(root: &Path) -> Command {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(root)
            .args([
                "-c",
                "user.name=Sivtr Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
            ])
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_TERMINAL_PROMPT", "0");
        command
    }

    fn git_ok(root: &Path, arguments: &[&str]) -> String {
        let output = git_process(root)
            .args(arguments)
            .output()
            .expect("run fixture git");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn git_stdin(root: &Path, arguments: &[&str], input: &[u8]) -> String {
        let mut child = git_process(root)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn fixture git");
        child
            .stdin
            .take()
            .expect("fixture git stdin")
            .write_all(input)
            .expect("write fixture git stdin");
        let output = child.wait_with_output().expect("wait for fixture git");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn request_capture(
        conn: &Connection,
        fixture: &Fixture,
        untracked: &[&str],
        revision: Option<&str>,
        max_bytes: Option<u64>,
    ) -> Result<Value> {
        let mut request = json!({
            "op": "workspace_capture",
            "repo": fixture.repo_str(),
            "untracked": untracked,
        });
        if let Some(revision) = revision {
            request["revision"] = json!(revision);
        }
        if let Some(max_bytes) = max_bytes {
            request["max_bytes"] = json!(max_bytes);
        }
        execute(conn, request)
    }

    fn restore_request(checkpoint: &str, target: &Path, apply: bool) -> Value {
        json!({
            "op": "workspace_restore",
            "checkpoint": checkpoint,
            "target": target.to_str().expect("UTF-8 restore target"),
            "apply": apply,
        })
    }

    fn try_symlink_file(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(target, link).is_ok()
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (target, link);
            false
        }
    }

    fn try_symlink_dir(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_dir(target, link).is_ok()
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (target, link);
            false
        }
    }

    #[test]
    fn capture_show_list_and_restore_round_trip() {
        let fixture = init_fixture();
        fs::write(fixture.repo.join("README.md"), b"hello changed\n").expect("modify tracked");
        fixture.write("notes.txt", b"explicit untracked\n");
        let conn = Connection::open_in_memory().expect("in-memory archive");

        let captured = request_capture(&conn, &fixture, &["notes.txt"], Some("rev-1"), None)
            .expect("capture checkpoint");
        let checkpoint = captured["checkpoint"]
            .as_str()
            .expect("checkpoint id")
            .to_string();
        assert_eq!(captured["revision"], json!("rev-1"));
        assert_eq!(captured["tracked_files"], json!(1));
        assert_eq!(captured["untracked_files"], json!(1));
        assert!(captured["diff_bytes"].as_u64().expect("diff bytes") > 0);

        let shown = execute(
            &conn,
            json!({
                "op": "workspace_show",
                "checkpoint": checkpoint,
                "include_diff": true,
            }),
        )
        .expect("show checkpoint");
        let entries = shown["entries"].as_array().expect("entries array");
        assert!(entries.iter().any(|entry| entry["path"] == "README.md"
            && entry["kind"] == "tracked"
            && entry["present"].as_bool() == Some(true)
            && entry["mode"] == "100644"));
        assert!(entries.iter().any(|entry| entry["path"] == "notes.txt"
            && entry["kind"] == "untracked"
            && entry["present"].as_bool() == Some(true)));
        assert_eq!(shown["diff_sha256"].as_str().expect("diff sha").len(), 64);
        assert!(!shown["diff_base64"]
            .as_str()
            .expect("diff base64")
            .is_empty());

        let listed = execute(&conn, json!({"op": "workspace_list", "revision": "rev-1"}))
            .expect("list by revision");
        assert_eq!(listed.as_array().expect("list array").len(), 1);
        let other = execute(&conn, json!({"op": "workspace_list", "revision": "rev-2"}))
            .expect("list other revision");
        assert!(other.as_array().expect("list array").is_empty());
        let all = execute(&conn, json!({"op": "workspace_list"})).expect("list all");
        assert_eq!(all.as_array().expect("list array").len(), 1);

        let target = fixture.temp.path().join("restored");
        let preview =
            execute(&conn, restore_request(&checkpoint, &target, false)).expect("preview restore");
        assert_eq!(preview["applied"], json!(false));
        assert_eq!(preview["files"], json!(2));
        assert!(!target.exists());

        let applied =
            execute(&conn, restore_request(&checkpoint, &target, true)).expect("apply restore");
        assert_eq!(applied["applied"], json!(true));
        assert_eq!(
            fs::read(target.join("README.md")).expect("restored tracked file"),
            b"hello changed\n".to_vec()
        );
        assert_eq!(
            fs::read(target.join("notes.txt")).expect("restored untracked file"),
            b"explicit untracked\n".to_vec()
        );
        assert!(!target.join(".git").exists());

        let again = execute(&conn, restore_request(&checkpoint, &target, false))
            .expect("preview an existing target");
        assert_eq!(again["applied"], json!(false));
        assert_eq!(again["target_ready"], json!(false));
        let overwrites = again["overwrites"].as_array().expect("overwrites");
        assert!(overwrites
            .iter()
            .any(|value| value.as_str() == Some("README.md")));
        assert!(overwrites
            .iter()
            .any(|value| value.as_str() == Some("notes.txt")));

        let rejected = execute(&conn, restore_request(&checkpoint, &target, true))
            .expect_err("applying to a non-empty target must be rejected");
        assert!(rejected.to_string().contains("must be empty"));
    }

    #[test]
    fn capture_rejects_unsafe_untracked_selections() {
        let fixture = init_fixture();
        fixture.write("folder/inside.txt", b"inside\n");
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let outside = fixture.temp.path().join("outside.txt");
        fs::write(&outside, b"outside\n").expect("write outside file");
        let absolute = outside.to_str().expect("UTF-8 outside path").to_string();

        for selection in [
            "../outside.txt".to_string(),
            absolute,
            ".git/config".to_string(),
            String::new(),
            ".".to_string(),
            "folder".to_string(),
            "README.md".to_string(),
        ] {
            let result = request_capture(&conn, &fixture, &[selection.as_str()], None, None);
            assert!(result.is_err(), "selection must be rejected: {selection}");
        }

        let link = fixture.repo.join("link.txt");
        if try_symlink_file(&outside, &link) {
            let error = request_capture(&conn, &fixture, &["link.txt"], None, None)
                .expect_err("symlink selection must be rejected");
            assert!(error.to_string().contains("symbolic link"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn capture_rejects_untracked_junction_escape() {
        let fixture = init_fixture();
        let outside = fixture.temp.path().join("outside");
        fs::create_dir(&outside).expect("create outside dir");
        fs::write(outside.join("secret.txt"), b"secret\n").expect("write outside file");
        let junction = fixture.repo.join("junction");
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .status()
            .expect("run mklink");
        if !status.success() {
            return;
        }
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let error = request_capture(&conn, &fixture, &["junction/secret.txt"], None, None)
            .expect_err("junction selection must be rejected");
        assert!(
            error.to_string().contains("junction"),
            "unexpected error: {error}"
        );
        let _ = fs::remove_dir(&junction);
    }

    #[test]
    fn capture_rejects_wrong_or_unborn_repository() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let temp = tempfile::TempDir::new().expect("temp dir");

        let plain = temp.path().join("plain");
        fs::create_dir(&plain).expect("create plain dir");
        let error = execute(
            &conn,
            json!({"op": "workspace_capture", "repo": plain.to_str().expect("path")}),
        )
        .expect_err("non-repository must be rejected");
        assert!(!error.to_string().is_empty());

        let unborn = temp.path().join("unborn");
        fs::create_dir(&unborn).expect("create unborn dir");
        git_ok(&unborn, &["init", "-q", "-b", "main"]);
        let error = execute(
            &conn,
            json!({"op": "workspace_capture", "repo": unborn.to_str().expect("path")}),
        )
        .expect_err("unborn repository must be rejected");
        assert!(
            error.to_string().contains("commit"),
            "unexpected error: {error}"
        );

        let fixture = init_fixture();
        let subdirectory = fixture.repo.join("sub");
        fs::create_dir(&subdirectory).expect("create subdirectory");
        let error = execute(
            &conn,
            json!({
                "op": "workspace_capture",
                "repo": subdirectory.to_str().expect("subdirectory path"),
            }),
        )
        .expect_err("subdirectory must be rejected");
        assert!(
            error.to_string().contains("work tree root"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn capture_rejects_duplicate_and_tracked_untracked_selections() {
        let fixture = init_fixture();
        fixture.write("notes.txt", b"notes\n");
        let conn = Connection::open_in_memory().expect("in-memory archive");

        let error = request_capture(&conn, &fixture, &["README.md"], None, None)
            .expect_err("tracked file listed as untracked");
        assert!(error.to_string().contains("already tracked"));

        let error = request_capture(&conn, &fixture, &["notes.txt", "notes.txt"], None, None)
            .expect_err("duplicate untracked selection");
        assert!(error.to_string().contains("duplicate"));

        #[cfg(windows)]
        {
            fixture.write("Mixed.txt", b"mixed\n");
            let error = request_capture(&conn, &fixture, &["Mixed.txt", "mixed.txt"], None, None)
                .expect_err("case-folded duplicate selection");
            assert!(error.to_string().contains("duplicate"));
        }
    }

    #[test]
    fn capture_enforces_size_limits() {
        let fixture = init_fixture();
        let conn = Connection::open_in_memory().expect("in-memory archive");

        let error = request_capture(&conn, &fixture, &[], None, Some(3))
            .expect_err("small limit must reject tracked content");
        assert!(error.to_string().contains("max_bytes"));

        assert!(request_capture(&conn, &fixture, &[], None, Some(0)).is_err());
        assert!(request_capture(&conn, &fixture, &[], None, Some(HARD_MAX_BYTES + 1)).is_err());
    }

    #[test]
    fn capture_records_deleted_tracked_files_and_restores_without_them() {
        let fixture = init_fixture();
        fs::remove_file(fixture.repo.join("README.md")).expect("delete tracked file");
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let captured =
            request_capture(&conn, &fixture, &[], None, None).expect("capture deleted file");
        let checkpoint = captured["checkpoint"]
            .as_str()
            .expect("checkpoint id")
            .to_string();
        assert_eq!(captured["deleted_files"], json!(1));

        let shown = execute(
            &conn,
            json!({"op": "workspace_show", "checkpoint": checkpoint}),
        )
        .expect("show checkpoint");
        assert!(shown["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|entry| {
                entry["path"] == "README.md" && entry["present"].as_bool() == Some(false)
            }));

        let target = fixture.temp.path().join("restored-deleted");
        let preview = execute(&conn, restore_request(&checkpoint, &target, true)).expect("restore");
        assert_eq!(preview["files"], json!(0));
        assert!(!target.join("README.md").exists());
    }

    #[test]
    fn capture_rejects_unsupported_index_states() {
        let fixture = init_fixture();
        let conn = Connection::open_in_memory().expect("in-memory archive");

        git_ok(
            &fixture.repo,
            &["update-index", "--skip-worktree", "README.md"],
        );
        let error = request_capture(&conn, &fixture, &[], None, None)
            .expect_err("skip-worktree must be rejected");
        assert!(error.to_string().contains("index state"));
        git_ok(
            &fixture.repo,
            &["update-index", "--no-skip-worktree", "README.md"],
        );

        git_ok(
            &fixture.repo,
            &["update-index", "--assume-unchanged", "README.md"],
        );
        let error = request_capture(&conn, &fixture, &[], None, None)
            .expect_err("assume-unchanged must be rejected");
        assert!(error.to_string().contains("index state"));
    }

    #[test]
    fn capture_rejects_tracked_links_and_submodules() {
        let fixture = init_fixture();
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let blob = git_stdin(
            &fixture.repo,
            &["hash-object", "-w", "--stdin"],
            b"../outside",
        );
        let symlink_entry = format!("120000,{blob},link");
        git_ok(
            &fixture.repo,
            &["update-index", "--add", "--cacheinfo", &symlink_entry],
        );
        let error = request_capture(&conn, &fixture, &[], None, None)
            .expect_err("tracked symlink must be rejected");
        assert!(error.to_string().contains("symbolic link"));
        git_ok(&fixture.repo, &["update-index", "--force-remove", "link"]);

        let head = git_ok(&fixture.repo, &["rev-parse", "HEAD"]);
        let submodule_entry = format!("160000,{head},vendor");
        git_ok(
            &fixture.repo,
            &["update-index", "--add", "--cacheinfo", &submodule_entry],
        );
        let error = request_capture(&conn, &fixture, &[], None, None)
            .expect_err("submodule must be rejected");
        assert!(error.to_string().contains("submodule"));
    }

    #[test]
    fn restore_rejects_unsafe_targets() {
        let fixture = init_fixture();
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let captured =
            request_capture(&conn, &fixture, &[], None, None).expect("capture checkpoint");
        let checkpoint = captured["checkpoint"]
            .as_str()
            .expect("checkpoint id")
            .to_string();

        assert!(execute(
            &conn,
            json!({
                "op": "workspace_restore",
                "checkpoint": checkpoint,
                "target": "relative-restore",
            }),
        )
        .is_err());

        let parent_escape = fixture.temp.path().join("a").join("..").join("escape");
        assert!(execute(&conn, restore_request(&checkpoint, &parent_escape, false)).is_err());

        let inside_repo = fixture.repo.join("restored");
        let error = execute(&conn, restore_request(&checkpoint, &inside_repo, false))
            .expect_err("target inside the repository must be rejected");
        assert!(
            error
                .to_string()
                .contains("outside the captured repository"),
            "unexpected error: {error}"
        );

        let busy = fixture.temp.path().join("busy");
        fs::create_dir(&busy).expect("create busy target");
        fs::write(busy.join("file.txt"), b"busy\n").expect("write busy file");
        fs::write(busy.join("README.md"), b"busy\n").expect("write busy tracked path");
        let preview = execute(&conn, restore_request(&checkpoint, &busy, false))
            .expect("preview an existing target");
        assert_eq!(preview["target_ready"], json!(false));
        assert!(preview["overwrites"]
            .as_array()
            .expect("overwrites")
            .iter()
            .any(|value| value.as_str() == Some("README.md")));
        let error = execute(&conn, restore_request(&checkpoint, &busy, true))
            .expect_err("non-empty target must be rejected on apply");
        assert!(
            error.to_string().contains("must be empty"),
            "unexpected error: {error}"
        );

        let empty = fixture.temp.path().join("empty-outside");
        fs::create_dir(&empty).expect("create symlink target dir");
        let link = fixture.temp.path().join("target-link");
        if try_symlink_dir(&empty, &link) {
            let error = execute(&conn, restore_request(&checkpoint, &link, false))
                .expect_err("symlink target must be rejected");
            assert!(error.to_string().contains("symbolic link"));
        }
    }

    #[test]
    fn restore_rejects_tampered_checkpoint_content() {
        let fixture = init_fixture();
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let captured =
            request_capture(&conn, &fixture, &[], None, None).expect("capture checkpoint");
        let checkpoint = captured["checkpoint"]
            .as_str()
            .expect("checkpoint id")
            .to_string();
        conn.execute(
            "UPDATE studio.studio_workspace_entries SET content = ?1
             WHERE checkpoint_id = ?2 AND path = 'README.md'",
            rusqlite::params![b"evil!!".to_vec(), checkpoint],
        )
        .expect("tamper checkpoint content");

        let target = fixture.temp.path().join("restored-tampered");
        let error = execute(&conn, restore_request(&checkpoint, &target, false))
            .expect_err("tampered content must be rejected");
        assert!(
            error.to_string().contains("sha256"),
            "unexpected error: {error}"
        );
        assert!(!target.exists());
    }

    #[test]
    fn restore_rejects_colliding_checkpoint_entries() {
        let fixture = init_fixture();
        let conn = Connection::open_in_memory().expect("in-memory archive");
        let captured =
            request_capture(&conn, &fixture, &[], None, None).expect("capture checkpoint");
        let checkpoint = captured["checkpoint"]
            .as_str()
            .expect("checkpoint id")
            .to_string();
        conn.execute(
            "INSERT INTO studio.studio_workspace_entries
                (checkpoint_id, kind, path, mode, present, size, sha256, content)
             VALUES (?1, 'tracked', 'README.md/child', ?2, 1, 1, ?3, ?4)",
            rusqlite::params![
                checkpoint,
                i64::from(MODE_FILE),
                sha256_hex(b"x"),
                b"x".to_vec()
            ],
        )
        .expect("insert colliding entry");

        let target = fixture.temp.path().join("restored-collision");
        let error = execute(&conn, restore_request(&checkpoint, &target, false))
            .expect_err("colliding entries must be rejected");
        assert!(
            error.to_string().contains("collides"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn requests_reject_unknown_operations_and_fields() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        for request in [
            json!({"op": "workspace_nope"}),
            json!({"op": "workspace_list", "bogus": true}),
            json!({"op": "workspace_capture", "repo": "x", "extra": 1}),
            json!({}),
            json!({"op": 7}),
        ] {
            assert!(
                execute(&conn, request.clone()).is_err(),
                "request must be rejected: {request}"
            );
        }
        assert!(execute(
            &conn,
            json!({"op": "workspace_show", "checkpoint": "missing"}),
        )
        .is_err());
    }
}
