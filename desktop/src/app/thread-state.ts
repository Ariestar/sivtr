import { computed, signal } from "nsh";
import { errorTextOr } from "../console/common";
import {
  listSpaces,
  syncStateLabel,
  threadCall,
  type Space,
  type SyncState,
  type ThreadSyncResult,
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
