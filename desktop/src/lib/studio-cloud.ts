/**
 * Browser-side helpers for the restricted Studio cloud drive bridge.
 * All requests go through `/api/studio/cloud`, which validates the payload
 * against a fixed allowlist and rebuilds the daemon request server-side.
 */
import { fetchJson } from "./utils";
import {
  CLOUD_ATTACHMENT_MODES,
  CLOUD_PLACEMENTS,
  CLOUD_SYNC_MODES,
  canonicalJson,
  orgPreviewExpectation,
  parseOrgPreviewExpectation,
  type CloudAttachments,
  type CloudEffectivePolicy,
  type CloudPlacement,
  type CloudPolicyFields,
  type CloudSyncMode,
  type OrgConflictCandidate,
  type OrgPreviewView,
  type ReplicaListItem,
  type StudioCloudRequest,
} from "./studio-cloud-contract";

export * from "./studio-cloud-contract";

export function studioCloudApi<T>(payload: StudioCloudRequest): Promise<T> {
  return fetchJson<T>("/api/studio/cloud", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
}

export type DriveStateInfo = {
  label: string;
  short: string;
  tone: "verified" | "warn" | "danger" | "muted";
  description: string;
};

const DRIVE_STATES: Record<string, DriveStateInfo> = {
  synced: {
    label: "Local + cloud",
    short: "Cloud",
    tone: "verified",
    description: "The local copy matches the verified cloud copy.",
  },
  local_only: {
    label: "Local only",
    short: "Local",
    tone: "muted",
    description: "This session is local-only and is never uploaded.",
  },
  not_uploaded: {
    label: "Not synced",
    short: "Not synced",
    tone: "warn",
    description: "This session exists locally but has no cloud copy yet.",
  },
  local_changes: {
    label: "Local changes",
    short: "Local*",
    tone: "warn",
    description: "The local copy differs from the cloud copy.",
  },
  remote_only: {
    label: "Cloud only",
    short: "Cloud only",
    tone: "warn",
    description: "The cloud catalog has this session but the local archive does not.",
  },
  offloaded: {
    label: "Cloud (local offloaded)",
    short: "Cloud",
    tone: "verified",
    description: "The local row was offloaded after the cloud copy verified.",
  },
  missing_remote: {
    label: "Missing remote",
    short: "Missing",
    tone: "danger",
    description: "The local row was offloaded, but no cloud copy is visible.",
  },
  unknown: {
    label: "Unknown",
    short: "?",
    tone: "muted",
    description: "The drive state could not be determined.",
  },
};

export function driveStateInfo(state: string): DriveStateInfo {
  return DRIVE_STATES[state] ?? DRIVE_STATES.unknown;
}

export function driveToneClass(tone: DriveStateInfo["tone"]): string {
  switch (tone) {
    case "verified":
      return "border-verified/60 bg-verified/10 text-verified";
    case "warn":
      return "border-warn/60 bg-warn/10 text-warn";
    case "danger":
      return "border-danger/60 bg-danger/10 text-danger";
    default:
      return "border-rule bg-surface text-muted";
  }
}

export type DriveStateCount = {
  key: string;
  label: string;
  count: number;
  tone: DriveStateInfo["tone"];
};

/** Summarize drive counts for the status header (local, cloud, not synced, conflict). */
export function driveStateCounts(counts: Record<string, number>): DriveStateCount[] {
  const ordered = [
    "synced",
    "local_only",
    "not_uploaded",
    "local_changes",
    "remote_only",
    "offloaded",
    "missing_remote",
    "unknown",
  ];
  const rows: DriveStateCount[] = [];
  for (const key of ordered) {
    const count = counts[key] ?? 0;
    if (count <= 0) continue;
    const info = driveStateInfo(key);
    rows.push({ key, label: info.label, count, tone: info.tone });
  }
  return rows;
}

export type PolicySummaryInput = {
  sync?: string;
  placement?: string;
  auto_sync?: boolean;
  retention?: string;
  versioning?: boolean;
  attachments?: string;
};

export function policyFieldSummary(policy: PolicySummaryInput): string {
  const parts = [
    policy.sync ?? "default",
    policy.placement ?? "default",
    policy.auto_sync === undefined ? "auto default" : `auto ${policy.auto_sync ? "on" : "off"}`,
    policy.versioning === undefined ? "versioning default" : `versioning ${policy.versioning ? "on" : "off"}`,
    policy.attachments ? `attachments ${policy.attachments}` : "attachments default",
  ];
  if (policy.retention) parts.push(`retention ${policy.retention}`);
  return parts.join(" · ");
}

export type PolicyDraft = {
  sync: CloudSyncMode;
  placement: CloudPlacement;
  attachments: CloudAttachments;
  auto_sync: boolean;
  versioning: boolean;
  retentionMode: "keep" | "forever" | "days";
  retentionDays: string;
};

export function policyDraftFromEffective(policy: CloudEffectivePolicy): PolicyDraft {
  const sync: CloudSyncMode = policy.sync === "local-only" ? "local-only" : "encrypted-cloud";
  const placement: CloudPlacement = (CLOUD_PLACEMENTS as readonly string[]).includes(policy.placement)
    ? (policy.placement as CloudPlacement)
    : "keep";
  const attachments: CloudAttachments = (CLOUD_ATTACHMENT_MODES as readonly string[]).includes(policy.attachments)
    ? (policy.attachments as CloudAttachments)
    : "include";
  let retentionMode: PolicyDraft["retentionMode"] = "keep";
  let retentionDays = "30";
  if (policy.retention === "forever") {
    retentionMode = "forever";
  } else if (policy.retention.startsWith("days:")) {
    retentionMode = "days";
    retentionDays = policy.retention.slice("days:".length);
  }
  return {
    sync: (CLOUD_SYNC_MODES as readonly string[]).includes(sync) ? sync : "local-only",
    placement,
    attachments,
    auto_sync: policy.auto_sync === true,
    versioning: policy.versioning === true,
    retentionMode,
    retentionDays,
  };
}

export function policyFieldsFromDraft(draft: PolicyDraft): {
  fields: CloudPolicyFields | null;
  error: string | null;
} {
  if (!(CLOUD_SYNC_MODES as readonly string[]).includes(draft.sync)) {
    return { fields: null, error: "Sync mode must be local-only or encrypted-cloud." };
  }
  if (!(CLOUD_PLACEMENTS as readonly string[]).includes(draft.placement)) {
    return { fields: null, error: "Placement must be keep, evictable, or pinned." };
  }
  if (!(CLOUD_ATTACHMENT_MODES as readonly string[]).includes(draft.attachments)) {
    return { fields: null, error: "Attachments must be include or strip." };
  }
  let retention = "keep";
  if (draft.retentionMode === "forever") {
    retention = "forever";
  } else if (draft.retentionMode === "days") {
    const days = Number(draft.retentionDays.trim());
    if (!Number.isSafeInteger(days) || days < 1 || days > 36_500) {
      return { fields: null, error: "Retention days must be a whole number between 1 and 36500." };
    }
    retention = `days:${days}`;
  }
  return {
    fields: {
      sync: draft.sync,
      placement: draft.placement,
      auto_sync: draft.auto_sync,
      versioning: draft.versioning,
      attachments: draft.attachments,
      retention,
    },
    error: null,
  };
}

export function describePolicyFields(fields: Partial<CloudPolicyFields>): string {
  const parts: string[] = [];
  if (fields.sync) parts.push(`sync ${fields.sync}`);
  if (fields.placement) parts.push(`placement ${fields.placement}`);
  if (fields.auto_sync !== undefined) parts.push(`auto-sync ${fields.auto_sync ? "on" : "off"}`);
  if (fields.versioning !== undefined) parts.push(`versioning ${fields.versioning ? "on" : "off"}`);
  if (fields.attachments) parts.push(`attachments ${fields.attachments}`);
  if (fields.retention) parts.push(`retention ${fields.retention}`);
  return parts.join(" · ") || "no overrides";
}

export type FrozenRevisionState = {
  inCloud: boolean;
  local: boolean;
  label: string;
  tone: DriveStateInfo["tone"];
};

/** Derive the frozen draft's local/cloud state from the remote replica list. */
export function frozenRevisionState(
  replicas: ReplicaListItem[],
  revision: string | null | undefined,
): FrozenRevisionState {
  if (!revision) {
    return { inCloud: false, local: false, label: "No draft revision", tone: "muted" };
  }
  const match = replicas.find((replica) => replica.revision === revision);
  if (!match) {
    return { inCloud: false, local: true, label: "Local only · not uploaded", tone: "warn" };
  }
  if (match.local) {
    return { inCloud: true, local: true, label: "Local + cloud", tone: "verified" };
  }
  return { inCloud: true, local: false, label: "Cloud only", tone: "warn" };
}

export function conflictKeyLabel(key: string): string {
  if (key.startsWith("collection_name:")) return `Collection name "${key.slice("collection_name:".length)}"`;
  const [prefix, ...rest] = key.split(":");
  const detail = rest.join(":");
  switch (prefix) {
    case "view":
      return `View "${detail}"`;
    case "checkpoint":
      return `Checkpoint "${detail}"`;
    case "mark": {
      const [revision, index, kind] = detail.split(":");
      return `Annotation ${kind ?? "mark"} · item ${index ?? "?"} · ${shortHash(revision ?? "")}`;
    }
    case "library_state":
      return `Library state · ${shortRef(detail)}`;
    case "collection":
      return `Collection ${shortRef(detail)}`;
    case "collection_member":
      return `Collection member · ${detail}`;
    default:
      return key;
  }
}

function shortHash(value: string): string {
  return value.length > 12 ? value.slice(0, 12) : value || "—";
}

function shortRef(value: string): string {
  return value.length > 14 ? `${value.slice(0, 8)}…${value.slice(-4)}` : value || "—";
}

export function formatConflictValue(value: unknown): string {
  if (value === undefined) return "(no value)";
  try {
    const text = JSON.stringify(value);
    if (!text) return "(no value)";
    return text.length > 240 ? `${text.slice(0, 240)}…` : text;
  } catch {
    return String(value);
  }
}

/** Short human summary of one conflict candidate. */
export function conflictCandidateSummary(candidate: OrgConflictCandidate): string {
  const action = candidate.action === "delete" ? "Delete" : "Set";
  if (candidate.action !== "delete" && candidate.value !== undefined) {
    const record = candidate.value !== null && typeof candidate.value === "object" && !Array.isArray(candidate.value)
      ? candidate.value as Record<string, unknown>
      : null;
    if (record) {
      if (typeof record.name === "string") return `${action} · ${record.name}`;
      if (typeof record.session_id === "string" && typeof record.state === "string") {
        return `${action} · ${record.state} · ${shortRef(record.session_id)}`;
      }
      if (typeof record.label === "string" && typeof record.kind === "string") {
        return `${action} · ${record.kind}${record.label ? `: ${record.label}` : ""}`;
      }
      if (typeof record.revision === "string" && typeof record.head === "number") {
        return `${action} · head ${record.head} · ${shortHash(record.revision)}`;
      }
      if (Array.isArray(record.revisions) && typeof record.head === "number") {
        return `${action} · ${record.revisions.length} revision(s) · head ${record.head}`;
      }
      if (typeof record.revision === "string") return `${action} · ${shortHash(record.revision)}`;
    }
    return `${action} · ${formatConflictValue(candidate.value)}`;
  }
  if (candidate.action === "delete") return "Delete";
  return `${action} · ${formatConflictValue(candidate.value)}`;
}

/** A name-collision candidate carries a collection key/value but no op id. */
export function isNameCollisionCandidate(candidate: OrgConflictCandidate): boolean {
  return !candidate.op && typeof candidate.key === "string" && candidate.key.startsWith("collection:");
}

export function orgCommentLabel(enabled: boolean, includeComments: boolean): string {
  if (!enabled) return "Organization sync is off. Private comments stay local.";
  if (includeComments) {
    return "Private comments are opted in for organization sync and may be uploaded.";
  }
  return "Private comments are not uploaded by default.";
}

export function revisionLabel(value: string | null | undefined): string {
  if (!value) return "—";
  return value.length > 12 ? value.slice(0, 12) : value;
}

export function fullRevision(value: string | null | undefined): string {
  return value && value.trim() ? value : "—";
}

export function isFrozenPreviewCurrent(
  preview: { revision: string } | null,
  draftRevision: string,
): boolean {
  return preview !== null && preview.revision === draftRevision;
}

export function sameOrgPreview(
  expected: Parameters<typeof parseOrgPreviewExpectation>[0],
  fresh: OrgPreviewView,
): boolean {
  const parsed = parseOrgPreviewExpectation(expected);
  if (!parsed) return false;
  return canonicalJson(parsed) === canonicalJson(orgPreviewExpectation(fresh));
}
