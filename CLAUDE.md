# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

**sivtr** is a terminal output workspace that captures, browses, searches, and reuses terminal command output and AI coding assistant sessions. Agent providers are registry-driven (Codex, Claude Code, Cursor, OpenCode, OpenClaw, Grok, Hermes, Pi, …) and five shells (Bash, Zsh, Fish, PowerShell, Nushell). Cross-device remote memory uses a local daemon with Share/Grant/Mount over encrypted iroh transport.

Architecture: CLI binary (`src/`) wrapping a core library (`crates/sivtr-core/`). Native sources sync into one local archive as capture input; the Thread model (`crates/sivtr-core/src/thread/`) is the product/domain root with immutable Versions/Turns, node-local bindings, cloud replication and Version-scoped shares (see `docs/thread-model.md`). CLI, TUI, MCP, the native NSH desktop console (`desktop/`), and exports read Thread refs; `thread_migrate` is the one-way migration from archive/legacy Studio tables. The desktop console is TSX + a Rust `nshm` extension (`desktop/ext/sivtr-native`) talking to the local daemon (protocol 8); public hosted share pages remain a separate Cloudflare Worker in `deploy/cloudflare-share`. Clap-based subcommands cover capture, search, Thread operations, usage, stats, import/export, quality, cloud config, remote access, and diagnostics.

## Development Commands

```bash
cargo build                                         # debug
cargo test --workspace                              # all tests
cargo fmt --all -- --check                          # format check
cargo clippy --workspace --all-targets -- -D warnings # clippy (strict)
```

Desktop console (from `desktop/`; NSH 0.10.1 — Windows: `scoop install nsh`):

```bash
nsh check                                           # type check + Rust ext check
nsh test                                            # Rust, TS and headless App tests
nsh build                                           # bundle into .nsh/out
nsh run                                             # native dev host
nsh package                                         # package installable app
```

Pre-commit gate:
```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

## Workspace Structure

```
crates/sivtr-core/src/     ← Core library (no CLI deps)
  agents/                  ← AgentProvider registry + per-provider parsers
    mod.rs / model.rs / jsonl.rs / sqlite.rs
    claude.rs / codex.rs / cursor.rs / grok.rs / hermes.rs / openclaw.rs / opencode.rs / pi.rs
    generic.rs              ← shared adapters for the expanded provider catalog
  archive/                 ← unified SQLite archive, sync, stats, embeddings
  usage/                   ← token extraction, exact microdollar pricing
  record/
    model.rs               ← WorkRecord, WorkPart, WorkTime (canonical model)
    refs.rs                ← WorkRef parsing (local body + origin:body remote form)
    index.rs               ← Record indexing and lookup
  query/                   ← Workspace record/source loading, shared share-root queries
  search/                  ← Filter/Searcher pipeline, BM25 ranking (types.rs, filter.rs, bm25.rs, eval.rs)
  share/                   ← Share registry, hosted links, attached state, create/attach/revoke service
  thread/                  ← Thread model: Spaces, Threads, Versions, Turns, bindings, sync, share, migration
  studio/                  ← Shared content-addressed revision/cell/blob engine + disclosure projection
  share/                   ← Version snapshot capability shares + hosted/device share registry
  cloud/                   ← Encrypted Thread object transport, capabilities, hosted bundle primitives
  privacy.rs               ← Secret redaction for text, JSON, and whole WorkRecords
  workspace.rs             ← Workspace resolution (git root → sessions), home_dir()
  workset.rs               ← WorkSet / WorkSelection* canonical selection model
  config/                  ← SivtrConfig, serde TOML
  session.rs               ← Session log reading
  time.rs                  ← Timestamp normalization
crates/sivtr-cloud/src/    ← S3-compatible transport + keychain credentials (CLI/daemon adapter)
src/                       ← CLI binary
  main.rs                  ← Command routing
  cli/
    mod.rs                 ← Top-level Clap definitions (copy agents via registry external subcommand)
    pty.rs                 ← `pty-proxy` subcommands
    remote.rs              ← serve/share/peer/remote/group/workspace Clap types
  commands/
    browse/                ← Product TUI (bare `sivtr`, hotkey, pick)
    memory/                ← search, filter, var, nav, zoom, show, work
    remote/                ← serve, share, remote, peer, group, workspace
    system/                ← audit, cloud (sync/share), config, doctor, export, hotkey, import, mcp, quality, stats, storage, thread, usage, version
    terminal/              ← run, pipe, init, pty-proxy, clear
  pty/                     ← Capture proxy: owns the pty, records OSC 133 blocks
  app/                     ← Shared application services (workset query + store)
  remote/                  ← Device daemon, identity, state, protocol, ipc
  tui/                     ← Terminal UI framework
desktop/                   ← Native NSH (TSX + Rust ext) console app
  App.tsx                  ← entry: fonts, local API transport, Window #main
  theme.json / nsh.json    ← light/dark tokens, fonts, window defaults
  src/app/shell.tsx        ← Spaces sidebar + 48px toolbar shell
  src/screens/             ← Spaces/Threads, Thread detail (Timeline/Versions/Studio/Share), Space Replica/Settings, Settings
  src/console/             ← Thread and Settings presentation models/controls
  src/ui/                  ← NSH console primitives
  src/api/                 ← in-process /api/thread, /api/cloud, /api/config, /api/storage, /api/system routes
  src/lib/                 ← Thread client, daemon/app-config/config helpers
  ext/sivtr-native/        ← Rust nshm daemon IPC bridge
deploy/cloudflare-share/   ← Public hosted share Worker (self-contained HTML renderer)
```

The desktop console resolves `sivtr` via `SIVTR_BIN`, a sibling binary, repo
`target/debug|release` ancestors, or `PATH`; see `desktop/README.md` for the
operational requirement and verification/isolation notes.

## Key Data Types

- `WorkRecord` — single command execution or AI turn
- `WorkPart` — leaf content chunk; `WorkPartKind` is `Message` or `Action`. A message carries a `MessageRole` (User/Assistant/System/Reasoning); an action carries a `WorkActor` (User/Agent), a `WorkTarget` (Shell/Tool/Mcp/Agent), its input, output, and status
- Thread / Version / Turn / Space / Binding — canonical Thread model in `crates/sivtr-core/src/thread/`
- `WorkRef` — typed address: `WorkScope` + `WorkPath` + `WorkAt` as `[scope:]path[/at]`; Thread refs `thread/<id>[@<version>][/<turn>][/pN]` are the primary addresses (e.g. `thread/<id>@<version>/<turn>`, `desk:thread/...`)
- `WorkTime::from_components(started_at, ended_at, duration_ms)` — time construction
- `AgentProvider` — registry in `agents/mod.rs` (`AgentProvider::all()` / `from_command_name` / `command_names_csv`); do not hardcode provider lists in CLI/help
- Remote model: **Device Daemon + Identity + Share + Grant + Mount**

## Coding Rules

- **anyhow::Result** everywhere, always `.context("description")?`
- **No unwrap()** in production — tests use `expect("reason")`
- **No async** in most CLI paths — remote daemon uses async internally; command handlers stay blocking
- **Workspace separation** — `sivtr-core` must not depend on CLI types
- **clippy strict** — `-D warnings` on CI
- **Rust 2021 edition, MSRV 1.95** — see `Cargo.toml` `rust-version` (toolchain channel is `stable`)
- **Agent lists** — any CLI help / error that names providers must use `AgentProvider::command_names()` / `command_names_csv()`, not a hand-written list
- **Workspace filter** — scoped session lists require an exact cwd or shared git-directory identity match; unbound sessions stay in unfiltered listings only. Reuse `filter_sessions_by_workspace` / the JSONL listing helper; never bypass an empty filtered result with an unfiltered fallback.
- **Test isolation** — tests and verification runs use a temporary `SIVTR_HOME` under `%TEMP%` (`scripts/safe-test-home.ps1`), never the real user profile. Before recursive deletion, resolve the path and refuse it when it equals `%USERPROFILE%`, is a drive root, or is outside the temp root.
## Working Directory

Always confirm before starting work:
```bash
pwd && git branch
```

## Shell Integration and Terminal Capture

`sivtr init {shell}` injects a marker-delimited block (`# >>> sivtr shell integration >>>`) that
installs the prompt hooks and, at its end, re-execs the shell under `sivtr pty-proxy run <shell>`.

Capture is part of shell integration: `sivtr init {shell|all}` installs or replaces the block
in place, and `sivtr setup` uses that same installer. `[pty_proxy] enabled` defaults to `true`;
an explicit `false` survives installation and upgrades. Restart the shell after installing or
changing this setting. `pty-proxy run/report` are internal commands. With capture disabled or
the proxy unavailable, the user still gets a plain shell; configuration failures are reported.

The proxy owns the pty, so the child keeps a real `isatty`. The hooks emit `OSC 133;C` before a
command runs and call `sivtr pty-proxy report` after it; `report` writes the command metadata and
prints `OSC 133;D`. The proxy slices the bytes between the two markers and appends one
`SessionEntry` to `<home>/workspaces/<workspace-key>/terminals/<terminal_id>.jsonl`
(`SIVTR_HOME` or `~/.sivtr`). The archive picks those logs up through the normal sync pass.

## Search Pipeline

```bash
sivtr search terminal --status failure --json | sivtr search terminal --exclude "example" -f timeline
sivtr search terminal "docker pull failed"   # positional QUERY = pure BM25 ranking (no regex)
sivtr search agent "bm25" -m ".*passage.*"   # --match regex bounds the set, QUERY ranks it
```

`search` is BM25-primary: a positional `QUERY` (or `--match`) makes relevance the
default sort and BM25 ranks the whole source; `--match` alone keeps the old
regex-filter behavior (its text doubles as the rank query). No query = recency
browse (latest=5).

Target selectors: `terminal/<session>/<record>`, `agent/<session>/<turn>`, `<provider>/<session>/<turn>`. Part refs: `<provider>/<session>/<turn>/p<part>` (1-based, e.g. `pi/019e4f40/3/p2`). Use `*` for wildcards. Named scopes: `desk:terminal/...`, `docs:codex/4`.

## Remote Memory

Device-scoped daemon auto-starts when share/remote commands need it.

```bash
sivtr share create --to peer             # create/reuse this workspace's peer share; stdout = bare invite key
sivtr share accept --as desk <invite>  # name a peer share in this workspace (git-remote style)
sivtr share grants|revoke --peer # inspect or revoke peer grants on this workspace share
sivtr s desk:terminal --status failure --latest 5 --refs
sivtr serve status            # daemon identity + share/peer counts
sivtr ws list                 # local workspace origin labels
```

Groups (mesh: every member publishes their memory to the group):
```bash
sivtr group create team         # create group + share current workspace
sivtr group invite team         # reusable join link (expires, optional --max-uses)
sivtr group join <link>         # join + contribute current workspace
sivtr group list / members team # roster with last-seen
sivtr group remove team alice   # owner kicks (members self-heal on next sync)
sivtr group leave team          # leave; owner leaving disbands the group
sivtr s team:terminal "q"       # fan out to all members, merged
sivtr s team/alice:terminal "q" # one member (group/member scope form)
```
Group membership is a roster overlay on share/grant/mount: join = one multi-use invite with the owner, mirror roster locally, grant every member read on your group share. Owner is the roster source of truth; members pull-sync on a 5-min TTL (`GroupSync`), kicked devices drop the group on the next sync. `team:` refs are qualified per member (`team/alice:...`) so `show`/`zoom`/`nav` round-trip.

State lives under the single home (`SIVTR_HOME` override, else `~/.sivtr` on every platform): `config.toml`, `sets/`, `workspaces/`, `cache/archive.db`, `identity.key`, `remote-state.db`, `daemon.json`, `daemon.lock`, `daemon.log`. Legacy platform config/state paths are migrated by `sivtr doctor --fix`.

## Diagnostics

```bash
sivtr doctor        # Check binary, config, session logs, hooks, providers, clipboard
sivtr init show     # Show which shell hooks are installed
sivtr init uninstall # Remove all shell hooks
```

Run `sivtr doctor` after any installation or when troubleshooting.
