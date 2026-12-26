import { computed, signal } from "nsh";
import { errorTextOr } from "../console/common";
import { acpUpdateText } from "../console/thread-model";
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
      const cancelled = current.cancelRequested || /cancel/i.test(raw);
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
    const cancelled = current.cancelRequested && /cancel/i.test(message);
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
  };
}

export const roomDrafts = signal<Record<string, RoomDraft>>({});

export function updateRoomDraft(threadId: string, patch: Partial<RoomDraft>): void {
  roomDrafts.update((current) => ({
    ...current,
    [threadId]: { ...emptyRoomDraft(), ...(current[threadId] ?? {}), ...patch },
  }));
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
