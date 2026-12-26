/** Pure cloud queue/status helpers for the Cloud console screen. */
import type { CloudEnrichment, CloudStatus, Session } from "../lib/types";
import type { BadgeTone } from "./common";

export const CLOUD_SETUP_COMMAND = "sivtr sync init --remote file:///path/to/sivtr-cloud";

export type CloudIssueKind = "changed" | "missing";

export type CloudIssue = {
  kind: CloudIssueKind;
  id: string;
  session?: Session;
};

export type CloudSummary = { sessions: number; bytes: number };

export function cloudSummary(sessions: readonly Pick<Session, "sizeBytes">[]): CloudSummary {
  let bytes = 0;
  for (const session of sessions) bytes += session.sizeBytes;
  return { sessions: sessions.length, bytes };
}

export type CloudDerived = {
  issues: CloudIssue[];
  localInCloud: number;
  cloudOnly: number;
  coverage: number;
  issuesPending: number;
  summary: CloudSummary;
};

export function cloudDerived(
  status: CloudStatus | null,
  sessions: readonly Pick<Session, "id" | "sizeBytes">[],
): CloudDerived {
  const byId = new Map(sessions.map((session) => [session.id, session as Session]));
  const issues: CloudIssue[] = status
    ? [
        ...status.changed.map((id) => ({
          kind: "changed" as const,
          id,
          session: byId.get(id),
        })),
        ...status.missing.map((id) => ({
          kind: "missing" as const,
          id,
          session: byId.get(id),
        })),
      ]
    : [];
  const localInCloud = status ? Math.max(0, status.localSessions - status.missing.length) : 0;
  const cloudOnly = status ? Math.max(0, status.remoteSessions - localInCloud) : 0;
  const coverage =
    status && status.localSessions > 0
      ? Math.round((localInCloud / status.localSessions) * 100)
      : 0;
  return {
    issues,
    localInCloud,
    cloudOnly,
    coverage,
    issuesPending: issues.length + cloudOnly,
    summary: cloudSummary(sessions),
  };
}

export type CloudBadgeKind =
  | "checking"
  | "unavailable"
  | "disconnected"
  | "syncing"
  | "pending"
  | "connected";

export function cloudBadge(input: {
  loading: boolean;
  error: boolean;
  connected: boolean;
  pending: number;
  syncing: boolean;
}): { kind: CloudBadgeKind; label: string; variant: BadgeTone } {
  if (input.loading) return { kind: "checking", label: "Checking", variant: "default" };
  if (input.error) return { kind: "unavailable", label: "Unavailable", variant: "danger" };
  if (!input.connected) return { kind: "disconnected", label: "Not connected", variant: "default" };
  if (input.syncing) return { kind: "syncing", label: "Syncing", variant: "default" };
  if (input.pending > 0) {
    return { kind: "pending", label: `Connected · ${input.pending} pending`, variant: "warning" };
  }
  return { kind: "connected", label: "Connected", variant: "verified" };
}

export type CloudSyncResult = {
  pushed?: { sessions_written?: number };
  pulled?: { sessions_added?: number };
};

export function cloudSyncToast(result: CloudSyncResult | null | undefined): string {
  const pushed = result?.pushed?.sessions_written ?? 0;
  const pulled = result?.pulled?.sessions_added ?? 0;
  const parts = [pushed ? `${pushed} uploaded` : "", pulled ? `${pulled} pulled` : ""].filter(
    Boolean,
  );
  return parts.length ? `Synced ${parts.join(", ")}` : "Already in sync";
}

export function queueSummaryLabel(input: {
  changed: number;
  missing: number;
  cloudOnly: number;
}): string {
  return [
    `${input.changed} changed`,
    `${input.missing} missing`,
    `${input.cloudOnly} cloud only`,
  ].join(", ");
}

export function cloudOnlyCopy(count: number): string {
  return `${count} ${count === 1 ? "session" : "sessions"} available only in the cloud`;
}

export type SyncStatusSummary = {
  loading: boolean;
  available: boolean;
  connected: boolean;
  label: string;
  pending: number;
  changed: number;
  missing: number;
  cloudOnly: number;
  generation: number;
  remote: string | null;
};

/** Compact sync summary shared by the toolbar status control and the sidebar. */
export function syncStatusSummary(enrichment: CloudEnrichment | undefined): SyncStatusSummary {
  if (enrichment === undefined) {
    return {
      loading: true,
      available: true,
      connected: false,
      label: "Checking cloud",
      pending: 0,
      changed: 0,
      missing: 0,
      cloudOnly: 0,
      generation: 0,
      remote: null,
    };
  }
  if (!enrichment.available) {
    return {
      loading: false,
      available: false,
      connected: false,
      label: "Cloud unavailable",
      pending: 0,
      changed: 0,
      missing: 0,
      cloudOnly: 0,
      generation: 0,
      remote: null,
    };
  }
  const status = enrichment.status;
  if (!status) {
    return {
      loading: false,
      available: true,
      connected: false,
      label: "Local only",
      pending: 0,
      changed: 0,
      missing: 0,
      cloudOnly: 0,
      generation: 0,
      remote: null,
    };
  }
  const changed = status.changed.length;
  const missing = status.missing.length;
  const cloudOnly = Math.max(
    0,
    status.remoteSessions - Math.max(0, status.localSessions - missing),
  );
  const pending = changed + missing + cloudOnly;
  return {
    loading: false,
    available: true,
    connected: true,
    label: pending > 0 ? `${pending} pending` : "In sync",
    pending,
    changed,
    missing,
    cloudOnly,
    generation: status.generation,
    remote: status.remote,
  };
}
