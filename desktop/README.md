# sivtr desktop console (Native Shell)

Native NSH (TSX + Rust extension) console for sivtr. It replaces the removed
Next.js `web/` app and covers the full console surface: Overview, Library,
Session detail, Studio workbench (including cloud panels), Shares, Cloud, and
Settings. Public hosted share pages remain a separate Cloudflare Worker in
`deploy/cloudflare-share`.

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
App.tsx                 entry: registers fonts, installs the local API transport, mounts Window #main
theme.json              theme tokens (cssVars light/dark: paper/card/surface/rail/ink/muted/accent/...)
nsh.json                name, id, version, icon, appearance, tailwind fonts/shadow, window defaults
assets/
  fonts/                Inter 400/500/600/700 + IBM Plex Mono 400/600 (WOFF2 latin)
  icons/                Lucide 24x24 stroke SVGs (vendored, tinted via Image)
  icon.png              generated app icon
ext/sivtr-native/       Rust nshm: local daemon IPC bridge + MessagePack decode
src/
  lib/                  ported domain logic and tests
  api/                  in-process /api/* dispatcher, route validation/projection and contract tests
  ui/                   NSH primitives: Panel, Button, Icon, TextInput, Select, Badge, StatusStamp,
                        Tabs/Segmented, Dialog/ConfirmDialog, EmptyState, Toast host, Scroll helpers,
                        SessionRow
  app/                  signal router, cloud/sync shared state, AppShell (208px rail + 48px header)
  console/              presentation models and shared controls for the six console screens
  screens/              overview, library, session, studio, shares, cloud, settings
  studio/               Studio workbench, inspector, reader, attachments, branches, share, cloud panels
```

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
2. A sibling of the current executable.
3. Walking ancestors of cwd and the executable for
   `target/debug/sivtr(.exe)` / `target/release/sivtr(.exe)`.
4. `PATH`.

Scratch binaries live in the repo's `target/debug/sivtr.exe`. The packaged app therefore
currently needs either a `sivtr` binary on `PATH`, a sibling binary, or `SIVTR_BIN` set;
running from the repo with a built `target/debug` or `target/release` binary works without
extra setup.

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

## Verification and isolation

`nsh test` runs Rust `cargo test`, the ported TypeScript tests, and the headless
`App.test.tsx` shell/Overview/Library/Session tests (fake backend). Check exact current
counts with `nsh test`; the migration verification record is in
`docs/session-studio-tasks.md`. When exercising the real daemon/CLI manually, always use a
temporary `SIVTR_HOME` under `%TEMP%` (see `scripts/safe-test-home.ps1`) plus provider env
overrides and `SIVTR_DAEMON_OFFLINE=1`; never the real profile.

## Public hosted share pages

The Cloudflare Worker in `deploy/cloudflare-share/` stores encrypted hosted share bundles
in R2 and renders read-only public pages at `https://sivtr.pages.dev/s/<capability>`. It is
independent of the desktop app and keeps its own renderer and token bundle.
