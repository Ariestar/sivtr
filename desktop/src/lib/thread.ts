/** Thread model client types and request helpers for the NSH desktop console. */
import { fetchJson } from "./utils";

export type SyncState = "synced" | "pending" | "local-only" | "diverged";
export type ReplicationPolicy = "cloud-backed" | "local-only";

export type ForkOrigin = { thread_id: string; version_id: string };

export type RunStatus = "running" | "idle" | "failed" | "cancelled";

export type Run = {
  id: string;
  participant: string;
  thread_id: string;
  base_version: string;
  last_version: string;
  provider: string;
  profile_fingerprint: string;
  node_id: string;
  cwd: string;
  session_id?: string | null;
  status: RunStatus;
  lease_until?: string | null;
  error?: string | null;
  created_at: string;
  updated_at: string;
};

export type Thread = {
  id: string;
  head_version: string;
  title: string;
  labels: string[];
  tags: string[];
  pinned?: boolean;
  project?: string;
  workspace_key?: string;
  forked_from?: ForkOrigin | null;
  archived: boolean;
  deleted: boolean;
  policy: ReplicationPolicy;
  sync_state: SyncState;
  created_by: string;
  created_at: string;
  updated_at: string;
  turn_count?: number;
  version_count?: number;
  active_run?: Run | null;
};

export type VersionAnnotation = {
  position: number;
  kind: string;
  label?: string | null;
};

export type ThreadVersion = {
  id: string;
  parents: string[];
  turns: string[];
  created_by: string;
  created_at: string;
  message?: string;
  relation: string;
  labels: string[];
  annotations: VersionAnnotation[];
  is_head?: boolean;
  turn_count?: number;
  run_id?: string | null;
};

export type TurnProvenance = {
  source_kind: string;
  provider?: string | null;
  source_id?: string | null;
  capture_source?: string | null;
  event_start?: number | null;
  event_end?: number | null;
  started_at?: string | null;
  ended_at?: string | null;
  model?: string | null;
  execution?: unknown;
  original_ref?: string | null;
};

export type TurnItemRef = {
  cell: string;
  kind: "record" | "event" | string;
  source: string;
  source_revision: string;
  index: number;
  record_ref?: string | null;
};

export type TurnItem = TurnItemRef & { value: unknown };

export type Turn = {
  turn_id: string;
  content_hash: string;
  provenance: TurnProvenance;
  derived_from?: string | null;
  body: TurnItemRef[];
  created_at: string;
  items?: TurnItem[];
  position?: number;
  number?: number;
};

export type ThreadShowResult = {
  op?: string;
  thread: Thread;
  /** Local working directory stored on this node, if known. */
  workspace_path?: string;
  version: ThreadVersion;
  is_head: boolean;
  total_turns: number;
  turn_offset: number;
  turn_limit: number;
  turns: Turn[];
  fork_origin?: ForkOrigin | null;
  active_run?: Run | null;
  runs?: Run[];
};

export type ThreadSummary = Thread & { turn_count?: number; version_count?: number };

export type WorkspaceFacet = {
  key: string;
  label: string;
  count: number;
};

export type ThreadListPage = {
  op?: string;
  total: number;
  offset: number;
  limit: number;
  threads: ThreadSummary[];
  workspaces?: WorkspaceFacet[];
};

export type ThreadVersionsResult = {
  op?: string;
  thread: Thread;
  head: string;
  versions: ThreadVersion[];
};

export type ThreadSharePreview = {
  op?: string;
  status: string;
  digest?: string;
  scope?: string;
  thread?: string;
  version?: string;
  version_ref?: string;
  record_count?: number;
  attachment_count?: number;
  redactions?: number;
  warnings?: string[];
  include_attachments?: boolean;
  fixed_snapshot?: boolean;
  expires_at?: string | null;
  id?: string;
  url?: string;
  recipient?: string;
  bytes?: number;
  mode?: string;
  error?: string;
  code?: string;
};

export type ThreadSyncResult = {
  direction?: string;
  remote?: string;
  generation?: number;
  added?: number;
  fast_forwarded?: number;
  forked?: number;
  threads?: {
    thread: string;
    status: string;
    reason?: string;
    remote_head?: string;
    head?: string;
    fork_thread?: string;
  }[];
  pull?: ThreadSyncResult;
  push?: ThreadSyncResult;
  error?: string;
};

export type ContinueMode = "resume" | "resume_with_delta" | "replay";

export type ThreadContinuePlan = {
  plan?: {
    mode: ContinueMode;
    reason?: string;
    thread_id: string;
    target_version: string;
    provider: string;
    participant?: string;
    run_id?: string | null;
    profile_fingerprint: string;
    session_id?: string | null;
    cwd: string;
    seed_turn_ids: string[];
    seed_text: string;
    delta_turn_ids: string[];
    delta_text: string;
  };
  mode?: ContinueMode;
  reason?: string;
  participant?: string;
  execution?: string;
  note?: string;
};

export type ThreadContinueStartResult = {
  op?: string;
  job_id?: string;
  plan?: ThreadContinuePlan["plan"];
  mode?: ContinueMode | string;
  reason?: string;
  participant?: string;
};

export type AgentCatalogStatus =
  | "ready"
  | "sign_in"
  | "needs_adapter"
  | "not_installed"
  | string;

export type AgentCatalogEntry = {
  id: string;
  name: string;
  provider: string;
  description: string;
  status: AgentCatalogStatus;
  auth: "signed_in" | "signed_out" | "unknown" | string;
  command: string[];
  source?: "native" | "adapter" | "bunx" | "npx" | string | null;
  cli_path?: string | null;
  hint?: string;
};

export type AgentCatalog = {
  op?: string;
  agents: AgentCatalogEntry[];
};

export type TerminalStartResult = { id: string };
export type TerminalReadResult = { text: string; done: boolean };
export type TerminalInputResult = { id: string };
export type TerminalStopResult = { id: string; done: boolean };

export type ThreadStreamPoll = {
  op?: string;
  job_id?: string;
  status: "running" | "done" | "error" | string;
  updates?: unknown[];
  next_cursor?: number;
  dropped?: number;
  cancelled?: boolean;
  result?: unknown;
  error?: string;
};

export function threadCall<T>(
  request: Record<string, unknown>,
  requestFn: (request: Record<string, unknown>) => Promise<T> = threadApiRequest,
): Promise<T> {
  return requestFn(request);
}

function threadApiRequest<T>(request: Record<string, unknown>): Promise<T> {
  return fetchJson<T>("/api/thread", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(request),
  });
}

export function listThreads(input: {
  query?: string;
  workspaces?: string[];
  active?: boolean;
  archived?: boolean;
  offset?: number;
  limit?: number;
  include_archived?: boolean;
  include_deleted?: boolean;
}): Promise<ThreadListPage> {
  return threadApiRequest({
    op: "thread_list",
    query: input.query,
    workspaces: input.workspaces,
    active: input.active,
    archived: input.archived,
    offset: input.offset ?? 0,
    limit: input.limit ?? 25,
    include_archived: input.include_archived ?? false,
    include_deleted: input.include_deleted ?? false,
  });
}

export function showThread(input: {
  thread?: string;
  ref?: string;
  version?: string;
  turn_id?: string;
  turn_offset?: number;
  turn_limit?: number;
  include_items?: boolean;
}): Promise<ThreadShowResult> {
  return threadApiRequest({
    op: "thread_show",
    thread: input.thread,
    ref: input.ref,
    version: input.version,
    turn_id: input.turn_id,
    turn_offset: input.turn_offset ?? 0,
    turn_limit: input.turn_limit ?? 25,
    include_items: input.include_items ?? true,
  });
}

export function getThreadVersions(thread: string): Promise<ThreadVersionsResult> {
  return threadApiRequest({ op: "thread_versions", thread });
}

/** Discover installed local coding agents and their non-interactive sign-in state. */
export function getAgentCatalog(): Promise<AgentCatalog> {
  return threadApiRequest({ op: "agent_catalog" });
}

export function syncStateLabel(state: SyncState): string {
  switch (state) {
    case "synced":
      return "Synced";
    case "pending":
      return "Pending";
    case "local-only":
      return "Local only";
    case "diverged":
      return "Diverged";
    default:
      return "Pending";
  }
}
