import type { CloudEnrichment, SessionState } from "./types";

export function sessionCloudState(id: string, enrichment?: CloudEnrichment): SessionState {
  if (!enrichment?.available) return "unavailable";
  if (!enrichment.status) return "local";
  if (enrichment.status.changed.includes(id)) return "changed";
  if (enrichment.status.missing.includes(id)) return "local";
  return "synced";
}
