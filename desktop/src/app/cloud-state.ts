import { signal } from "nsh";
import { fetchJson } from "../lib/utils";
import { getCloudEnrichment, invalidateCloudStatus } from "../lib/sivtr";
import type { CloudEnrichment, CloudStatus } from "../lib/types";
import { toast } from "../ui/toast";

/** Shared cloud status for the header chip, rail footer and Overview. */
export const cloudState = signal<CloudEnrichment | undefined>(undefined);
export const syncBusy = signal(false);
/** Bumped after a successful sync so data screens refetch their resources. */
export const refreshVersion = signal(0);

export async function loadCloudState(): Promise<CloudEnrichment> {
  const next = await getCloudEnrichment();
  cloudState.set(next);
  return next;
}

export function cloudPending(status: CloudStatus | null): number {
  if (!status) return 0;
  const localOnly = status.missing.length;
  const cloudOnly = Math.max(
    0,
    status.remoteSessions - Math.max(0, status.localSessions - localOnly),
  );
  return status.changed.length + localOnly + cloudOnly;
}

export async function syncNowFromShell(): Promise<void> {
  if (syncBusy()) return;
  syncBusy.set(true);
  try {
    const data = await fetchJson<{ generation?: number }>("/api/sync", { method: "POST" });
    toast.success(`Generation ${data.generation ?? "ready"}`);
    invalidateCloudStatus();
    await loadCloudState();
    refreshVersion.update((version) => version + 1);
  } catch (error) {
    toast.error(error instanceof Error ? error.message : "Sync failed");
  } finally {
    syncBusy.set(false);
  }
}
