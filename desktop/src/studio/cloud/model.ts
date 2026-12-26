/**
 * Pure presentation helpers for the native Studio cloud-drive panels.
 *
 * These mirror the inline transforms of the portable cloud panels so
 * the native panels keep the exact preview, conflict, and summary wording.
 */
import { studioItemBody, type StudioItem } from "../../lib/studio";
import {
  formatConflictValue,
  revisionLabel,
  type CloudSessionStatus,
  type DrivePullView,
  type OrgBlocked,
  type OrgPreviewView,
  type ReplicaListItem,
  type ReplicaPushResponse,
} from "../../lib/studio-cloud";
import { formatBytes } from "../../lib/utils";

export const PREVIEW_ITEM_LIMIT = 6;
export const PREVIEW_TEXT_LIMIT = 1_200;
export const SESSION_LIMIT = 60;

export type CloudDetailRow = {
  label: string;
  value: string;
  mono?: boolean;
};

export function itemPreviewText(item: StudioItem): string {
  const body = studioItemBody(item);
  if (!body) return "No text projection for this item.";
  return body.length > PREVIEW_TEXT_LIMIT ? `${body.slice(0, PREVIEW_TEXT_LIMIT)}\n… [truncated]` : body;
}

export function sourceList(sources: unknown): string {
  if (Array.isArray(sources)) {
    return sources.filter((entry): entry is string => typeof entry === "string").join(", ") || "—";
  }
  return typeof sources === "string" ? sources : "—";
}

export function pullSummary(result: DrivePullView): string {
  const pull = result.pull as Record<string, unknown> | null | undefined;
  const added = typeof pull?.sessions_added === "number" ? pull.sessions_added : 0;
  const records = typeof pull?.records_added === "number" ? pull.records_added : 0;
  const conflicts = Array.isArray(pull?.conflicts) ? pull.conflicts.length : 0;
  return `added ${added} session(s), ${records} record(s), heads updated ${result.heads_updated}, skipped ${result.skipped.length}, conflicts ${conflicts}`;
}

export function frozenStaleMessage(
  localPreview: { revision: string } | null,
  plan: { revision: string } | null,
  draftRevision: string,
): string | null {
  if (localPreview && localPreview.revision !== draftRevision) {
    return `The revision preview belongs to ${revisionLabel(localPreview.revision)}; the active Cloud draft is now ${revisionLabel(draftRevision)}. Preview the exact revision again before planning or uploading.`;
  }
  if (plan && plan.revision !== draftRevision) {
    return `The upload plan belongs to ${revisionLabel(plan.revision)}; the active Cloud draft changed to ${revisionLabel(draftRevision)}. Preview the exact revision again before planning or uploading.`;
  }
  return null;
}

export function replicaEmptyMessage(
  configured: boolean | null,
  replicas: ReplicaListItem[] | null,
  listError: string | null,
): string | null {
  if (configured === false) return "Cloud sync is not configured; remote replicas are unavailable.";
  if (configured === null) return "Checking cloud configuration…";
  if (replicas === null) return listError ? null : "Loading remote replicas…";
  if (replicas.length === 0) {
    return "No frozen replicas on the configured remote yet. Upload a frozen revision to create one.";
  }
  return null;
}

export function uploadPlanDetails(plan: { response: ReplicaPushResponse }): CloudDetailRow[] {
  const result = plan.response.results[0];
  if (!result) {
    return [
      { label: "target remote", value: plan.response.remote },
      { label: "status", value: "unavailable" },
    ];
  }
  return [
    { label: "target remote", value: plan.response.remote },
    { label: "object", value: result.object },
    { label: "package bytes", value: formatBytes(result.package_bytes) },
    { label: "ciphertext bytes", value: formatBytes(result.bytes) },
    { label: "items", value: String(result.item_count) },
    { label: "attachments", value: String(result.attachment_count) },
    { label: "sources", value: sourceList(result.sources) },
    { label: "status", value: result.status },
  ];
}

export function sessionMatchesSource(
  row: Pick<CloudSessionStatus, "canonical_id" | "provider" | "session_id">,
  source: string,
): boolean {
  return row.canonical_id === source || `${row.provider}/${row.session_id}` === source;
}

export function sortDriveSessions(rows: CloudSessionStatus[], source: string): CloudSessionStatus[] {
  const copy = [...rows];
  return copy.sort((left, right) => {
    const leftMatch = sessionMatchesSource(left, source) ? 0 : 1;
    const rightMatch = sessionMatchesSource(right, source) ? 0 : 1;
    if (leftMatch !== rightMatch) return leftMatch - rightMatch;
    return left.provider.localeCompare(right.provider) || left.session_id.localeCompare(right.session_id);
  });
}

export function canPullSession(cloudConfigured: boolean, row: CloudSessionStatus): boolean {
  return Boolean(
    cloudConfigured
      && row.remote
      && row.state !== "synced"
      && row.policy.sync !== "local-only",
  );
}

export function listSummary(items: string[], limit = 6): string {
  if (items.length === 0) return "none";
  const shown = items.slice(0, limit).map(revisionLabel).join(", ");
  return items.length > limit ? `${shown} (+${items.length - limit} more)` : shown;
}

export function keyActions(rows: { key: string; action: string }[], limit = 6): string {
  if (rows.length === 0) return "none";
  const shown = rows.slice(0, limit).map((row) => `${row.key} (${row.action})`).join(", ");
  return rows.length > limit ? `${shown} (+${rows.length - limit} more)` : shown;
}

export function blockedRows(blocked: OrgBlocked[]): string {
  if (blocked.length === 0) return "none";
  return blocked.map((entry) => `${entry.key}: ${entry.reason}`).join(" | ");
}

export function revisionBlocks(blocks: { revision: string; reason: string }[]): string {
  if (blocks.length === 0) return "none";
  return blocks.map((entry) => `${revisionLabel(entry.revision)}: ${entry.reason}`).join(" | ");
}

export function orgPreviewDetails(view: OrgPreviewView): CloudDetailRow[] {
  return [
    { label: "target remote", value: view.remote },
    { label: "local pending / total", value: `${view.local_ops.pending} / ${view.local_ops.total}` },
    { label: "local changes", value: keyActions(view.local_changes) },
    { label: "remote ops loaded / new", value: `${view.remote_ops.loaded} / ${view.remote_ops.new}` },
    { label: "ignored private comments", value: String(view.remote_ops.ignored_private_comments) },
    { label: "would apply", value: `${view.would_apply_count}: ${keyActions(view.would_apply)}` },
    { label: "conflicts", value: String(view.conflicts.length) },
    { label: "blocked", value: view.blocked.length === 0 ? "none" : blockedRows(view.blocked) },
    { label: "withheld comments / local-only", value: `${view.withheld.comments} / ${view.withheld.local_only}` },
    { label: "revisions to upload", value: listSummary(view.revisions.to_upload) },
    { label: "revisions to download", value: listSummary(view.revisions.to_download) },
    { label: "revisions missing remote", value: listSummary(view.revisions.missing_remote) },
    { label: "revision upload blocks", value: revisionBlocks(view.revisions.blocked) },
    { label: "document would write", value: view.document.would_write ? "yes" : "no" },
  ];
}

export function orgStatusDetails(status: {
  remote: string;
  device_id: string;
  remote_objects: number;
  instance_id: string | null;
  local_ops: number;
  pending_local: number;
  last_push_at: string | null;
  last_pull_at: string | null;
  counts: Record<string, number>;
}): CloudDetailRow[] {
  return [
    { label: "remote", value: status.remote },
    { label: "device id", value: status.device_id },
    { label: "remote org objects", value: String(status.remote_objects) },
    { label: "instance", value: status.instance_id ?? "not created yet" },
    { label: "local ops / pending", value: `${status.local_ops} / ${status.pending_local}` },
    { label: "last push", value: status.last_push_at ?? "—" },
    { label: "last pull", value: status.last_pull_at ?? "—" },
    { label: "counts", value: formatConflictValue(status.counts) },
  ];
}
