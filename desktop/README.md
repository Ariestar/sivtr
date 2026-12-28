# sivtr desktop console (Native Shell)

Native NSH (TSX + Rust extension) attention-first ADE for sivtr. Navigator,
Conversation Surface and one Live graph organize the foreground work; Home,
Inbox, Tasks, History, Terminal, Replica and Settings remain secondary screens.
Public hosted share pages remain a separate Cloudflare Worker in
`deploy/cloudflare-share`.

The app uses the native desktop language: the system UI font for chrome, labels
and prose, IBM Plex Mono for data only, a resizable sidebar, a 48px toolbar
with a Thread sync chip, native application menus, keyboard shortcuts and a
command palette. Appearance follows the OS by default (`appearance: "system"`
in `nsh.json`) and can be switched from View → Appearance or the command palette.

## Requirements

- **NSH 0.11.0** (`nsh`): on Windows install it with Scoop (`scoop install nsh`);
  on Linux and macOS install the matching NSH 0.11.0 release (CI uses
  `native-shell/setup-nsh`). `nsh package --target <os>` can only package the OS
  it runs on.
- A Rust toolchain for `ext/sivtr-native` (the NSH `nshm` extension) and the
  packaged runner; native packaging also needs the platform build tools (Visual
  Studio Build Tools and LLVM/libclang for bindgen on Windows; `libgtk-4-dev`,
  `libwebkitgtk-6.0-dev`, `libclang-dev` and `clang` on Linux; Xcode Command
  Line Tools on macOS).
- The `sivtr` CLI and local daemon (protocol version 10) for live data. The
  packaging script builds the CLI and ships it beside the packaged executable;
  see **CLI lookup** below.

## Commands

Run from this directory (`desktop/`):

```sh
nsh check          # TypeScript check + Rust extension cargo check
nsh test           # Rust tests, TypeScript tests and headless App tests
nsh build          # Bundle App.tsx into .nsh/out
nsh run            # Development host with hot reload
nsh package --target windows   # Windows app directory + .zip (and Inno Setup script)
nsh package --target linux     # Linux app directory + .tar.gz
nsh package --target macos     # macOS .app (unsigned without --sign)
cargo test --manifest-path ext/sivtr-native/Cargo.toml
```

The raw `nsh package` targets leave the CLI out of the package. For a complete
native package, run the CI wrapper from the repository root (it builds the
`sivtr` CLI, runs `nsh check`, packages the host target, stages the CLI at
`bin/sivtr(.exe)` inside the package, verifies the Rust extension and CLI, and
writes archives under `desktop/.nsh/out/dist/`):

```sh
pwsh ./scripts/ci/package-desktop.ps1 -Target windows   # or linux / macos
```

The first headless runner build can take several minutes. `.nsh/` and `target/`
(including `ext/sivtr-native/target/`) are generated and ignored.

## Packaging CI

`.github/workflows/desktop.yml` packages the desktop console on GitHub-hosted
Windows, Linux (Ubuntu 24.04, the GTK 4.14 / glibc 2.39 baseline) and macOS
runners with NSH 0.11.0 (`native-shell/setup-nsh`) and Rust stable. It runs on
desktop changes and `workflow_dispatch`, verifies `nsh check`, packages the
native target for each leg (never `web`) and uploads the archives as workflow
artifacts. It does not sign or publish anything.

The packaged app links `ext/sivtr-native` into the NSH runner and stages the
`sivtr` CLI where the extension resolves it:

| Target | App package | Bundled CLI |
|---|---|---|
| Windows | `sivtr/` with `sivtr.exe`, `nsh/`, `.zip` | `sivtr/bin/sivtr.exe` |
| Linux | `sivtr/` with `sivtr`, `nsh/`, `.desktop`, icon, `.tar.gz` | `sivtr/bin/sivtr` |
| macOS | `sivtr.app` (unsigned `.app`, zipped) | `sivtr.app/Contents/MacOS/bin/sivtr` |

Archive names are `sivtr-<version>-<target>-<arch>.zip` (Windows/macOS) and
`sivtr-<version>-linux-<arch>.tar.gz`; an Inno Setup installer is also rebuilt
with the bundled CLI when Inno Setup 6 is installed on the Windows runner. The
script creates and removes its own temporary `SIVTR_HOME` and never touches the
user profile.

## Layout

```text
App.tsx                 entry: registers IBM Plex Mono faces, installs the local API transport, mounts Window #main
theme.json              theme tokens (cssVars light/dark: system-ui sans, IBM Plex Mono, background/card/surface/
                        sidebar/selection/ink/muted/rule/verified/warn/danger)
nsh.json                name, id, version, icon, appearance: system, tailwind fonts/shadow, window defaults (1200x720)
assets/                 fonts, Lucide icons, generated application icon
ext/sivtr-native/       Rust nshm: local daemon IPC bridge
src/
  api/                  in-process /api/thread validation and contract tests
  ui/                   NSH primitives (buttons, icon, inputs, dialogs, tabs, toast, scroll, panels)
  app/                  attention-controller (Surface focus/Peek/Live graph), signal router, shell, Thread/attention state, toolbar, command palette, commands
  console/              Thread/activity and Settings presentation models/controls
  screens/              work-sidebar (Navigator), work-home, Thread Surface, Live graph/Peek, agent-connect, Composer, Inbox/Tasks,
                        Terminal history, history list and Replica, settings.tsx (cloud, storage, credentials, capture, editor/hotkey, MCP, embedding, archive)
  lib/                  Thread client/types, daemon bridge, app config, local sivtr API helpers, utils
```

## Native shell behavior

- **Attention Shell:** three regions. **Navigator** (left) is the persistent work switcher: Needs you at the top, stable project/workspace groups of Threads, and a quiet collapsed Working summary at the bottom. **Surface** (centre) is the Conversation mainline; an explicitly promoted Activity, Terminal, Changes or expanded graph temporarily focuses here with a Back-to-Conversation bar. **Live graph** (right) is one topology over all agents, subagents, terminals and tool calls in the foreground Thread, plus a compact Changes summary; it is collapsible independently. There is no persistent Conversation/Terminal/Changes tab strip.
- **Peek vs Focus:** the same Activity data has three graph scales — inline delegation summary, compact Live graph and expanded center graph. Clicking any node enters **Peek** in the rail without changing the central draft, scroll or Surface. Promote makes that node a temporary central focus; Escape/back unwinds one level. Version history and Fork/Merge/Split/Share live behind More/History rather than competing with the default workspace.
- **Work / Home:** focused work chooser over active/recent Threads and Needs you. Background activity never selects another Thread. **History** remains the secondary Thread browser; Terminal history remains a global source view.
- **Tasks** are optional, device-local groups of Threads. Unlinking or finishing a task never changes its Threads.
- **Inbox** lists live ACP permission requests, unresolved root failures, and results explicitly watched for review. Inspect the tool details before granting a permission. A response is sent only to the original waiting call; it cannot be replayed. Quiet Threads remain accessible here but do not contribute to the attention badge.
- **Return:** use the Inbox shortcut (Mod+Shift+I) or any interruption, then Return to focus (Mod+Shift+Backspace) to unwind. Navigator keeps your work structure stable; Surface/Peek, drafts, selected Turns, Version, page and position are restored on this device for the session.
- **Thread Surface:** Conversation is a T3-informed transcript: right-aligned user bubbles, plain assistant prose with muted author metadata, grouped tool activity (`Ran 2 commands · Edited 1 file`), and a compact live Working row with composer Stop. Raw tool traces stay in Live graph/Peek. Focus (Zen) hides the periphery as an optional aid; the default layout already keeps background work quiet. Subagent detail depends on provider-emitted structured identifiers, never on guessing from message text.
- **Connect agent:** the composer's **Connect agent** dialog asks the local daemon for an `agent_catalog` of installed coding agents (Claude Code, Codex, OpenCode, Cursor), non-interactive sign-in state and an ACP argv (`claude-agent-acp`, `codex-acp`, native `opencode acp`, `cursor-agent acp`, or a `bunx`/`npx` adapter fallback). Connecting saves a local Execution profile and fills provider/command/cwd; it never stores credentials or consent. Custom ACP commands remain under Execution settings.
- **Agent:** specify local node, provider, participant, absolute working directory and ACP argv. Plan before sending. New Thread can record the project folder, which defaults the composer cwd. Concurrent participants must use non-overlapping directories. An independent new session gets only explicitly selected Turns, never the entire transcript. Use separate worktrees for concurrent writes; directory checks are not a sandbox.
- **Execution profiles:** save a provider, explicit argv and optional local stdio MCP servers on this device. Do not enter credentials in saved arguments. Loading a profile clears consent. Changing the server list invalidates session reuse. The application never reads another program's MCP configuration.
- **Handoff:** select Turns from another Thread, review their exact redacted text in the destination composer and confirm before sending. This starts an independent session. The server rechecks the digest and pinned addresses before dispatch. A local-only source cannot be copied into a cloud-backed destination. The reviewed text becomes part of the destination prompt.
- **Changes:** expand the Git section for a local Run to inspect branch, staged, unstaged and untracked changes. This describes the working directory when inspected, not attribution to the agent. It does not apply patches or stage files.
- **Terminal:** an explicit command starts an owned PTY. Select its activity to inspect the output tail, send input or stop it. This is a local terminal, not a sandbox. Other agents' shell calls are inspection-only.
- **Workline** rendering: message text renders Markdown (headings, lists, code
    blocks, blockquotes, tables, emphasis, inline code, links) and inline/block
    math; a built-in TeX-to-Unicode converter covers common LaTeX notation
    (Greek/operators/relations, fractions, roots, scripts, matrices, common
    functions) without external dependencies.
- **Replica:** cloud sync status/direction controls; sync calls
  `{"op":"thread_sync",...}`. The screen reads actual cloud status through the
  daemon `CloudStatus` request: unconfigured Threads show `local` instead of
  `cloud-backed`/`pending`, and sync controls are disabled until a remote is
  configured. Per-Thread replication policy is `cloud-backed` or `local-only`.
- **Settings:** native preferences with a fixed full-height right-side section
  navigation rail on desktop (top rail on narrow windows) and flat sections
  (Cloud & sync, Capture, Editor & hotkey, MCP & embedding,
  Storage & diagnostics). Cloud & sync configures the remote, S3 region/endpoint,
  attachment policy, library key (generate/import/fingerprint), connection test
  and S3 keychain credentials through daemon setup operations; the desktop never
  writes `cloud.toml` or key files directly. Includes a sticky status/save bar,
  native inputs, selects and checkbox rows, and confirmation dialogs for
  vacuum/prune. Opens from the sidebar footer, `mod+,`, or palette.
- **Menus, shortcuts and palette:** native application menus expose Command
  Palette (`mod+k`), Thread search, Sync Now, sidebar toggle, Settings and
  appearance mode. The same commands are searchable in the command palette.
  Every screen toolbar includes the sidebar toggle at wide widths.
- **Window sizing:** `nsh.json` defaults to `1200x720` content (`360x600`
  minimum).

## Native backend bridge

`import { Backend } from "sivtr-native"` exposes:

- `Backend.request(requestJson: string): Promise<string>` — sends one
  externally-tagged local daemon request (`"SystemInfo"`, `{"Thread":{"request":{...}}}`,
  `{"CloudStatus":{...}}`, `{"StorageAction":{...}}`, ...) over named
  pipe / Unix socket / TCP using protocol version 10 and the credentials in
  `<SIVTR_HOME>/daemon.json`. Starts the daemon with `sivtr serve start` when
  its state is missing/stale, and retries once with `sivtr serve restart` after
  a connection failure. Returns the unwrapped inner JSON response as a string;
  `Error` envelopes reject without echoing the daemon token.

On Windows the CLI launcher restricts handle inheritance to a NUL stdio handle,
so the detached daemon never keeps the NSH host's pipes open after `serve start`
exits.

### CLI lookup

Packaged builds ship the `sivtr` CLI at `bin/sivtr(.exe)` beside the packaged
executable:

- Windows: `<app>/bin/sivtr.exe` next to `<app>/sivtr.exe`.
- Linux: `<app>/bin/sivtr` next to `<app>/sivtr`.
- macOS: `sivtr.app/Contents/MacOS/bin/sivtr` next to
  `sivtr.app/Contents/MacOS/sivtr`.

The extension resolves the CLI in this order:

1. `SIVTR_BIN` environment variable.
2. A sibling `sivtr-cli(.exe)`, then `bin/sivtr(.exe)` beside the running
   executable (the packaged layout above), then a sibling `sivtr(.exe)` unless
   that path is the running app itself.
3. Development builds: ancestors of the executable and cwd for
   `target/debug/sivtr(.exe)` / `target/release/sivtr(.exe)`, then `PATH`.

## Local API layer

`src/api/index.ts` installs `apiFetch` as the transport for `src/lib/utils.ts#fetchJson`.
The single route builds a same-origin loopback `Request` and calls its handler in-process:

- `POST /api/thread` — validated Thread operation envelope forwarded to
  `LocalRequest::Thread` (same-origin + field allowlists).

Settings and Replica call the typed helpers in `src/lib/sivtr.ts` and
`src/lib/app-config.ts` directly; those helpers send `Config*`, `SystemInfo`,
`Storage*`, `CloudStatus` and `Credentials*` daemon requests over the bridge.

## Domain notes

- `cn` is a local class joiner (no clsx/tailwind-merge); NSH resolves classes
  natively and later classes win.
- NSH text wraps long unbroken strings inside their box; use flex `shrink`/`flex-1` on
  truncating `Text` children in `flex-row` containers (NSH defaults `flexShrink` to 0).
- Typography: UI chrome, labels and prose use `system-ui, sans-serif`; IBM Plex Mono is
  reserved for identifiers, paths, counts, time values and code.

## Verification and isolation

`nsh test` runs Rust extension tests, TypeScript contract tests and the headless
`App.test.tsx` shell/Thread workspace tests. Check exact current counts with
`nsh test`. The packaging script always runs with its own temporary
`SIVTR_HOME` under the system temp directory and removes it afterwards. When
exercising the real daemon/CLI manually, always use a temporary `SIVTR_HOME`
under `%TEMP%` (see `scripts/safe-test-home.ps1`) plus provider env overrides
and `SIVTR_DAEMON_OFFLINE=1`; never the real profile.

## Public hosted share pages

The Cloudflare Worker in `deploy/cloudflare-share/` stores encrypted hosted share bundles
in R2 and renders read-only public pages at `https://sivtr.pages.dev/s/<capability>`. It is
independent of the desktop app and keeps its own renderer and token bundle.
