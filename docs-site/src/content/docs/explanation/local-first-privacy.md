---
title: Local-first and Privacy
description: How sivtr keeps agent memory, terminal output, and transcripts under local user control.
---

`sivtr` is designed around local agent memory. Terminal output, shell session logs, and agent transcripts can contain secrets, private code, credentials, internal URLs, and unfinished reasoning. The default posture is to keep that data on the machine that already produced it.

## Local by default

`sivtr` reads and writes local files and databases:

- shell session logs from shell integration;
- the unified session archive (`archive.db`), including one-shot terminal captures;
- provider-owned agent transcript files or databases;
- local config under the single home (`~/.sivtr`).

It does not provide a hosted transcript service by default.

## The local archive

Terminal captures and agent sessions live in one local SQLite archive (`cache/archive.db`) under sivtr's home directory. Nothing leaves the machine in the process. Native session files remain the source of truth: the sync engine reads them locally, and session-addressed loads self-heal by parsing the native file when the archive copy is missing or stale.
## Explicit remote share

Cross-device memory access is also opt-in. Nothing leaves the machine until you create a share (`sivtr share` / `share add`), issue an invite (`share invite`), and a peer redeems it:

```bash
sivtr share                   # interactive; create share only
sivtr share invite alice-desk # single-use invite (stdout = bare key)
sivtr remote add desk <invite> # peer names the remote in their workspace
```

Remote access is read-only. Secret redaction is on by default before records leave the device (`--no-redact` to disable for a share). Invites expire (default `10m`). Transport between daemons is encrypted iroh. Local-first remains the default: unregistered origins error.

Full guide: [Remote Access](/usage/remote-access/).

`sivtr share create` is the browser-sharing boundary: it creates a capability with an explicit scope, optional expiry, and recipient. The capability is stored on the encrypted cloud remote; the read-only web link renders only the sessions inside that scope. The share host uses a managed key and performs server-side decryption, so links are bearer credentials until they expire or the owner runs `sivtr share revoke`. Raw WorkSets, WorkRefs, `cwd`, and session paths remain local.

Guide: [Share session history](/usage/remote-access/).

## Clipboard is an output boundary

Copy commands place selected text on the system clipboard:

```bash
sivtr copy out
sivtr copy claude out
```

Treat clipboard contents as shared with your desktop environment and clipboard managers. Use `--print` to inspect text before copying sensitive content in risky contexts.

## Good operational habits

- Treat the archive like the source transcripts: it holds the same sensitive text, so protect its location and access.
- Review copied text before pasting it into public chats, issues, hosted agents, or external AI tools.
- Use line and regex filters to copy only the necessary evidence.
- Prefer `--format json` / `--refs` search output for tooling, but remember JSON content can still include sensitive text.
- Prefer short-lived invites and revoke grants (`sivtr share revoke`) when collaboration ends.

