# Thread 模型 PRD

Status: accepted for implementation, 2026-12-19.

Supersedes the session-centric parts of [session-lifecycle.md](session-lifecycle.md),
[session-studio-tasks.md](session-studio-tasks.md) and [uri.md](uri.md). Reuses the
Studio revision/cell/blob engine, branch/merge kernel, disclosure projection and
cloud drive primitives where they satisfy this contract. Cloud/key decisions follow
[ADR 0002](adr/0002-cloud-teams-and-search.md).

## 1. Positioning

Sivtr is a **cloud-native, offline-capable Thread version workspace**.

- Every terminal or agent unit of work is captured as a **Thread**.
- Threads are versioned, forkable, composable, searchable, shareable and
  team-collaborative.
- Cloud, local devices and remote nodes are replicas of the same Thread graph,
  not separate products or data models.
- Local-first is not the identity. Offline is a replica capability; a configured
  personal/team Space is cloud-backed by default, with explicit `local-only` as a
  privacy exception.

Session is removed from the product/domain model. A provider or terminal session
is an internal capture source and, when live, a runtime binding on a Thread.

## 2. Core concepts

```text
Space (personal / team)
  └─ Thread                one line of work; stable id, head Version, optional binding
       └─ Version          immutable snapshot; id, parents[], ordered turns[]
            └─ Turn        immutable logical work round; content, provenance, derivation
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
  space_id
  head_version        CAS pointer; never mutated in place without CAS
  title
  labels / tags
  forked_from?        { thread_id, version_id }
  binding?            optional live agent session handle
}
```

- A Thread is the user-facing unit and the main API/search/share address.
- **A branch is a new Thread.** There is no branch list/ref namespace inside a
  Thread. Forks are separate Threads sharing an immutable Version.
- A Thread may have no live agent (terminal, imported, composed, cloud, shared
  snapshot Threads).
- Thread lineage is derived from `forked_from`, Version parents and per-Turn
  provenance; no second lineage table should duplicate the graph.

### 2.4 Space

- `Space` is the ownership/access/sync boundary: personal Space or team Space.
- Existing `workspace`/repository context remains a Thread facet/tag, not a
  Space and not a parent object.
- Spaces own cloud replication policy, membership/roles, retention, sharing
  policy and server/local search scope.

### 2.5 Binding

Binding is a runtime field on a live Thread, not a standalone Session object:

```text
binding {
  provider
  session_id          actual ACP or provider-native session id
  cwd
  transport           acp | native
  capabilities        resume | replay | ...
  lease_holder / until
}
```

- The main line of an active agent Thread is bound to the agent session that is
  actually producing its Turns.
- Only one active lease holder per binding. Concurrent continuation requires a
  fork/new agent session.
- Binding is node-local, never synced to cloud or shared. Continuing a Thread on
  another device requires a new binding or replay into a new session.
- ACP is a runtime protocol, not identity. ACP session ids belong to the
  provider/machine/profile and do not survive as Thread identity.
- Binding is cleared when the head becomes a derived Version that the agent
  session does not know: fork, merge, cherry-pick, compose, content edit/mask,
  reorder that diverges from the bound context, or restore. Continuing such a
  Version creates a new agent session seeded from selected Turns (replay).
- Native/ACP continuation is allowed only when the bound session is still valid
  and its head matches the Thread head. Existing external native-session appends
  map through the binding; if the Thread head diverged, preserve both sides as a
  merge candidate/fork instead of overwriting.
- Resume/X provider execution may be verified with fake/synthetic ACP fixtures;
  real-provider launch tests remain separately authorized.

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
| Create live Thread | Create agent session (`session/new` for ACP or equivalent), set binding, capture prompt/update Turn and initial Version |
| Import capture source | Normalize source into Turns, create Thread + initial Version; set binding only when source is live/resumable |
| Append | Produce new Version with parent = old head; only bound producer can keep binding |
| External source append | Append only through matching binding; divergent Thread produces conflict/merge candidate, never silent overwrite |
| Fork | New Thread, head = current Version, `forked_from`, no binding; zero body copy |
| Cherry-pick / merge into Thread | New Version with parents = target head + source Version(s), ordered selected Turns; binding cleared |
| Compose new Thread | New Thread with multi-parent initial Version from selected Turns/Versions; binding cleared |
| Split | New Thread whose head Version selects a subset of Turns; original unchanged |
| Edit / mask / replace | Derived Turn (`derived_from`) + new Version; binding cleared when content diverges |
| Exclude / reorder | New Version with changed `turns[]`; binding cleared when agent context no longer matches |
| Undo / restore | New Version with restored Turn order; history unchanged |
| Continue / resume | Use valid binding only when head matches; otherwise create new agent session seeded by selected Turns (replay), never pretend the same native session |
| Workspace checkpoint | Existing workspace snapshot tied to a Version or pointed to by a label; restore stays explicit and isolated |
| Share snapshot | Capability grant on an exact Version; recipient projection uses disclosure/redaction before bytes leave |
| Team share | Live replica access inside a shared Space; external/public links remain frozen snapshot grants by default |
| Archive / delete | Reversible archive/tombstone semantics; content GC only after no references/shares remain |
| Search | Index Turns; return Thread/Version/Turn refs and provenance facets |
| Sync | Push/pull Version graph, Turn bodies, blobs and tombstones; bindings never sync |

Required validation and failures:

- Unknown/invalid Thread, Version or Turn ids are errors, never silent fallbacks.
- Head updates use CAS; stale expected-head errors return the current head.
- Version/Turn bytes are verified against hashes on read/import/sync/restore.
- Forbidden operations on read-only/remote scopes fail explicitly.
- Execution operations require an explicit node target, absolute cwd and
  consent; cloud/storage replicas never spawn agents.
- No `unwrap()` in production; errors use `anyhow::Result` with context per
  repository Rust rules.

## 5. Cloud, Spaces, sync and collaboration

- A configured personal or team Space is cloud-backed and authoritative for its
  canonical heads. Devices hold full or partial replicas and may work offline.
- Offline edits produce local Versions marked pending. Sync either fast-forwards
  a head or detects divergence; it must never use last-writer-wins.
- Divergence becomes a fork Thread and/or multi-parent merge candidate. Head
  updates are accepted only by CAS/fast-forward.
- Sync payloads cover Thread metadata, Version DAG manifests, Turn envelopes,
  content cells/blobs, attachments, labels, shares/grants, tombstones and
  retention metadata. Runtime bindings, leases, local paths and process state
  are excluded.
- Existing encrypted cloud backend, versioning, group/org sync and capability
  shares are the storage/transport layer; no new hosted SaaS service is required
  for this PRD. When a server-side index exists it indexes Thread/Version/Turn
  manifests with the same typed model; local search stays available offline.
- Team membership reuses the existing group/grant/mount model as Space access;
  no separate team database or duplicate Thread copy.
- Privacy contract from ADR 0002 applies: server-side keys/decryption for search
  or preview must be stated, never claimed zero-knowledge. `local-only` prevents
  upload and is an explicit exception.
- Existing public hosted share Worker remains a frozen snapshot renderer; update
  only if Thread/Version addressing requires it.

## 6. Runtime architecture

```text
crates/sivtr-core/src/thread/       Thread/Turn/Version/binding domain, ops, migration
crates/sivtr-core/src/studio/       reusable revision/blob/disclosure/workspace engine
crates/sivtr-core/src/cloud/        Thread graph replication over existing backend
crates/sivtr-core/src/share/        Version grants and team Space capabilities
src/remote/                         independent node daemon: replica, capture, bindings, exec, IPC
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

- Primary navigation: `Spaces` → `Threads` list → Thread detail.
- Thread detail:
  - Workline of Turns with provenance, tools, attachments, status, Markdown +
    math rendering and cross-Thread Turn selection (Compose / Merge / snapshot
    Share).
  - History of Versions with a continuous Canvas lane graph, parents, fork
    origin, merge provenance, labels and restore; editor and Share open as
    focused modals.
  - Primary actions: continue (Resume session when binding is valid, otherwise
    Start new session from Thread), fork, edit, share, merge/cherry-pick,
    compose, split, archive/delete — flat in the header, no More menu.
  - Binding state, node-local Bind/Unbind metadata, target node/cwd; unbound
    derived versions explain that continuing starts a new agent session.
  - Continuation can plan only or start an explicit-node ACP stream with an
    argv command; ACP `session/update` notifications stream into the Workline
    and the completed Turn/Version commits once at the end.
  - The Thread list has sticky full-width `Main` (local bound Threads, per
    device) and collapsible `Threads` sections; `Threads` contains collapsible
    workspace groups with multi-select workspace filtering.
- Space settings: members/roles, cloud sync/replica state, retention, keys.
- Remove top-level parallel `Library` / `Studio` / `Cloud` / `Shares` silos;
  Studio is a Thread editor mode, Cloud is Space replica state, Shares is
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
- Remote refs/scopes target nodes or Spaces without depending on desktop.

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
  - per-session drive policy becomes Space/Thread replication policy;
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
- Syncing or transferring live agent bindings, leases or process state.
- Hosted SaaS deployment, OIDC/account backend or real external publishing in
  this repo task.
- Rewriting provider-native logs when Thread content is edited or masked.

## 10. Delivery milestones

1. **M0 — Contracts and migration design**
   - Define Rust/TS types, invariants, URI path, error codes and schema.
   - Add failing contract tests for identity, CAS, fork zero-copy, merge
     parents, binding invalidation, legacy provenance migration and legacy ref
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
4. **M3 — Runtime bindings**
   - Implement ACP/native binding metadata, leases, append capture and conflict
     detection; continue/replay through explicit node target with synthetic ACP
     fixtures.
   - Clear/invalidate bindings on every derived operation.
5. **M4 — Cloud, team and sharing**
   - Replicate Thread/Version/Turn/blob graphs over the existing encrypted cloud
     backend; fast-forward/CAS sync, divergence fork/merge candidates, tombstones.
   - Map team Space to group/grant/mount; Version-scoped snapshot shares.
   - Verify with temporary file backends and fault injection; never real S3 or
     real external publishing.
6. **M5 — Desktop Thread workspace**
   - Replace session/studio/cloud/share silos with Spaces → Threads → Thread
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
  - fork is zero-copy and does not inherit a live binding;
  - merge/compose produces multi-parent Versions with ordered stable Turn refs;
  - head CAS rejects stale writes and exposes current head;
  - derived heads invalidate binding; external append divergence does not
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
