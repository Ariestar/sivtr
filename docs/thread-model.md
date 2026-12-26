# Thread model implementation

This document describes the shipped Thread model surface that replaces the
session-centric product objects described in the older
`session-lifecycle.md` / `session-studio-tasks.md` documents. The authoritative
specification remains [thread-prd.md](thread-prd.md).

## Domain and storage

- `crates/sivtr-core/src/thread/` owns the canonical `Thread`, `Version`,
  `Turn`, `Run` and `TurnProvenance` types (`model.rs`). There is no Space
  entity or Space table.
- Immutable Turn and Version manifests live in the shared Studio database
  (`studio.db`): `studio.threads`, `studio.thread_versions`,
  `studio.thread_turns`, labels/annotations, history, node-local Runs,
  legacy ref mappings and migration records.
- Turn bodies and attachments stay content-addressed in the reused Studio
  `cells` and `blobs` tables. Every read verifies cell, Turn manifest and
  Version manifest SHA-256 hashes.
- `Version.id` is the SHA-256 hash of canonical manifest bytes containing
  ordered parents, ordered Turn ids, author, timestamp, message and relation.
  Labels and annotations are metadata keyed by Version id and never rewrite
  manifest bytes.
- Runs live in `studio.thread_runs` only. They are never included in Version
  manifests, shares or cloud sync payloads. `Version.run_id` links output
  Versions to the Run that produced them; `thread_runs_one_running` enforces at
  most one active Run per Thread and participant. The default participant is `main`.

## Identity and refs

Thread refs use the existing `[scope:]path[/at]` grammar and `WorkPath::Thread`:

```text
thread/<thread-id>
thread/<thread-id>@<version-id>
thread/<thread-id>@<version-id>/<turn-id>
thread/<thread-id>@<version-id>/<turn-id>/pN
scope:thread/...
```

Legacy capture refs (`session/<global>/<index>`, `<provider>/<session>/<index>`)
are no longer resolved as navigation addresses: `thread_resolve` rejects them
with `invalid_ref`. Migration still records the lossless source mapping in
`studio.thread_legacy_refs` and keeps capture provenance on the Turn, but there
is no legacy-ref fallback path and no second product model.

## Operations

All surfaces (`sivtr thread`, daemon `LocalRequest::Thread`, desktop
`POST /api/thread`, MCP `sivtr_thread`) call the same core envelope
`sivtr_core::thread::execute(conn, request)`:

- `thread_list`, `thread_show`, `thread_versions`, `thread_resolve`, `thread_search`
  (`thread_list` filters by query, workspace subset, `active` (pinned or running
  Run) and `archived`, and returns workspace facets for the list filter)
- `thread_create` / `thread_import`, `thread_append`, `thread_external_append`
- `thread_fork`, `thread_merge` / `thread_cherry_pick`, `thread_compose`, `thread_split`
- `thread_edit`, `thread_mask`, `thread_replace`, `thread_exclude`, `thread_reorder`
- `thread_undo`, `thread_restore`, `thread_label`, `thread_update` (title,
  labels, tags, policy, pinned)
- `thread_archive`, `thread_delete` (reversible tombstones)
- `thread_continue_plan`, `thread_continue_stream_start`,
  `thread_continue_stream_cancel`, `thread_stream_poll`
- `thread_share`, `thread_sync`, `thread_migrate`

Invariants enforced by core:

- Head moves are compare-and-swap; stale expected heads fail with `head_conflict`
  and expose `current_head`.
- Fork creates a new Thread sharing the same Version with zero body copy and no
  inherited Runs.
- Merge/cherry-pick and compose create ordered multi-parent Versions; split
  creates a new Thread whose head Version selects a subset of Turns.
- Edit/mask/replace creates a derived Turn with `derived_from`; original Turn
  bytes are immutable. Exclude/reorder/undo/restore only create new Version
  manifests.
- Derived heads, merge, edit, exclude, reorder, restore and undo create new
  immutable Versions; existing Run history is retained. Fork/split/compose
  never inherit Runs.
- External appends require a matching Run provider/session/lease and advance
  that Run's `last_version`. A head divergence preserves the external side as a
  fork candidate instead of overwriting the target head.
- Continue plans `resume`, `resume_with_delta` or `replay`. A compatible Run
  matches participant, provider, profile fingerprint (ACP command + cwd), node, cwd and
  native session; its `last_version` Turn list must be a prefix of the target
  Version. Append-only changes send only delta Turns to the same native session
  (`resume_with_delta` via ACP `session/load`) so token prefix cache stays warm.
  Prefix-breaking edits, forks, composes and provider/device changes start a new
  native session (`replay`, ACP `session/new`) seeded only from explicitly selected Turns (none by default), never
  pretending to be the old session. Execution requires an explicit local node
  target, absolute cwd and `consent: true`.
- Run output commits as a child of the planned target Version. If the head moved
  while the agent was running, the output is preserved as a branch Version (it
  is added to Version history with `run_id`) instead of returning `head_conflict`
  and discarding the agent's work.
- Runs persist their `base_version`, `last_version`, native `session_id`, profile
  fingerprint, command, node, cwd and status (`running`, `idle`, `failed`,
  `cancelled`). Daemon startup marks orphaned `running` Runs failed so a restart
  cannot leave a Thread blocked.
- Streaming continuation (`thread_continue_stream_start` + `thread_stream_poll`
  on the daemon; `sivtr thread continue --execute --stream` on the CLI) invokes
  ACP with an argv command and forwards each `session/update` notification
  while `session/prompt` is still running. The completed Turn and Version are
  committed once, and the Run's `last_version` advances only after the stream
  finishes; polling returns ordered update batches plus the final result or
  error.
- Unknown Thread/Version/Turn ids are errors with machine-readable
  `ThreadErrorCode` values (`head_conflict`, `run_conflict`, `run_missing`,
  `lease_conflict`, `corrupt_content`, etc.).

## Local activity and attention contract

The daemon accepts `attention_snapshot` (optional Thread id), `attention_task`, `attention_policy` and `attention_answer`. Only local clients can answer. An answer contains a request id and one offered option id. An invalid, stale or duplicate answer fails. Cancellation retires the receiver. Without an interaction handler ACP requests fail closed.

ACP tools that need a product choice can issue the optional JSON-RPC request `_sivtr/request_decision` with `{question, context?, toolCallId?, options:[{kind:"choice",optionId,name}]}`. The selected option returns on that request's own id in the ACP selected/cancelled outcome shape. This is not a permission grant. Use standard `session/request_permission` for permissions. Ordinary prose is never parsed as a blocker. Provider-specific nested tool events can supply `parentToolCallId` or `_meta.parentToolCallId`, and optional arrays of tool call ids in `_meta.awaits`, `_meta.returns` or `_meta.references`. IDs are scoped to one root execution. The live view includes all open activities and the most recent 300 items of the selected Thread.

### Handoff and local tools

- `attention_preview` accepts 1–32 distinct local, fully pinned Turn addresses, not whole Threads or named remote scopes. The rendered, redacted text must fit in 128 KiB. Plan/start require the identical list and `reference_digest`, `fresh: true` and consent. A local-only source requires a local-only destination. The text is included in the new Turn; no original body or unselected Turns are copied.
- `mcp_servers` is an optional list of local stdio servers (name, command, args). Normalized configuration affects the Run profile fingerprint. Another participant's new content does not silently extend a participant's session. Inspect the seed and supply any desired Turns explicitly.
- `attention_task_activity` queries the most recent 300 activities of explicitly linked Threads. `attention_changes` is a local, on-demand read of a Run's own working directory. Neither interface starts an agent.

## Migration

`thread_migrate` is one-way and idempotent. Ordinary Thread reads call a
watermark-gated `migrate_once`: it records the legacy session high-water mark
in `studio.thread_meta`, skips archive scanning completely on repeated reads,
and only runs the migration when a new legacy session appears. Calling
`thread_migrate` explicitly forces a full idempotent pass. Session
materialization runs in one transaction per migration pass so large archives
migrate without thousands of per-session commits.

- Every archived session is materialized as a Thread with an immutable initial
  Version. Captured terminal records become one Turn per record; captured agent
  records become logical-round Turns; native agent events are grouped by the
  same round boundaries as the legacy projection.
- Legacy capture refs are recorded as `(thread, version, turn)` provenance in
  `studio.thread_legacy_refs`; source content, provenance,
  timestamps, models and attachment blobs are preserved. Legacy refs are not
  resolved at runtime (see Identity and refs).
- Existing Studio revisions stay as the content store and become Version graphs;
  views become Thread heads and Version labels, branches become forked Threads,
  checkpoints become Version labels, marks become Version annotations, and
  per-session drive policy maps to Thread replication policy.
- Corrupt or hash-mismatched archive/Studio inputs fail migration explicitly.

## Cloud and shares

- Each Thread has a replication policy: default `cloud-backed`; explicit `local-only` is the privacy
  exception and skips push/pull. Desktop reads the actual cloud status and
  labels unconfigured Threads as local instead of claiming cloud-backed
  or pending sync.
- `thread_sync` encrypts the Thread catalog and immutable Version/Turn/cell/blob
  objects over the existing cloud backend. Sync excludes Runs, leases and
  local paths. Heads only fast-forward or stay; offline divergence creates a
  fork Thread plus merge candidate and never uses last-writer-wins.
- Version snapshot shares (`thread_share`) build the existing Studio disclosure
  projection (synthetic identity, redaction, bounded attachments) for one exact
  Version and publish either a hosted frozen snapshot or a device capability
  scoped as `version:<thread>@<version>`.

## Surfaces and removed legacy layer

- The NSH desktop separates content, activity and attention. The local daemon stores activity roots, observed calls, links, policies and optional task membership outside replicated manifests. Pending permissions exist only while their ACP receiver is live. On restart, unfinished activities fail; child failures stay in the activity graph. Only unhandled root failures and watched completions become persistent inbox entries.
- A Thread Room has Focus, Glance and Inspect views. Follow explicit parent and dependency links to inspect work; the Version graph remains a separate history. See [desktop behavior](../desktop/README.md#native-shell-behavior).
  Turn checkboxes and Select page feed a cross-Thread Selection bar for
  Compose / Merge / snapshot Share; Share always works on a Version snapshot
  (selection share composes a snapshot Thread first). Turn message bodies render
  Markdown (headings, lists, fenced code, blockquotes, tables, emphasis, code
  spans, links) and math: inline `$...$`/`\(...\)`, block `$$...$$`/`\[...\]`,
  with common LaTeX converted to Unicode expressions and centered block math
  (built in, no external renderer dependency). The Run banner shows the latest
  node-local Run and status; Continue plans `Resume` / `Resume with delta` /
  `Replay` from a Version, sending the explicit node target, absolute cwd,
  provider, ACP command, prompt and consent without launching an agent process
  from the desktop route.
- All active surfaces call the Thread core envelope: `sivtr thread`, daemon
  `LocalRequest::Thread`, desktop `POST /api/thread` and MCP `sivtr_thread`
  (read/selection/version allowlist only; no process execution, arbitrary
  files, cloud mutation or publishing).
- Removed compatibility entry points and fallback paths: `sivtr studio`,
  `sivtr session`, legacy session CLI flows (session sync/retention/rekey/gc/
  prune, hosted session share/refresh, TUI session share/export/fork/resume),
  MCP `sivtr_studio` and `sivtr_session_*` tools, daemon Studio/StudioCloud and
  session web endpoints, the core `studio::execute`/`interactive` dispatchers,
  old Studio drive/replica/library/portable command modules, and legacy-ref
  resolution/fallback branches.
- `sivtr sync` keeps only Thread cloud configuration/admin (init/status/doctor/
  key/credentials); `sivtr share` keeps peer workspace invites and capability
  admin. Version share and Thread graph sync are `sivtr thread share` and
  `sivtr thread sync`.
- One-way data migration remains the only legacy boundary: archive sessions and
  existing Studio tables are migrated into Threads/Versions/Turns idempotently;
  the watermark gate keeps ordinary reads off the legacy archive scan path. No
  resident compatibility layer or dual-write remains.
