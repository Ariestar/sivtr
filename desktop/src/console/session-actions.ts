import { refreshVersion } from "../app/cloud-state";
import { restoreLibrarySessions } from "../lib/studio";
import { fetchJson } from "../lib/utils";
import type { Session } from "../lib/types";
import { toast } from "../ui/toast";
import { nativeSessionId } from "./session-model";

/** Remove one session from the local archive; the native file and cloud copy stay. */
export async function offloadLocalCopy(session: Session): Promise<number> {
  const data = await fetchJson<{ output?: { offloaded?: { size_bytes?: number } } }>(
    "/api/session/offload",
    {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        provider: session.provider,
        sessionId: nativeSessionId(session),
      }),
    },
  );
  return data.output?.offloaded?.size_bytes ?? 0;
}

/** Restore an archived or trashed session to the active library. */
export async function restoreLibrarySession(session: Session): Promise<void> {
  await restoreLibrarySessions([session.id]);
  toast.success(`Restored ${session.title}`);
  refreshVersion.update((version) => version + 1);
}
