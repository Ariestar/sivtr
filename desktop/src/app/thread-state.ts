import { signal } from "nsh";
import { errorTextOr } from "../console/common";
import {
  listSpaces,
  threadCall,
  type Space,
  type ThreadSyncResult,
} from "../lib/thread";
import { toast } from "../ui/toast";
import { navigate, route } from "./router";

/** Shared Spaces, thread list refresh and replica/sync state. */
export const spaces = signal<Space[]>([]);
export const spacesError = signal<string | null>(null);
export const spacesLoaded = signal(false);
export const threadRefreshVersion = signal(0);
export const threadSearchFocusRequest = signal(0);
export const newThreadRequested = signal(0);
export const continueDialogRequested = signal(0);

export const syncBusy = signal(false);
export const syncSummary = signal<string>("Local replica");
export const syncError = signal<string | null>(null);
export const syncResult = signal<ThreadSyncResult | null>(null);

export function requestThreadRefresh(): void {
  threadRefreshVersion.update((value) => value + 1);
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

export async function syncNow(direction: "both" | "push" | "pull" = "both"): Promise<ThreadSyncResult | null> {
  if (syncBusy()) return null;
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
    await refreshSpaces();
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
  syncSummary.set("Local replica");
}
