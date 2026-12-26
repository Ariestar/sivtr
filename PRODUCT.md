# Product

<!-- impeccable:product-schema 1 -->

## Platform

desktop

## Stack

Native Shell (NSH 0.10.1) desktop app: TSX UI in `desktop/` with a Rust `nshm` extension (`desktop/ext/sivtr-native`) bridging the local daemon over protocol 8. `desktop/src/ui/*` provides the console primitives over NSH views; `desktop/theme.json` owns the light/dark tokens; `desktop/src/api/*` keeps the `/api/*` route behavior in-process over the same local daemon requests (`LocalRequest::Web*`, `Studio`, `StudioCloud`). Build and verify from `desktop/` with `nsh check`, `nsh test`, `nsh build`, `nsh run`, and `nsh package`; on Windows install NSH with `scoop install nsh`. Public hosted share pages remain a separate Cloudflare Worker in `deploy/cloudflare-share`. The packaged app currently resolves the `sivtr` CLI via `SIVTR_BIN`, a sibling binary, repo `target/debug|release` ancestors, or `PATH`.

The existing Rust CLI, TUI, and `sivtr-core` remain the ingestion and archive layer. The desktop console is the unified visual and management surface over the same session-history model.

## Users

The product serves three overlapping audiences:

- Developers who need to manage personal AI coding-session history across devices: browse, search, share, sync, and recover context.
- Teams that need to share authorized session knowledge and collaborate around a common history space.
- Individuals who think in cloud-drive terms: upload, folder-like organization, capacity awareness, and share links.

## Product Purpose

Turn local terminal and AI coding-agent history into a managed, cloud-first workspace that can be searched, browsed, shared, and recovered from any device.

Success means a user no longer loses context when switching machines, can find evidence across sessions without opening raw files, and can share a precise slice of history without exporting transcripts by hand.

## Positioning

One unified session-history cloud: native session sources are normalized into one archive-backed model, the cloud is the authoritative store, the local machine keeps a rebuildable cache, and capability-based sharing is the single mechanism for granting access to a session, project, or library.

The product is a managed workspace, not a collection of unrelated local tools, one-off publication links, and device-only mounts.

## Operating Context

- Native sources include terminal capture and AI coding-agent sessions such as Claude Code, Codex, Cursor, OpenCode, Grok, Hermes, and Pi.
- Local ingestion still happens through shell integration, `sivtr run`, `sivtr pipe`, provider adapters, and `sivtr import sessions`.
- The Rust archive remains the materialized local cache; provider-native files and terminal logs remain sources of truth for capture.
- Cloud sync writes canonical session JSONL, compressed and encrypted content objects, and one authoritative catalog.
- Sharing uses capabilities with explicit scope, permission, expiry, and revocation.
- The desktop console is the place to inspect sync state, resolve conflicts, browse and search history, manage shares, and administer storage.

## Capabilities and Constraints

- Cloud-first: the cloud catalog is authoritative; local state is a rebuildable cache.
- Unified model: one session-history catalog, one sync engine, one sharing primitive.
- Managed-key boundary: the service manages keys and performs server-side decryption to enable server-side search and product features. This is a deliberate trust decision and must be communicated clearly in the UI.
- End state must remove old compatibility surfaces instead of keeping aliases for backup, publish, or legacy local sync commands. Peer sharing and groups remain first-class transports; they are not compatibility shims.
- Use NSH native views and `nsh/base` controls through the shared `desktop/src/ui/*` wrappers and signals/resources for state. Do not hand-roll base UI primitives.
- The desktop console should present three linked views of the same data: personal history, team/shared spaces, and cloud-drive style library/capacity management.
- CLI workflows must remain usable for capture and automation; the desktop console manages and presents the resulting history.
- The existing Rust CLI cloud implementation already exercises catalog push/pull, stale-cache refresh, per-session keys in earlier iterations, and capability attach/revoke; its final security model will be reconciled with the managed-key decision.

## Brand Commitments

- Product name: `sivtr`.
- Voice: precise, calm, technical, and direct.
- Avoid claims of zero-knowledge or unbreakable privacy because the chosen model uses managed keys and server-side decryption.
- Do not revive the removed `share-web` publication UI or its terminology.

## Evidence on Hand

- Rust workspace and CLI in this repository.
- Native NSH desktop console in `desktop/` and the public share Cloudflare Worker in `deploy/cloudflare-share/`.
- `sivtr-core` archive, provider adapters, search pipeline, workset model, and cloud sync implementation.
- Existing Astro/Starlight documentation site in `docs-site/`.
- Old `share-web` service and publication path were removed deliberately.
- Real CLI evidence exists for cloud sync into a local `file://` remote: init, push, status, stale refresh, cross-session search, capability attach, scoped search, and revoke.
- Real S3/R2/MinIO smoke test has not yet been performed.

## Product Principles

- One history model everywhere.
- Cloud state is authoritative; local state is disposable and rebuildable.
- Sharing is scoped, revocable, and explicit.
- Search is cross-session by default.
- The desktop console manages and explains the system; the CLI captures and automates it.

## Accessibility & Inclusion

Use accessible primitives from NSH / `nsh/base` and the `desktop/src/ui/*` wrappers, preserve keyboard navigation and visible focus, and keep status information legible without relying on color alone. No additional product-specific accessibility requirement has been confirmed.
