# Session lifecycle semantics

Status: proposed, 2026-12-13. The [Studio task tracker](../session-studio-tasks.md)
records the implementation as of 2026-12-14. This proposal does not describe
shipped commands: Studio uses immutable revisions, ordered selections and named
views; changing the TUI resume action is deferred. Details in
[`docs/session-lifecycle.md`](../session-lifecycle.md). Cloud authority and
conflict rules follow [ADR 0002](0002-cloud-teams-and-search.md).

Fork, resume, and cloud sync exist, but as coarse verbs. Existing products cover
slices: LangGraph time travel, Temporal replay, coding-CLI resume/fork flows,
Cursor checkpoints, tmux/Coder attach, capability links. None of the surveyed
products combine provider-neutral session lineage, event-addressable local
history, explicit lifecycle specs, per-session replication policy, and reversible
governance in one model. Sivtr should occupy that combination.

## Decision

- **Fork is a new head over a shared immutable prefix.** A fork always creates a
  new canonical id, records a parent edge with `relation = fork`, and never
  mutates or truncates the parent. Event bodies and attachment blobs are shared
  by hash; the child owns only new metadata and links.
- **Resume is a new run, not a reopen.** A resume appends a `Run` and new events;
  it never rewrites history. Native resume is allowed only when the provider
  supports `session/load` and the native link is valid. Cross-provider resume
  replays the transcript into a new agent and must be labelled as replayed
  context, not native continuation. Returned updates must be archived.
- **Every lifecycle verb has an explicit spec.** `ForkSpec`, `ResumeSpec`,
  `SyncPolicy`, and `SharePolicy` are versioned contracts, not booleans. CLI,
  MCP, TUI, and web share the same spec types.
- **Cloud is replication policy, not a bucket.** Per-session policy resolves as
  session > tag > workspace > account. `local-only` never uploads; encrypted
  cloud and team scopes follow ADR 0002. Conflict resolution stays on catalog
  revisions; lineage is a DAG and does not double as the sync conflict model.
- **Destructive operations are reversible or explicitly confirmed.** Offload,
  forget, soft delete, purge, and redaction are distinct. Redaction is an
  overlay applied to share/export/sync, not an in-place event edit. Every
  destructive operation writes an audit entry.
- **Provider transcripts remain the source of truth for native events.** The
  archive is an append-only shadow. Upstream changes mark a session stale; no
  provider file is written except through explicit `export`.

## Consequences

- New archive objects: `session_runs`, `session_checkpoints`, `session_audit`,
  and later `session_lineage` for multi-parent DAGs. Existing
  `parent_global_id` / `relation` stay readable during migration.
- `fork_at` keeps its cheap prefix-copy behavior; `replay_into_agent` becomes an
  explicit fork mode and stops writing `relation = resume`.
- Resume stops being fire-and-forget: its updates enter the archive, so resumed
  work is searchable, shareable, and auditable.
- Cloud sync gains per-session policy, version history, and tombstones. The
  local cache remains rebuildable; local-only sessions are the user's explicit
  exception.
- TUI `X` (resume) gets its `ResumeSpec` input; TUI `F` becomes a `ForkSpec`
  prompt rather than a single agent command.

## Rejected alternatives

- **Fork by deep-copying the full body.** Duplicates bytes and loses shared
  provenance. Content-addressed prefixes are cheaper and preserve identity.
- **Resume by truncating and rewriting the session.** Breaks append-only history,
  audit, and multi-device sync.
- **One global sync policy.** Cannot express local-only research sessions,
  team-shared work, and long-retention archives in the same library.
- **In-place redaction.** Destroys evidence and cannot be audited or reverted.
- **Last-writer-wins for cloud conflicts.** Contradicts ADR 0002 and hides lost
  updates.
- **Semantic merge in the first phase.** Conversation merge has no settled
  semantics; ship structural fork/concat/link first.

## References

- [Session lifecycle design](../session-lifecycle.md)
- [Resource references](../uri.md)
- [Cloud, teams, and server-side search](0002-cloud-teams-and-search.md)
