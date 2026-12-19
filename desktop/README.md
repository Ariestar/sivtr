# sivtr desktop console (Native Shell)

Native NSH (TSX + Rust extension) desktop workspace for sivtr. It replaces the
removed Next.js `web/` app and covers the console surface: Library (home),
Session reader, Studio workbench (including cloud panels), Shares, Cloud, and
Settings. Overview is removed; Studio opens from a session or the Session menu.
Public hosted share pages remain a separate Cloudflare Worker in
`deploy/cloudflare-share`.

The app uses the native desktop language: the system UI font for chrome, labels
and prose, IBM Plex Mono for data only, a resizable sidebar with footer
navigation, a 48px per-screen toolbar and a shared sync status popover, native
application menus, keyboard shortcuts and a command palette, and flat
hairline-separated sections on Shares, Cloud and Settings. Appearance follows
the OS by default (`appearance: "system"` in `nsh.json`) and can be switched
from View → Appearance or the command palette.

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
nsh test           # Rust tests, ported TypeScript tests, headless App tests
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
assets/
  fonts/                IBM Plex Mono 400/600 and retained Inter WOFF2 files (chrome uses the system UI font)
  icons/                Lucide 24x24 stroke SVGs (vendored, tinted via Image)
  icon.png              generated app icon
ext/sivtr-native/       Rust nshm: local daemon IPC bridge + MessagePack decode
src/
  lib/                  ported domain logic and tests
  api/                  in-process /api/* dispatcher, route validation/projection and contract tests
  ui/                   NSH primitives: Panel, Button/IconButton/GlyphButton, Icon, TextInput, Select, Badge,
                        StatusStamp, Tabs/Segmented, Modal/ConfirmDialog, EmptyState/ErrorState/Skeleton,
                        ToastHost, Scroll helpers, SessionRow
  app/                  signal router and shared state (shell-state, library-state, cloud-state), AppShell
                        (resizable sidebar + footer/mobile navigation), RouteToolbar/SidebarToggle,
                        SyncStatus toolbar chip + popover, native menus/shortcuts (commands.ts),
                        command palette
  console/              pure presentation models and shared controls for Library, Session, Shares, Cloud
                        and Settings, plus their tests
  screens/              library, session, studio, shares, cloud, settings (overview removed)
  studio/               Studio workbench, inspector, reader, attachments, branches, share, cloud panels
```

## Native shell behavior

- **Library home:** at `>= 1100px` three panes: sidebar, resizable session list
  and reader pane. Between 900–1099px the list fills the workspace and activating
  a row opens the Session route; below 900px the sidebar is replaced by a 48px
  bottom navigation bar. Rows support selection, keyboard Up/Down + Enter, and a
  context menu (Open, Open in Studio, Copy ID, Copy source path, Restore, Remove
  local copy).
- **Menus, shortcuts and palette:** the native application menu (File, Edit,
  View, Session, Window) exposes Command Palette (`mod+k`), Search Library
  (`mod+f`), Sync Now (`mod+shift+s`), sidebar toggle (`mod+b`), Library / Shares
  / Cloud (`mod+1/2/3`), Settings (`mod+,`), Open Selected in Studio (`mod+e`),
  session actions, and System / Light / Dark appearance. The same commands are
  searchable in the command palette.
- **Sync status:** the toolbar chip opens a popover with connected/remote state,
  changed/missing/cloud-only counts, generation, Sync now (`POST /api/sync`), and
  Open Cloud.
- **Studio:** not a sidebar destination. Open it from a session's Open Studio
  button, the Session menu, `mod+e`, or the palette (`/studio` route).
- **Shares:** flat list with header/count strip, table of ID, Scope, Recipient,
  Mode, Status, Expires and revoke/detach action; peer shares stay read-only and
  point to `sivtr share grants`.
- **Cloud:** native sync center with status header, connected summary and coverage,
  queue and connection sections, or a local-only instructive state with the
  `sivtr sync init --remote file:///path/to/sivtr-cloud` command, copy and retry.
- **Settings:** native preferences with a category navigation column and flat
  sections (Cloud, Object storage, Credentials, Capture & sync, Editor & hotkey,
  MCP & embedding, Local archive), a sticky status/save bar, native inputs,
  selects and checkbox rows, OS-keychain credential clearing, and confirmation
  dialogs for vacuum/prune. Opens from the sidebar footer, `mod+,`, or palette.
- **Window sizing:** `nsh.json` defaults to `1200x720` content (`360x600`
  minimum) so the sidebar footer and Settings remain above the taskbar on common
  `1280x720` / `1280x800` logical displays (including scaled Windows laptops).

## Native backend bridge

`import { Backend } from "sivtr-native"` exposes:

- `Backend.request(requestJson: string): Promise<string>` — sends one externally-tagged
  local daemon request (`"WebStats"`, `{"WebSessions":{...}}`, `{"Studio":{"request":{...}}}`,
  `{"StudioCloud":{"request":{...}}}`, ...) over named pipe / Unix socket / TCP using
  protocol version 8 and the credentials in `<SIVTR_HOME>/daemon.json`. Starts the daemon
  with `sivtr serve start` when its state is missing/stale, and retries once with
  `sivtr serve restart` after a connection failure. Returns the unwrapped inner JSON
  (`WebStats`, `WebSessions`, `WebSession`, `WebSessionRecords`, `WebJson`, `Studio`) as a
  string; `Error` envelopes reject without echoing the daemon token. The `Web*` and
  `Studio` request names are the existing local daemon protocol shared with the CLI and
  are intentionally unchanged.
- `Backend.decodeMsgpackBase64(encoded: string): string` — decodes base64 MessagePack
  record blobs (rmp-serde -> serde_json::Value -> JSON string) for `getSessionRecordPage`.

On Windows the CLI launcher restricts handle inheritance to a NUL stdio handle, so the
detached daemon never keeps the NSH host's pipes open after `serve start` exits.

### CLI lookup

The extension resolves the `sivtr` binary in this order:

1. `SIVTR_BIN` environment variable.
2. A sibling `sivtr-cli(.exe)`, then `bin/sivtr(.exe)`, then a sibling `sivtr(.exe)` unless
   that path is the running app itself (the packaged app is also named `sivtr.exe`, so a
   same-named sibling would recurse and is skipped).
3. Walking ancestors of cwd and the executable for
   `target/debug/sivtr(.exe)` / `target/release/sivtr(.exe)`.
4. `PATH`.

Scratch binaries live in the repo's `target/debug/sivtr.exe`. Running from the repo with a built
`target/debug` or `target/release` binary works without extra setup. A packaged build currently
needs either `sivtr` on `PATH`, `SIVTR_BIN` set, or the CLI copied beside the app as
`sivtr-cli.exe` (or into `bin/sivtr.exe`); the package command does not yet embed the sidecar
automatically.

## Local API layer

`src/api/index.ts` installs `apiFetch` as the transport for `src/lib/utils.ts#fetchJson`.
Ported UI/domain modules keep calling `fetchJson("/api/studio", { method: "POST", ... })`
unchanged; the dispatcher builds a same-origin loopback `Request` and calls the ported
route handlers in-process. Every route keeps its old validation, allowlists, projections,
and error status/message semantics:

`/api/sessions`, `/api/session`, `/api/session/records`, `/api/session/offload`,
`/api/session/restore`, `/api/cloud`, `/api/cloud/catalog`, `/api/cloud/credentials`,
`/api/config`, `/api/search`, `/api/shares`, `/api/storage`, `/api/sync`, `/api/system`,
`/api/studio`, `/api/studio/cloud`.

Studio and cloud operations still go through daemon `LocalRequest::Studio` /
`StudioCloud`; no privileged operations were added. The cloud contract tests omit the old
Next multi-tenant middleware test and env-mutating tenant test (desktop requests are always
loopback in-process).

## Domain notes

- `cn` is a local class joiner (no clsx/tailwind-merge); NSH resolves classes natively and
  later classes win.
- `conversation-view.ts` is ported as pure filter/count helpers for native rendering rather
  than HTML/CSS/script strings; the public share Worker owns its separate HTML renderer in
  `deploy/cloudflare-share/src/conversation-view.ts`.
- `studio-attachments.ts#saveOpaqueDownload` writes verified bytes to
  `<process.dataDir>/downloads/<filename>` because NSH has no browser download anchor;
  `executeAttachmentDownloads` accepts an injectable sync/async save callback.
- `src/lib/daemon.ts` wraps `Backend.request`; `sivtr.ts` uses `Backend.decodeMsgpackBase64`
  and keeps strict session row parsing and response shapes.
- NSH text wraps long unbroken strings inside their box; use flex `shrink`/`flex-1` on
  truncating `Text` children in `flex-row` containers (NSH defaults `flexShrink` to 0).
- Typography: UI chrome, labels and prose use `system-ui, sans-serif`; IBM Plex Mono is
  reserved for identifiers, paths, counts, time values and code.

## Verification and isolation

`nsh test` runs Rust `cargo test`, the ported TypeScript tests, the headless
`App.test.tsx` shell/Library/Session tests, the console screen tests
(`src/console/screens.test.tsx`) and the Studio/cloud panel tests (fake backend). Check
exact current counts with `nsh test`; the migration and native-restyle verification
records are in `docs/session-studio-tasks.md`. When exercising the real daemon/CLI
manually, always use a temporary `SIVTR_HOME` under `%TEMP%` (see
`scripts/safe-test-home.ps1`) plus provider env overrides and `SIVTR_DAEMON_OFFLINE=1`;
never the real profile.

## Public hosted share pages

The Cloudflare Worker in `deploy/cloudflare-share/` stores encrypted hosted share bundles
in R2 and renders read-only public pages at `https://sivtr.pages.dev/s/<capability>`. It is
independent of the desktop app and keeps its own renderer and token bundle.
