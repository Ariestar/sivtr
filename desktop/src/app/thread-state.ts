import { computed, signal, Storage } from "nsh";
import { errorTextOr } from "../console/common";
import { acpUpdateText, splitCommandLine } from "../console/thread-model";
import {
  listThreads,
  syncStateLabel,
  threadCall,
  type SyncState,
  type ThreadStreamPoll,
  type ThreadSyncResult,
  type WorkspaceFacet,
} from "../lib/thread";
import { getCloudStatus, type CloudStatus } from "../lib/sivtr";
import { toast } from "../ui/toast";
import { navigate, route } from "./router";

/** Shared thread list refresh, cloud state and replica/sync state. */
export const cloudStatus = signal<CloudStatus | null | undefined>(undefined);
export const cloudReady = computed(
  () => cloudStatus() !== null && cloudStatus() !== undefined,
);
export const cloudLoaded = computed(() => cloudStatus() !== undefined);
export const threadRefreshVersion = signal(0);
export const threadSearchFocusRequest = signal(0);
export const newThreadRequested = signal(0);
export const continueDialogRequested = signal(0);
export const threadShareRequested = signal(0);
/** Unified Thread pool filters shared by the sidebar and Thread list header. */
export const workspaceSelection = signal<string[] | null>(null);
export const workspaceFacets = signal<WorkspaceFacet[]>([]);
export const threadPoolTotal = signal(0);

export type ThreadStreamResult = {
  activity_warning?: string;
  mode?: string;
  participant?: string;
  version?: { id?: string; turns?: string[] } | null;
  branch?: boolean;
  run?: { id?: string; session_id?: string | null } | null;
  thread?: { id?: string; head_version?: string } | null;
  turn_ids?: string[];
};

export type ThreadStreamStatus = "running" | "done" | "error" | "cancelled";

export type ThreadStreamState = {
  threadId: string;
  jobId: string;
  mode: string;
  participant: string;
  status: ThreadStreamStatus;
  text: string;
  error: string;
  result: ThreadStreamResult | null;
  cancelRequested: boolean;
  background: boolean;
  seq: number;
};

/** Active and recently finished streaming continuations, keyed by job id. */
export const streamJobs = signal<Record<string, ThreadStreamState>>({});
const streamGenerations = new Map<string, number>();
let threadStreamSeq = 0;

/** Latest stream per Thread id, for list indicators. */
export const threadStreams = computed<Record<string, ThreadStreamState>>(() => {
  const latest: Record<string, ThreadStreamState> = {};
  for (const job of Object.values(streamJobs())) {
    const current = latest[job.threadId];
    if (!current) {
      latest[job.threadId] = job;
      continue;
    }
    const jobRunning = job.status === "running";
    const currentRunning = current.status === "running";
    if (jobRunning !== currentRunning) {
      if (jobRunning) latest[job.threadId] = job;
    } else if (job.seq >= current.seq) {
      latest[job.threadId] = job;
    }
  }
  return latest;
});

function nextStreamGeneration(jobId: string): number {
  threadStreamSeq += 1;
  streamGenerations.set(jobId, threadStreamSeq);
  return threadStreamSeq;
}

function currentStreamGeneration(jobId: string): number {
  return streamGenerations.get(jobId) ?? 0;
}

function setStreamJob(
  jobId: string,
  update: (current: ThreadStreamState) => ThreadStreamState,
): void {
  streamJobs.update((jobs) => {
    const current = jobs[jobId];
    if (!current) return jobs;
    const next = update(current);
    if (next === current) return jobs;
    return { ...jobs, [jobId]: next };
  });
}

export function startThreadStream(
  threadId: string,
  jobId: string,
  mode: string,
  options: { participant?: string; background?: boolean } = {},
): void {
  const generation = nextStreamGeneration(jobId);
  threadStreamSeq += 1;
  streamJobs.update((jobs) => ({
    ...jobs,
    [jobId]: {
      threadId,
      jobId,
      mode,
      participant: options.participant?.trim() || "main",
      status: "running",
      text: "",
      error: "",
      result: null,
      cancelRequested: false,
      background: Boolean(options.background),
      seq: threadStreamSeq,
    },
  }));
  void pollThreadStream(jobId, 0, generation);
}

/**
 * Cancel one streaming job. The poll loop settles the job as cancelled/error
 * and updates the activity snapshot; no toast or focus change is raised.
 */
export async function cancelThreadStream(jobId: string): Promise<void> {
  const current = streamJobs()[jobId];
  if (current && current.status !== "running") return;
  if (current) setStreamJob(jobId, (job) => ({ ...job, cancelRequested: true }));
  try {
    await threadCall({
      op: "thread_continue_stream_cancel",
      job_id: jobId,
    });
  } catch (error) {
    if (!current) throw error;
    const message = errorTextOr(error, "Could not cancel stream").replace(
      /^Request failed \(\d+\):?\s*/,
      "",
    );
    setStreamJob(jobId, (job) =>
      job.status === "running"
        ? { ...job, error: message, cancelRequested: false }
        : job,
    );
  }
}

/** Hiding an activity never sends a cancellation to a running agent. */
export function dismissStreamJob(jobId: string): void {
  if (streamJobs()[jobId]?.status === "running") return;
  streamGenerations.delete(jobId);
  streamJobs.update((jobs) => {
    const next = { ...jobs };
    delete next[jobId];
    return next;
  });
}

async function pollThreadStream(
  jobId: string,
  cursor: number,
  generation: number,
): Promise<void> {
  if (generation !== currentStreamGeneration(jobId)) return;
  if (!streamJobs()[jobId]) return;
  try {
    const page = await threadCall<ThreadStreamPoll>({
      op: "thread_stream_poll",
      job_id: jobId,
      cursor,
    });
    if (generation !== currentStreamGeneration(jobId)) return;
    const current = streamJobs()[jobId];
    if (!current) return;
    const updates = Array.isArray(page.updates) ? page.updates : [];
    let text = current.text;
    for (const update of updates) {
      const chunk = acpUpdateText(update);
      if (chunk) text += chunk;
    }
    const next =
      typeof page.next_cursor === "number" ? page.next_cursor : cursor + updates.length;
    if (page.status === "done") {
      const result =
        page.result && typeof page.result === "object"
          ? (page.result as ThreadStreamResult)
          : null;
      setStreamJob(jobId, (job) => ({ ...job, status: "done", text, error: result?.activity_warning ?? "", result }));
      requestThreadRefresh();
      return;
    }
    if (page.status === "error") {
      const raw = page.error ?? "ACP streaming failed";
      const cancelled = "cancelled" in page && page.cancelled === true;
      setStreamJob(jobId, (job) => ({
        ...job,
        status: cancelled ? "cancelled" : "error",
        text,
        error: cancelled ? "" : raw,
      }));
      requestThreadRefresh();
      return;
    }
    setStreamJob(jobId, (job) => ({ ...job, text }));
    setTimeout(() => {
      void pollThreadStream(jobId, next, generation);
    }, 150);
  } catch (error) {
    if (generation !== currentStreamGeneration(jobId)) return;
    const current = streamJobs()[jobId];
    if (!current) return;
    const message = errorTextOr(error, "ACP streaming failed").replace(
      /^Request failed \(\d+\):?\s*/,
      "",
    );
    const cancelled = current.cancelRequested;
    setStreamJob(jobId, (job) => ({
      ...job,
      status: cancelled ? "cancelled" : "error",
      error: cancelled ? "" : message,
    }));
    requestThreadRefresh();
  }
}

/** Per-Thread Room composer draft, retained while the app is open. */
export type RoomComposerMode = "agent" | "terminal";
export type RoomDraft = {
  mode: RoomComposerMode;
  prompt: string;
  participant: string;
  node: string;
  cwd: string;
  provider: string;
  command: string;
  fresh: boolean;
  consent: boolean;
  terminalCommand: string;
  mcpServers: McpServerDraft[];
};

export function emptyRoomDraft(): RoomDraft {
  return {
    mode: "agent",
    prompt: "",
    participant: "main",
    node: "local",
    cwd: "",
    provider: "",
    command: "",
    fresh: false,
    consent: false,
    terminalCommand: "",
    mcpServers: [],
  };
}

export const roomDrafts = signal<Record<string, RoomDraft>>({});

export function updateRoomDraft(threadId: string, patch: Partial<RoomDraft>): void {
  roomDrafts.update((current) => {
    const previous: RoomDraft = { ...emptyRoomDraft(), ...(current[threadId] ?? {}) };
    const modeChanged = patch.mode !== undefined && patch.mode !== previous.mode;
    return {
      ...current,
      [threadId]: {
        ...previous,
        ...patch,
        ...(modeChanged ? { consent: false } : {}),
      },
    };
  });
}

/** MCP stdio server as sent to continue plan/start (`mcp_servers`). */
export type McpStdioServer = {
  name: string;
  command: string;
  args: string[];
};

/** Composer draft row for an MCP stdio server; args are edited as one argv line. */
export type McpServerDraft = {
  name: string;
  command: string;
  args: string;
};

/** Locally saved execution profile. Never carries secrets or one-time consent. */
export type ExecutionProfile = {
  id: string;
  name: string;
  provider: string;
  argv: string[];
  mcpServers: McpStdioServer[];
};

export type ExecutionProfileInput = {
  name: string;
  provider: string;
  argv: string[];
  mcpServers: McpStdioServer[];
};

const CONTROL_CHARS = /[\u0000-\u001f\u007f]/;
const SAFE_ARG = /^[A-Za-z0-9_@%+=:,./-]+$/;

/** Quote argv tokens so `splitCommandLine` restores the exact argument list. */
export function joinCommandLine(argv: string[]): string {
  return argv
    .map((arg) =>
      arg.length > 0 && SAFE_ARG.test(arg)
        ? arg
        : `"${arg.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`,
    )
    .join(" ");
}

export function mcpRowsFromServers(servers: McpStdioServer[]): McpServerDraft[] {
  return servers.map((server) => ({
    name: server.name,
    command: server.command,
    args: joinCommandLine(server.args),
  }));
}

/** Convert draft rows into the strict `mcp_servers` request field. */
export function readMcpServers(rows: McpServerDraft[]): {
  servers: McpStdioServer[];
  error: string;
} {
  const servers: McpStdioServer[] = [];
  const names = new Set<string>();
  for (let index = 0; index < rows.length; index += 1) {
    const row = rows[index];
    const name = row.name.trim();
    const command = row.command.trim();
    const args = splitCommandLine(row.args);
    if (!name && !command && !row.args.trim()) continue;
    if (!name || !command) {
      return {
        servers: [],
        error: `MCP server ${index + 1} needs a name and command`,
      };
    }
    if (name.length > 64 || CONTROL_CHARS.test(name)) {
      return { servers: [], error: `MCP server ${index + 1} name is invalid` };
    }
    if (names.has(name)) {
      return { servers: [], error: `Duplicate MCP server name: ${name}` };
    }
    names.add(name);
    if (command.length > 1_024 || CONTROL_CHARS.test(command)) {
      return { servers: [], error: `MCP server ${index + 1} command is invalid` };
    }
    if (
      args.length > 128 ||
      args.some((arg) => arg.length > 4_096 || CONTROL_CHARS.test(arg))
    ) {
      return { servers: [], error: `MCP server ${index + 1} args are invalid` };
    }
    servers.push({ name, command, args });
  }
  if (servers.length > 16) {
    return { servers: [], error: "Too many MCP servers (max 16)" };
  }
  return { servers, error: "" };
}

/** Address one selected Turn as `thread/<threadId>@<versionId>/<turnId>`. */
export function turnReferenceAddress(item: {
  threadId: string;
  versionId: string;
  turnId: string;
}): string | null {
  const thread = item.threadId.trim();
  const version = item.versionId.trim();
  const turn = item.turnId.trim();
  if (!thread || !version || !turn) return null;
  if ([thread, version, turn].some((part) => CONTROL_CHARS.test(part))) return null;
  return `thread/${thread}@${version}/${turn}`;
}

export function normalizeExecutionProfileInput(
  input: ExecutionProfileInput,
):
  | { ok: true; value: ExecutionProfileInput }
  | { ok: false; error: string } {
  const name = input.name.trim();
  if (!name) return { ok: false, error: "Enter a profile name" };
  if (name.length > 128 || CONTROL_CHARS.test(name)) {
    return {
      ok: false,
      error: "Profile name must be 1–128 characters without control characters",
    };
  }
  const provider = input.provider.trim();
  if (provider.length > 128 || CONTROL_CHARS.test(provider)) {
    return {
      ok: false,
      error: "Profile provider must be at most 128 characters without control characters",
    };
  }
  if (input.argv.length === 0 || input.argv.length > 128) {
    return { ok: false, error: "Enter the ACP agent command (argv) before saving a profile" };
  }
  const argv: string[] = [];
  for (const raw of input.argv) {
    if (raw.length > 512 || CONTROL_CHARS.test(raw)) {
      return { ok: false, error: "Profile argv contains invalid arguments" };
    }
    argv.push(raw);
  }
  if (input.mcpServers.length > 16) {
    return { ok: false, error: "Profile has too many MCP servers (max 16)" };
  }
  const mcpServers: McpStdioServer[] = [];
  const serverNames = new Set<string>();
  for (const server of input.mcpServers) {
    const serverName = server.name.trim();
    const serverCommand = server.command.trim();
    if (!serverName || !serverCommand) {
      return { ok: false, error: "Each MCP stdio server needs a name and command" };
    }
    if (
      serverName.length > 64 ||
      CONTROL_CHARS.test(serverName) ||
      serverCommand.length > 1_024 ||
      CONTROL_CHARS.test(serverCommand)
    ) {
      return { ok: false, error: "Profile MCP server name or command is invalid" };
    }
    if (serverNames.has(serverName)) {
      return { ok: false, error: `Duplicate MCP server name: ${serverName}` };
    }
    serverNames.add(serverName);
    if (
      server.args.length > 128 ||
      server.args.some((arg) => arg.length > 4_096 || CONTROL_CHARS.test(arg))
    ) {
      return { ok: false, error: "Profile MCP server args are invalid" };
    }
    mcpServers.push({
      name: serverName,
      command: serverCommand,
      args: [...server.args],
    });
  }
  return { ok: true, value: { name, provider, argv, mcpServers } };
}

function parseProfile(value: unknown): ExecutionProfile | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  const id = typeof record.id === "string" ? record.id.trim() : "";
  if (!id || id.length > 128 || CONTROL_CHARS.test(id)) return null;
  const name = typeof record.name === "string" ? record.name.trim() : "";
  if (!name || name.length > 128 || CONTROL_CHARS.test(name)) return null;
  const provider = typeof record.provider === "string" ? record.provider.trim() : "";
  if (provider.length > 128 || CONTROL_CHARS.test(provider)) return null;
  if (!Array.isArray(record.argv) || record.argv.length === 0 || record.argv.length > 128) {
    return null;
  }
  const argv: string[] = [];
  for (const item of record.argv) {
    if (typeof item !== "string") return null;
    if (item.length > 512 || CONTROL_CHARS.test(item)) return null;
    argv.push(item);
  }
  const rawServers = record.mcpServers;
  if (rawServers !== undefined && !Array.isArray(rawServers)) return null;
  const servers: McpStdioServer[] = [];
  const serverNames = new Set<string>();
  for (const entry of Array.isArray(rawServers) ? rawServers : []) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) return null;
    const server = entry as Record<string, unknown>;
    const serverName = typeof server.name === "string" ? server.name.trim() : "";
    const serverCommand = typeof server.command === "string" ? server.command.trim() : "";
    if (
      !serverName ||
      !serverCommand ||
      serverName.length > 64 ||
      serverCommand.length > 1_024 ||
      CONTROL_CHARS.test(serverName) ||
      CONTROL_CHARS.test(serverCommand) ||
      serverNames.has(serverName)
    ) {
      return null;
    }
    serverNames.add(serverName);
    if (!Array.isArray(server.args) || server.args.length > 128) return null;
    const args: string[] = [];
    for (const item of server.args) {
      if (typeof item !== "string") return null;
      if (item.length > 4_096 || CONTROL_CHARS.test(item)) return null;
      args.push(item);
    }
    servers.push({ name: serverName, command: serverCommand, args });
  }
  if (servers.length > 16) return null;
  return { id, name, provider, argv, mcpServers: servers };
}

/** Parse locally stored profiles, dropping entries that do not match the shape. */
export function parseExecutionProfiles(raw: string | null): ExecutionProfile[] {
  if (!raw) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    console.warn("Ignoring unreadable saved execution profiles", error);
    return [];
  }
  if (!Array.isArray(parsed)) {
    console.warn("Ignoring saved execution profiles that are not a list");
    return [];
  }
  const profiles: ExecutionProfile[] = [];
  const seen = new Set<string>();
  for (const item of parsed) {
    const profile = parseProfile(item);
    if (!profile || seen.has(profile.id)) continue;
    seen.add(profile.id);
    profiles.push(profile);
  }
  return profiles;
}

export function upsertExecutionProfile(
  profiles: ExecutionProfile[],
  input: ExecutionProfileInput,
  id = `profile-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`,
):
  | { ok: true; profiles: ExecutionProfile[]; profile: ExecutionProfile }
  | { ok: false; error: string } {
  const normalized = normalizeExecutionProfileInput(input);
  if (!normalized.ok) return normalized;
  const existing = profiles.find(
    (profile) =>
      profile.name.toLocaleLowerCase() === normalized.value.name.toLocaleLowerCase(),
  );
  const profile: ExecutionProfile = existing
    ? { id: existing.id, ...normalized.value }
    : { id, ...normalized.value };
  return {
    ok: true,
    profile,
    profiles: existing
      ? profiles.map((item) => (item.id === existing.id ? profile : item))
      : [...profiles, profile],
  };
}

export function removeExecutionProfile(
  profiles: ExecutionProfile[],
  id: string,
): ExecutionProfile[] {
  const next = profiles.filter((profile) => profile.id !== id);
  return next.length === profiles.length ? profiles : next;
}

export const EXECUTION_PROFILES_STORAGE_KEY = "sivtr.desktop.execution-profiles";
export const executionProfiles = signal<ExecutionProfile[]>([]);
let executionProfilesLoad: Promise<void> | null = null;

export function ensureExecutionProfilesLoaded(): Promise<void> {
  if (!executionProfilesLoad) {
    executionProfilesLoad = (async () => {
      try {
        const raw = await Storage.getItem(EXECUTION_PROFILES_STORAGE_KEY);
        executionProfiles.set(parseExecutionProfiles(raw));
      } catch (error) {
        console.warn("Could not load saved execution profiles", error);
        executionProfilesLoad = null;
      }
    })();
  }
  return executionProfilesLoad;
}

async function persistExecutionProfiles(
  profiles: ExecutionProfile[],
): Promise<{ ok: true } | { ok: false; error: string }> {
  try {
    await Storage.setItem(EXECUTION_PROFILES_STORAGE_KEY, JSON.stringify(profiles));
    executionProfiles.set(profiles);
    return { ok: true };
  } catch (error) {
    return { ok: false, error: errorTextOr(error, "Could not save execution profiles") };
  }
}

export async function saveExecutionProfile(
  input: ExecutionProfileInput,
): Promise<{ ok: true; profile: ExecutionProfile } | { ok: false; error: string }> {
  await ensureExecutionProfilesLoaded();
  const result = upsertExecutionProfile(executionProfiles(), input);
  if (!result.ok) return result;
  const persisted = await persistExecutionProfiles(result.profiles);
  if (!persisted.ok) return persisted;
  return { ok: true, profile: result.profile };
}

export async function deleteExecutionProfile(
  id: string,
): Promise<{ ok: true } | { ok: false; error: string }> {
  await ensureExecutionProfilesLoaded();
  const current = executionProfiles();
  const next = removeExecutionProfile(current, id);
  if (next === current) return { ok: true };
  return persistExecutionProfiles(next);
}

/** Apply a saved profile to a draft without carrying any consent grant. */
export function draftPatchFromProfile(profile: ExecutionProfile): Partial<RoomDraft> {
  return {
    provider: profile.provider,
    command: joinCommandLine(profile.argv),
    mcpServers: mcpRowsFromServers(profile.mcpServers),
  };
}

export type ContinueRequestInput = {
  threadId: string;
  version?: string;
  node: string;
  cwd: string;
  command: string[];
  provider?: string;
  participant: string;
  fresh: boolean;
  seeds?: string[];
  references?: string[] | null;
  referenceDigest?: string;
  mcpServers?: McpStdioServer[];
};

/** Build the strict plan/start field set accepted by the Thread API. */
export function continueRequestFields(
  input: ContinueRequestInput,
): Record<string, unknown> {
  const references = Array.isArray(input.references) ? [...input.references] : [];
  const fields: Record<string, unknown> = {
    thread: input.threadId,
    node: input.node,
    cwd: input.cwd,
    command: [...input.command],
    consent: true,
    participant: input.participant,
    fresh: input.fresh || references.length > 0 || Boolean(input.seeds?.length),
  };
  if (input.version) fields.version = input.version;
  if (input.provider) fields.provider = input.provider;
  if (input.mcpServers && input.mcpServers.length > 0) {
    fields.mcp_servers = input.mcpServers.map((server) => ({
      name: server.name,
      command: server.command,
      args: [...server.args],
    }));
  }
  if (references.length > 0) {
    fields.references = references;
    fields.reference_digest = input.referenceDigest ?? "";
  } else if (input.seeds && input.seeds.length > 0) {
    fields.turns = [...input.seeds];
  }
  return fields;
}

/** Per-Thread main timeline scroll offset (kept out of signals: no rerenders). */
const roomScrollTops = new Map<string, number>();

export function rememberRoomScroll(threadId: string, offsetY: number): void {
  if (!threadId || !Number.isFinite(offsetY)) return;
  roomScrollTops.set(threadId, Math.max(0, offsetY));
}

export function roomScrollTop(threadId: string): number {
  return roomScrollTops.get(threadId) ?? 0;
}

export const syncBusy = signal(false);
export const syncSummary = signal<string>("Local");
export const syncError = signal<string | null>(null);
export const syncResult = signal<ThreadSyncResult | null>(null);

export function requestThreadRefresh(): void {
  threadRefreshVersion.update((value) => value + 1);
}

export function effectiveThreadSyncLabel(state: SyncState, policy: string): string {
  if (policy === "local-only") return "local-only";
  if (!cloudLoaded()) return "checking cloud…";
  return cloudReady() ? syncStateLabel(state) : "local";
}

export async function refreshCloudStatus(): Promise<void> {
  try {
    const status = await getCloudStatus();
    cloudStatus.set(status);
    if (!syncResult() && !syncError() && !syncBusy()) {
      syncSummary.set(status ? "Cloud configured" : "Local");
    }
  } catch {
    cloudStatus.set(null);
    if (!syncResult() && !syncError() && !syncBusy()) {
      syncSummary.set("Local");
    }
  }
}

export async function refreshWorkspaceFacets(): Promise<void> {
  try {
    const page = await listThreads({ offset: 0, limit: 1 });
    workspaceFacets.set(page.workspaces ?? []);
    threadPoolTotal.set(page.total ?? 0);
  } catch {
    // Keep the last known facets; the Thread list reports load errors itself.
  }
}

export function focusThreadSearch(): void {
  const current = route();
  if (current.name !== "threads" || current.threadId) {
    navigate({ name: "threads" });
  }
  threadSearchFocusRequest.update((value) => value + 1);
}

export function requestNewThread(): void {
  const current = route();
  if (current.name !== "threads" || current.threadId || current.archived) {
    navigate({ name: "threads" });
  }
  newThreadRequested.update((value) => value + 1);
}

export function requestContinueThread(): void {
  const current = route();
  if (current.name !== "threads" || !current.threadId) {
    toast.info("Open a Thread first");
    return;
  }
  continueDialogRequested.update((value) => value + 1);
}

export function requestThreadShare(): void {
  threadShareRequested.update((value) => value + 1);
}

export async function syncNow(direction: "both" | "push" | "pull" = "both"): Promise<ThreadSyncResult | null> {
  if (syncBusy()) return null;
  if (cloudStatus() === null) {
    const message = "Cloud sync is not configured. Add a remote in Settings first.";
    syncError.set(message);
    syncSummary.set("Local");
    toast.error(message);
    return null;
  }
  syncBusy.set(true);
  syncError.set(null);
  try {
    const result = await threadCall<ThreadSyncResult>({
      op: "thread_sync",
      direction,
    });
    syncResult.set(result);
    const pull = result.pull;
    const push = result.push;
    const added = pull?.added ?? result.added ?? 0;
    const forwarded = pull?.fast_forwarded ?? result.fast_forwarded ?? 0;
    const forked = pull?.forked ?? result.forked ?? 0;
    const generation = push?.generation ?? result.generation ?? 0;
    syncSummary.set(
      result.error
        ? "Replica error"
        : `Synced${generation ? ` · gen ${generation}` : ""}`,
    );
    toast.success(
      `Synced Thread graph · ${added} added, ${forwarded} updated, ${forked} forked`,
    );
    await refreshCloudStatus();
    requestThreadRefresh();
    return result;
  } catch (error) {
    const message = errorTextOr(error, "Sync failed");
    syncError.set(message);
    syncSummary.set("Replica unavailable");
    toast.error(message);
    return null;
  } finally {
    syncBusy.set(false);
  }
}

export function resetSyncStatus(): void {
  syncResult.set(null);
  syncError.set(null);
  syncSummary.set(cloudReady() ? "Cloud configured" : "Local");
}
