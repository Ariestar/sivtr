import type { CloudEnrichment, SessionState } from "./types";

export type CloudStateIndex = {
  available: boolean;
  hasStatus: boolean;
  changed: ReadonlySet<string>;
  missing: ReadonlySet<string>;
};

export function cloudStateIndex(enrichment?: CloudEnrichment): CloudStateIndex {
  const status = enrichment?.status;
  return {
    available: Boolean(enrichment?.available),
    hasStatus: Boolean(status),
    changed: new Set(status?.changed ?? []),
    missing: new Set(status?.missing ?? []),
  };
}

export function sessionCloudState(id: string, index: CloudStateIndex): SessionState {
  if (!index.available) return "unavailable";
  if (!index.hasStatus) return "local";
  if (index.changed.has(id)) return "changed";
  if (index.missing.has(id)) return "local";
  return "synced";
}
