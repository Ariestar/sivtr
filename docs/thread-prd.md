# Thread 模型 PRD

Status: accepted for implementation, 2026-12-19.

Supersedes the session-centric parts of [session-lifecycle.md](session-lifecycle.md),
[session-studio-tasks.md](session-studio-tasks.md) and [uri.md](uri.md). Reuses the
Studio revision/cell/blob engine, branch/merge kernel, disclosure projection and
cloud drive primitives where they satisfy this contract. Cloud/key decisions follow
[ADR 0002](adr/0002-cloud-teams-and-search.md).

## 1. Positioning

Sivtr is an **attention-first ADE** over a local-first, optionally cloud-replicated
Thread graph. The desktop shell is Navigator / Conversation Surface / one Live
graph (see [attention-shell.md](attention-shell.md)); Threads, Versions, Runs and references
are the durable work substrate beneath that shell.

Historically this PRD framed the product as a cloud-native Thread version
workspace. That model still describes the storage, versioning and replication
contract below; the product framing is now the attention-first desktop.

- Every terminal or agent unit of work is captured as a **Thread**.
- Threads are versioned, forkable, composable, searchable, shareable and
  team-collaborative.
- Cloud, local devices and remote nodes are replicas of the same Thread graph,
  not separate products or data models.
- Local-first is not the identity. Offline is a replica capability; each Thread
  is cloud-backed by default, with explicit `local-only` as a privacy exception.

Session is removed from the product/domain model. A provider or terminal session
is an internal capture source and, when live, a node-local Run on a Thread.

## 2. Core concepts

```text
Thread                     one line of work; stable id, head Version, pinned/Run state
  └─ Version               immutable snapshot; id, parents[], ordered turns[]
       └─ Turn             immutable logical work round; content, provenance, derivation
  └─ Run                   node-local execution lifecycle attached to a Version
```

### 2.1 Turn

A Turn is one immutable logical work round:

- Agent: one user request plus the assistant/tool actions and results until the
  next user request. Individual messages/tool calls remain parts/events inside
  the Turn.
- Terminal: one command and its output record.
- A Thread may mix agent and terminal Turns.
- Each Turn has a stable `turn_id` (UUIDv7 or equivalent stable id), not a
  positional index.
- Provenance records source kind/provider, original capture source id, event
  range, timestamps, model and execution metadata when available.
- Content stays in the existing parts/events/attachments/blob storage. A Turn is
  an envelope plus ordering/grouping; bodies are never duplicated into Thread
  metadata.
- Editing content (mask/replace) creates a derived Turn with `derived_from`.
  Original Turn bytes stay immutable.
- Excluding/reordering Turns only changes a Version manifest.

### 2.2 Version

A Version is an immutable snapshot:

```text
Version {
  id                  content hash over parents + ordered turn ids + manifest metadata
  parents[]           one parent for normal append; multiple for merge/compose
  turns[]             ordered Turn references
  created_by / at
  labels[]            free-form names/tags; no independent pointer objects
}
```

- Normal append: `parents = [old head]`, `turns = old turns + new turns`.
- Fork does not create new content: the new Thread starts at the same Version.
- Undo/restore creates a new Version containing the restored ordered Turns. It
  never rewrites history.
- Labels/tags/checkpoints are metadata on Versions, not separate head/ref/reflog
  mechanisms.
- Version comparison/diff/merge are Turn-level. No line-level semantic merge,
  no automatic conflict resolution.

### 2.3 Thread

```text
Thread {
  id
  head_version        CAS pointer; never mutated in place without CAS
  title
  labels / tags
  forked_from?        { thread_id, version_id }
  pinned?             user working-set pin (Main section)
}
```

- A Thread is the user-facing unit and the main API/search/share address.
- **A branch is a new Thread.** There is no branch list/ref namespace inside a
  Thread. Forks are separate Threads sharing an immutable Version.
- A Thread may have no live agent (terminal, imported, composed, cloud, shared
  snapshot Threads).
- Thread lineage is derived from `forked_from`, Version parents and per-Turn
  provenance; no second lineage table should duplicate the graph.

### 2.5 Run

Run is the node-local agent execution lifecycle, not Thread content and not a
standalone product Session:

```text
run {
  id
  thread_id
  base_version        Version the native session started from
  last_version        latest Version produced by this Run
  provider
  profile_fingerprint hash(provider, cwd, ACP command argv)
  command             ACP argv (node-local, not serialized to clients)
  node_id / cwd
  session_id?         actual ACP/provider-native session id
  status              running | idle | failed | cancelled
  lease_until?
}
```

- Threads exist without any Run; all 955 migrated Threads have zero Runs.
- Runs are node-local, never synced to cloud or shared. `Version.run_id` links
  an output Version to the Run that produced it.
- At most one `running` Run per (Thread, participant) on this node. Parallel
  writers require distinct, non-overlapping directories. Old idle/failed
  Runs are retained so returning to a provider/Version can reuse a warm session.
- `Main` is not binding-based: it shows pinned Threads plus Threads with a
  `running` Run. Pin is Thread metadata; Run state is node-local.
- Resume happens only when participant, provider, profile fingerprint (including
  the set of stdio MCP servers), node, cwd and native
  session match and the Run's `last_version` Turn list is a prefix of the target
  Version. Other participants’ additions require a fresh session and explicit
  selection. Compatible append-only continuation is `resume_with_delta`: `session/load` on
  the same session, sending only new Turns so provider token prefix cache stays
  warm. Prefix-breaking edits (mask/replace/exclude/reorder/restore/merge/
  compose/fork), or provider/model/command changes, start a new native session
  (`replay`, seeded from selected Turns).
- Run output is committed as a child of the planned target Version. If head
  moved while the Run was running, the output becomes a branch Version in
  Version history instead of being discarded or overwriting head.
- A running Run with an expired lease or one left over after daemon restart is
  marked failed at startup so it cannot block the Thread forever.

### 2.6 Capture source

- Provider logs, ACP `session/update` streams and terminal capture logs remain
  internal raw capture sources.
- Importers normalize raw capture into Turns and create/extend Threads.
- Legacy canonical session ids and `WorkRef` source addresses remain capture
  provenance only, not product navigation objects; runtime resolution of
  legacy session refs is removed.

## 3. Identity and addressing

Primary addresses:

```text
thread/<thread-id>                                  # current head
thread/<thread-id>@<version-id>                     # immutable snapshot
thread/<thread-id>@<version-id>/<turn-id>[/pN]      # Turn / part
scope:thread/...                                    # remote node / team / mount
```

- Keep the existing `[scope:]path[/at]` grammar and no `://`.
- Add a Thread path variant rather than a parallel URI system.
- Search results and CLI/API/MCP outputs use Thread refs as primary anchors.
- Legacy `claude/<session>/<index>`, `terminal/<session>/<index>` refs are
  preserved only as migration provenance; they are rejected as navigation
  addresses (`invalid_ref`).
- `WorkSet` selection stores stable Turn/Version references; positional display
  indices are never persisted as identity.

## 4. Operation semantics

| Operation | Required result |
| --- | --- |
| Create live Thread | Create agent session (`session/new`), persist an idle Run, capture prompt/update Turn and initial Version |
| Import capture source | Normalize source into Turns, create Thread + initial Version; no Run is created |
| Append | Produce new Version with parent = old head; matching Run producer advances its `last_version` |
| External source append | Append only through matching Run/provider/session/lease; divergent Thread produces conflict/merge candidate, never silent overwrite |
| Fork | New Thread, head = current Version, `forked_from`, no inherited Runs; zero body copy |
| Cherry-pick / merge into Thread | New Version with parents = target head + source Version(s), ordered selected Turns; Run history retained |
| Compose new Thread | New Thread with multi-parent initial Version from selected Turns/Versions; no inherited Runs |
| Split | New Thread whose head Version selects a subset of Turns; original unchanged |
| Edit / mask / replace | Derived Turn (`derived_from`) + new Version; prefix-breaking edit causes next Continue to replay |
| Exclude / reorder | New Version with changed `turns[]`; prefix-breaking edit causes next Continue to replay |
| Undo / restore | New Version with restored Turn order; history unchanged |
| Continue / resume | Resume or resume-with-delta only for a compatible Run/session with a matching prefix; otherwise replay into a new native session seeded by selected Turns |
| Workspace checkpoint | Existing workspace snapshot tied to a Version or pointed to by a label; restore stays explicit and isolated |
| Share snapshot | Capability grant on an exact Version; recipient projection uses disclosure/redaction before bytes leave |
| Team share | Live replica access via group/grant/mount; external/public links remain frozen snapshot grants by default |
| Archive / delete | Reversible archive/tombstone semantics; content GC only after no references/shares remain |
| Search | Index Turns; return Thread/Version/Turn refs and provenance facets |
| Sync | Push/pull Version graph, Turn bodies, blobs and tombstones; Runs, leases and local paths never sync |

Required validation and failures:

- Unknown/invalid Thread, Version or Turn ids are errors, never silent fallbacks.
- Head updates use CAS; stale expected-head errors return the current head.
- Version/Turn bytes are verified against hashes on read/import/sync/restore.
- Forbidden operations on read-only/remote scopes fail explicitly.
- Execution operations require an explicit node target, absolute cwd and
  consent; cloud/storage replicas never spawn agents.
- No `unwrap()` in production; errors use `anyhow::Result` with context per
  repository Rust rules.

## 5. Cloud, sync and collaboration

- A cloud-backed Thread is authoritative for its
  canonical heads. Devices hold full or partial replicas and may work offline.
- Offline edits produce local Versions marked pending. Sync either fast-forwards
  a head or detects divergence; it must never use last-writer-wins.
- Divergence becomes a fork Thread and/or multi-parent merge candidate. Head
  updates are accepted only by CAS/fast-forward.
- Sync payloads cover Thread metadata, Version DAG manifests, Turn envelopes,
  content cells/blobs, attachments, labels, shares/grants, tombstones and
  retention metadata. Runtime Runs, leases, local paths and process state
  are excluded.
- Existing encrypted cloud backend, versioning, group/org sync and capability
  shares are the storage/transport layer; no new hosted SaaS service is required
  for this PRD. When a server-side index exists it indexes Thread/Version/Turn
  manifests with the same typed model; local search stays available offline.
- Team membership reuses the existing group/grant/mount model as shared access;
  no separate team database or duplicate Thread copy.
- Privacy contract from ADR 0002 applies: server-side keys/decryption for search
  or preview must be stated, never claimed zero-knowledge. `local-only` prevents
  upload and is an explicit exception.
- Existing public hosted share Worker remains a frozen snapshot renderer; update
  only if Thread/Version addressing requires it.

## 6. Runtime architecture

```text
crates/sivtr-core/src/thread/       Thread/Turn/Version/Run domain, ops, migration
crates/sivtr-core/src/studio/       reusable revision/blob/disclosure/workspace engine
crates/sivtr-core/src/cloud/        Thread graph replication over existing backend
crates/sivtr-core/src/share/        Version grants and team capabilities
src/remote/                         independent node daemon: replica, capture, Runs, exec, IPC
src/commands/                       CLI thread surface
src/mcp/                            MCP Thread tool
desktop/                            NSH client: Threads workspace, no duplicate domain logic
deploy/cloudflare-share/            frozen snapshot renderer
```

- Desktop is a client. It may start/connect to a local node, but closing desktop
  must not stop the daemon, CLI remote operations or sync.
- CLI remote works against nodes/cloud through the same Thread operation
  envelope; it must not depend on a desktop process.
- One operation contract serves local IPC, remote protocol and CLI/MCP. Local-only
  execution fields (cwd, command, lease, provider launch) are rejected or routed
  to an explicit node target rather than sent to storage-only cloud.
- New primary API surface is Thread-centric. No legacy session/studio routes,
  adapters, fallback branches or dual writes remain.

## 7. Product surfaces

### 7.1 Desktop (NSH)

- Primary navigation: Home shelf → All Threads / Archive → Thread Room.
- Thread detail:
  - Workline of Turns with provenance, tools, attachments, status, Markdown +
    math rendering and cross-Thread Turn selection (Compose / Merge / snapshot
    Share).
  - History of Versions with a continuous Canvas lane graph, parents, fork
    origin, merge provenance, labels and restore; editor and Share open as
    focused modals.
  - Primary actions: Continue (Resume / Resume with delta / Replay plan),
    Pin/Unpin, fork, edit, share, merge/cherry-pick, compose, split,
    archive/delete — flat in the header, no More menu.
  - Run banner shows provider, session, base/last Version, node, cwd and status;
    no manual Bind/Unbind UI.
  - Continuation can plan only or start an explicit-node ACP stream with an
    argv command; ACP `session/update` notifications stream into the Workline
    and the completed Turn/Version commits once at the end.
  - Primary navigation is Home Shelf → All Threads / Archive → Thread Room.
    Home shows Live Shelf cards (pinned + running) and Recent Threads. All
    Threads has sticky Main/Threads headers and collapsible workspace groups
    with multi-select workspace filtering. Thread Room has a compact header,
    Context rail, center Workline/Versions tabs, and Agents/Runs rail. There is
    no Space entity/navigation or Workspace navigation tree.
- Remove top-level parallel `Library` / `Studio` / `Cloud` / `Shares` silos;
  Studio is a Thread editor mode, Replica is sync state, Shares is
  Thread/Version access.
- Fix known visible defects while replacing the session UI:
  - remove duplicate top-left brand/icon inside the app shell;
  - Turn/record numbering must start at 1 (no `#2` first item);
  - Prev/Next page switching with page counters on Thread list and Turn
    timeline (no append-only load-more).
- All screens keep native NSH style, keyboard/menu/command palette paths,
  existing safety confirmations and share/privacy copy.

### 7.2 CLI

- New `sivtr thread` surface for list/show/new/fork/append/merge/compose/split/
  edit/versions/restore/share/delete/sync; JSON output uses Thread refs.
- `sivtr search` anchors results to Thread/Version/Turn.
- Legacy `sivtr studio` and session-centric commands are removed; `sivtr thread`
  is the only Thread/Version/Turn surface. `sivtr sync` keeps cloud config/admin
  and `sivtr share` keeps peer workspace invites and capability admin.
- Remote refs/scopes target nodes/workspaces without depending on desktop.

### 7.3 TUI and MCP

- TUI navigation and saved selections resolve Threads/Turns; existing version
  overlay works on Thread Versions, read-only remote scopes stay read-only.
- MCP exposes the same read/selection/version operations as core; no command
  execution, arbitrary file access, field keys, cloud mutation or publishing
  beyond existing allowlists.
- Legacy `sivtr_studio`/`sivtr_session_*` tools are removed; MCP exposes only the
  Thread read/selection/version allowlist over the same core.

## 8. Migration and compatibility

- One-way, idempotent schema migration; no dual-write and no long-lived parallel
  Session/Thread models.
- Every existing captured session materializes as a Thread:
  - normalize raw events/records into Turns with existing 1-based semantics
    fixed at capture;
  - initial captured Version preserves all source content/provenance;
  - terminal sessions use command/output Turns; agent sessions use logical
    round Turns.
- Existing Studio data mapping:
  - revisions/cells/blobs remain the Version content store;
  - views/heads become Thread heads/Version labels;
  - branches become forked Threads;
  - checkpoints/tags/marks become Version labels/metadata (or annotations);
  - field protection/disclosure stays on projection paths;
  - per-session drive policy becomes Thread replication policy;
  - org sync merges Version/labels within the new graph;
  - snapshot shares point at exact Versions.
- Legacy refs are recorded as migration provenance only and are rejected for
  navigation; old aliases never create a second source of truth. Migration is a
  one-way, idempotent operation, not a resident compatibility layer.
- Migration must be restart-safe, reject corrupt/hash-mismatched inputs, and
  preserve attachment references and share targets.

## 9. Non-goals

- Free-form collaborative document / scrapbook editor.
- Semantic/line-level conflict resolution, automatic summaries or model routing.
- Provider session identity as Thread identity.
- Syncing or transferring node-local Runs, leases or process state.
- Hosted SaaS deployment, OIDC/account backend or real external publishing in
  this repo task.
- Rewriting provider-native logs when Thread content is edited or masked.

## 10. Delivery milestones

1. **M0 — Contracts and migration design**
   - Define Rust/TS types, invariants, URI path, error codes and schema.
   - Add failing contract tests for identity, CAS, fork zero-copy, merge
     parents, Run lifecycle, legacy provenance migration and legacy ref
     rejection.
2. **M1 — Core domain and migration**
   - Implement `sivtr-core::thread` storage/ops on the reusable revision engine.
   - Implement capture source -> Turn normalization for terminal/agent fixtures
     and idempotent legacy migration.
   - Add migration tests for existing archive and Studio tables.
3. **M2 — Surfaces**
   - Add daemon Thread request envelope, CLI thread commands, MCP adapter and
     search/query ref output.
   - Remove legacy session/studio entry points; all surfaces call the Thread
     core envelope only.
4. **M3 — Runtime Runs**
   - Implement node-local Run/session metadata, leases, append capture and conflict
     detection; continue/replay through explicit node target with synthetic ACP
     fixtures.
   - Keep Run history; prefix-breaking edits start a new session on next Continue.
5. **M4 — Cloud, team and sharing**
   - Replicate Thread/Version/Turn/blob graphs over the existing encrypted cloud
     backend; fast-forward/CAS sync, divergence fork/merge candidates, tombstones.
   - Map team access to group/grant/mount; Version-scoped snapshot shares.
   - Verify with temporary file backends and fault injection; never real S3 or
     real external publishing.
6. **M5 — Desktop Thread workspace**
   - Replace session/studio/cloud/share silos with Home → Threads → Thread
     workspace; bind actions to new API; fix known UI defects.
   - Update tests to cover shell, thread list/detail, fork/merge/history, share,
     cloud/sync, settings and migration states.
7. **M6 — Cutover and verification**
   - Remove duplicated session-centric user flows and all legacy compatibility
     adapters/fallback paths; keep only one-way data migration and update docs.
   - Run full gates and record actual results; do not claim unverified hosted or
     real-provider checks.

## 11. Definition of done

- All M0–M6 acceptance points implemented with real entry points, not dead
  helpers or mock-only UI.
- Invariants covered by tests:
  - immutable Turn/Version bytes survive source changes, reorder, edit, undo and
    restore;
  - fork is zero-copy and does not inherit Runs;
  - merge/compose produces multi-parent Versions with ordered stable Turn refs;
  - head CAS rejects stale writes and exposes current head;
  - prefix-breaking edits force replay; external append divergence does not
    overwrite;
  - offline sync fast-forwards or forks/merges, never last-writer-wins;
  - migration is idempotent, lossless for content/attachments/shares, and
    legacy refs are preserved as provenance while rejected for navigation;
  - search/CLI/MCP/desktop/TUI outputs use Thread refs and no first item renders
    as `#2`.
- Verification commands pass on the implementation branch:
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `cd desktop && nsh check && nsh test && nsh build`
  - `cd deploy/cloudflare-share && bun test`
  - `git diff --check`
- Verification uses isolated temporary `SIVTR_HOME` and synthetic fixtures only;
  no real user profile, provider account, S3 or external publishing.
