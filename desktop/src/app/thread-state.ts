import { computed, signal } from "nsh";
import { errorTextOr } from "../console/common";
import { acpUpdateText } from "../console/thread-model";
import {
  listSpaces,
  listThreads,
  syncStateLabel,
  threadCall,
  type Space,
  type SyncState,
  type ThreadStreamPoll,
  type ThreadSyncResult,
  type WorkspaceFacet,
} from "../lib/thread";
import { getCloudStatus, type CloudStatus } from "../lib/sivtr";
import { toast } from "../ui/toast";
import { navigate, route } from "./router";

/** Shared Spaces, thread list refresh, cloud state and replica/sync state. */
export const spaces = signal<Space[]>([]);
export const spacesError = signal<string | null>(null);
export const spacesLoaded = signal(false);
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

export type ThreadStreamState = {
  threadId: string;
  jobId: string;
  mode: string;
  status: "running" | "done" | "error";
  text: string;
  error: string;
};

/** Active streaming continuations keyed by Thread id; survive navigation/remounts. */
export const threadStreams = signal<Record<string, ThreadStreamState>>({});
const threadStreamGenerations = new Map<string, number>();
let threadStreamSeq = 0;

function nextStreamGeneration(threadId: string): number {
  threadStreamSeq += 1;
  threadStreamGenerations.set(threadId, threadStreamSeq);
  return threadStreamSeq;
}

function currentStreamGeneration(threadId: string): number {
  return threadStreamGenerations.get(threadId) ?? 0;
}

function setThreadStream(threadId: string, state: ThreadStreamState | null): void {
  threadStreams.update((current) => {
    const next = { ...current };
    if (state === null) delete next[threadId];
    else next[threadId] = state;
    return next;
  });
}

export function startThreadStream(threadId: string, jobId: string, mode: string): void {
  const generation = nextStreamGeneration(threadId);
  setThreadStream(threadId, { threadId, jobId, mode, status: "running", text: "", error: "" });
  void pollThreadStream(threadId, jobId, 0, generation);
}

export function dismissThreadStream(threadId: string): void {
  const current = threadStreams()[threadId];
  nextStreamGeneration(threadId);
  setThreadStream(threadId, null);
  if (current?.status === "running") {
    void threadCall({
      op: "thread_continue_stream_cancel",
      job_id: current.jobId,
    }).catch(() => undefined);
  }
}

async function pollThreadStream(
  threadId: string,
  jobId: string,
  cursor: number,
  generation: number,
): Promise<void> {
  if (generation !== currentStreamGeneration(threadId)) return;
  try {
    const page = await threadCall<ThreadStreamPoll>({
      op: "thread_stream_poll",
      job_id: jobId,
      cursor,
    });
    if (generation !== currentStreamGeneration(threadId)) return;
    const current = threadStreams()[threadId];
    if (!current || current.jobId !== jobId) return;
    const updates = Array.isArray(page.updates) ? page.updates : [];
    let text = current.text;
    for (const update of updates) {
      const chunk = acpUpdateText(update);
      if (chunk) text += chunk;
    }
    const next = typeof page.next_cursor === "number" ? page.next_cursor : cursor + updates.length;
    if (page.status === "done") {
      setThreadStream(threadId, { ...current, status: "done", text, error: "" });
      requestThreadRefresh();
      void refreshSpaces();
      toast.success(
        current.mode === "resume" || current.mode === "resume_with_delta"
          ? "Resumed ACP session and committed Turn"
          : "Started ACP session and committed Turn",
      );
    } else if (page.status === "error") {
      const message = page.error ?? "ACP streaming failed";
      setThreadStream(threadId, { ...current, status: "error", text, error: message });
      toast.error(message);
    } else {
      setThreadStream(threadId, { ...current, text });
      setTimeout(() => {
        void pollThreadStream(threadId, jobId, next, generation);
      }, 150);
    }
  } catch (error) {
    if (generation !== currentStreamGeneration(threadId)) return;
    const current = threadStreams()[threadId];
    if (!current || current.jobId !== jobId) return;
    const message = errorTextOr(error, "ACP streaming failed").replace(
      /^Request failed \(\d+\):?\s*/,
      "",
    );
    setThreadStream(threadId, { ...current, status: "error", error: message });
    toast.error(message);
  }
}

export const syncBusy = signal(false);
export const syncSummary = signal<string>("Local");
export const syncError = signal<string | null>(null);
export const syncResult = signal<ThreadSyncResult | null>(null);

export function requestThreadRefresh(): void {
  threadRefreshVersion.update((value) => value + 1);
}

export function effectiveBackendLabel(policy: string): string {
  if (policy === "local-only") return "local-only";
  if (!cloudLoaded()) return "checking cloud…";
  return cloudReady() ? "cloud-backed" : "local";
}

export function effectiveThreadSyncLabel(
  state: SyncState,
  policy: string,
  spacePolicy?: string,
): string {
  if (policy === "local-only" || spacePolicy === "local-only") return "local-only";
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

export async function refreshSpaces(): Promise<void> {
  try {
    const result = await listSpaces();
    spaces.set(result.spaces ?? []);
    spacesError.set(null);
  } catch (error) {
    spacesError.set(errorTextOr(error, "Could not load Spaces"));
  } finally {
    spacesLoaded.set(true);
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
  if (current.name !== "space") {
    navigate({ name: "space", spaceId: "personal", view: "threads" });
  }
  threadSearchFocusRequest.update((value) => value + 1);
}

export function requestNewThread(): void {
  const current = route();
  if (current.name !== "space") {
    navigate({ name: "space", spaceId: "personal", view: "threads" });
  } else if (current.view && current.view !== "threads") {
    navigate({ ...current, view: "threads" });
  }
  newThreadRequested.update((value) => value + 1);
}

export function requestContinueThread(): void {
  const current = route();
  if (current.name !== "space" || !current.threadId) {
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
    await Promise.all([refreshSpaces(), refreshCloudStatus()]);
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
