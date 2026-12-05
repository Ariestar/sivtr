# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Next.js + shadcn/ui + Tailwind CSS + TanStack Query. App Router is preferred so the web app can serve both the authenticated workspace UI and public share pages from one codebase. Use mature component primitives from shadcn/ui (Radix-based) rather than hand-rolled UI widgets.

The existing Rust CLI and `sivtr-core` remain the ingestion and archive layer. The web app is the unified visual and management surface over the same session-history model.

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
- The web app is the place to inspect sync state, resolve conflicts, browse and search history, manage shares, and administer storage.

## Capabilities and Constraints

- Cloud-first: the cloud catalog is authoritative; local state is a rebuildable cache.
- Unified model: one session-history catalog, one sync engine, one sharing primitive.
- Managed-key boundary: the service manages keys and performs server-side decryption to enable server-side search and product features. This is a deliberate trust decision and must be communicated clearly in the UI.
- End state must remove old compatibility surfaces instead of keeping aliases for backup, publish, or legacy local sync commands. Peer sharing and groups remain first-class transports; they are not compatibility shims.
- Use mature component libraries and established patterns. Do not hand-roll base UI primitives.
- The web app should present three linked views of the same data: personal history, team/shared spaces, and cloud-drive style library/capacity management.
- CLI workflows must remain usable for capture and automation; the web app manages and presents the resulting history.
- The existing Rust CLI cloud implementation already exercises catalog push/pull, stale-cache refresh, per-session keys in earlier iterations, and capability attach/revoke; its final security model will be reconciled with the managed-key decision.

## Brand Commitments

- Product name: `sivtr`.
- Voice: precise, calm, technical, and direct.
- Avoid claims of zero-knowledge or unbreakable privacy because the chosen model uses managed keys and server-side decryption.
- Do not revive the removed `share-web` publication UI or its terminology.

## Evidence on Hand

- Rust workspace and CLI in this repository.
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
- The web app manages and explains the system; the CLI captures and automates it.

## Accessibility & Inclusion

Use accessible primitives from the chosen component library, preserve keyboard navigation and visible focus, and keep status information legible without relying on color alone. No additional product-specific accessibility requirement has been confirmed.
