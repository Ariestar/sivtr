# sivtr desktop console (Native Shell)

Native NSH (TSX + Rust extension) desktop workspace for sivtr. It is a client
for the Thread model: Home Shelf → All Threads / Archive → Thread Room
(Timeline, Versions, Studio edit mode, Share) plus Replica and global Settings. The
old Library / Studio / Cloud / Shares silos, session screens and compatibility
routes are removed. Public hosted share pages remain a separate Cloudflare
Worker in `deploy/cloudflare-share`.

The app uses the native desktop language: the system UI font for chrome, labels
and prose, IBM Plex Mono for data only, a resizable sidebar, a 48px toolbar
with a Thread sync chip, native application menus, keyboard shortcuts and a
command palette. Appearance follows the OS by default (`appearance: "system"`
in `nsh.json`) and can be switched from View → Appearance or the command palette.

## Requirements

- **NSH 0.10.1** (`nsh`): on Windows install it with Scoop (`scoop install nsh`);
  other platforms install the matching NSH 0.10.1 release.
- A Rust toolchain for `ext/sivtr-native` (the NSH `nshm` extension).
- The `sivtr` CLI and local daemon (protocol version 8) for live data. See
  **CLI lookup** below for where the app finds the binary.

## Commands

Run from this directory (`desktop/`):

```sh
nsh check          # TypeScript check + Rust extension cargo check
nsh test           # Rust tests, TypeScript tests and headless App tests
nsh build          # Bundle App.tsx into .nsh/out
nsh run            # Development host with hot reload
nsh package        # Package an installable app from the prebuilt runtime
cargo test --manifest-path ext/sivtr-native/Cargo.toml
```

The first headless runner build can take several minutes. `.nsh/` and `target/`
(including `ext/sivtr-native/target/`) are generated and ignored.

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
  app/                  signal router (home/threads/archive/replica/settings), shell, Thread state, toolbar, command palette, commands
  console/              Thread and Settings presentation models/controls
  screens/              threads.tsx (Home shelf, Thread list, Thread Room, Replica),
                        settings.tsx (cloud, storage, credentials, capture, editor/hotkey, MCP, embedding, archive)
  lib/                  Thread client/types, daemon bridge, app config, local sivtr API helpers, utils
```

## Native shell behavior

- **Home / Thread pool:** sidebar has `Home`, `All Threads`, `Archive`, and
  footer `Replica` / `Settings`; there is no Space layer and no Workspace
  navigation tree. Workspaces are Thread tags shown as filter chips/list groups.
  Home shows the Live Shelf (pinned + running cards) and Recent Threads. All
  Threads has Prev/Next offset pagination and two
  sticky, same-level, full-width section headers: `Main` (pinned Threads and
  Threads with a running agent Run, streaming first; non-collapsible) and
  `Threads` (collapsible) containing collapsible workspace groups including
  `No workspace`. Runs are node-local while Thread data syncs across devices.
  Active rows use a muted symbol (spinner while a Run is running, Pin for
  pinned Threads); there are no `bound`/`imported` badges. Collapse state is
  remembered per device and the selected Thread stays visible in a collapsed
  group. Workspace filtering is multi-select: All workspaces selects every
  workspace; clearing individual entries narrows the list to the selected
  subset. Thread detail has `Workline` and top-tab `Versions`; the Versions tab
  draws a continuous Canvas lane graph with Head/relation badges and
  View/Restore/Fork actions. Thread data is cached per Thread/page and
  stale-revalidated so switching Threads keeps the previous view until fresh
  data arrives instead of flashing a skeleton. Share and the Thread editor open
  as focused modals; all other actions are flat in the header. Turn numbering
  starts at 1; the Turn timeline also
  uses Prev/Next pages. Each Turn has a selection checkbox (plus page select);
  the global Selection bar composes, merges or snapshot-shares selected Turns
  across Threads. The Run banner shows the latest node-local agent Run
  (provider, session, base/last Version, node, cwd, status); there is no manual
  Bind/Unbind UI. Continue plans `resume`, `resume_with_delta` (append-only
  Version: same native session, only delta Turns) or `replay` (new native
  session seeded from selected Turns); `Plan only` checks that decision,
  while an explicit ACP argv command + `Start live` runs
  `thread_continue_stream_start` and polls `thread_stream_poll`, streaming
  `session/update` chunks into the Workline until the new Turn/Version commits.
  Requests send target Version, node target, absolute cwd, provider, ACP
  command, prompt and consent. Pin/Unpin updates Thread metadata; fork,
  merge/cherry-pick, continue, restore, labels, archive/delete and Version
  snapshot share call the Thread core through `POST /api/thread`.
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

The extension resolves the `sivtr` binary in this order:

1. `SIVTR_BIN` environment variable.
2. A sibling `sivtr-cli(.exe)`, then `bin/sivtr(.exe)`, then a sibling `sivtr(.exe)` unless
   that path is the running app itself (the packaged app is also named `sivtr.exe`, so a
   same-named sibling would recurse and is skipped).
3. Walking ancestors of cwd and the executable for
   `target/debug/sivtr(.exe)` / `target/release/sivtr(.exe)`.
4. `PATH`.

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
`nsh test`. When exercising the real daemon/CLI manually, always use a temporary
`SIVTR_HOME` under `%TEMP%` (see `scripts/safe-test-home.ps1`) plus provider env
overrides and `SIVTR_DAEMON_OFFLINE=1`; never the real profile.

## Public hosted share pages

The Cloudflare Worker in `deploy/cloudflare-share/` stores encrypted hosted share bundles
in R2 and renders read-only public pages at `https://sivtr.pages.dev/s/<capability>`. It is
independent of the desktop app and keeps its own renderer and token bundle.
