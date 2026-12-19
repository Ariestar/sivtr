/**
 * Shared wire contracts and confirmation/preview helpers for the restricted
 * Studio cloud drive bridge.
 *
 * The API route imports this module on the server, and the Cloud panel imports
 * it in the browser. Keep it free of Next/Node/browser-only imports so both
 * sides validate and hash previews with the same code.
 */

export const CLOUD_SYNC_MODES = ["local-only", "encrypted-cloud"] as const;
export type CloudSyncMode = (typeof CLOUD_SYNC_MODES)[number];

export const CLOUD_PLACEMENTS = ["keep", "evictable", "pinned"] as const;
export type CloudPlacement = (typeof CLOUD_PLACEMENTS)[number];

export const CLOUD_ATTACHMENT_MODES = ["include", "strip"] as const;
export type CloudAttachments = (typeof CLOUD_ATTACHMENT_MODES)[number];

export type CloudPolicyFields = {
  sync?: CloudSyncMode;
  placement?: CloudPlacement;
  auto_sync?: boolean;
  retention?: string;
  versioning?: boolean;
  attachments?: CloudAttachments;
};

export type CloudEffectivePolicy = {
  sync: string;
  placement: string;
  auto_sync: boolean;
  retention: string;
  versioning: boolean;
  attachments: string;
  reasons: string[];
};

export type CloudSessionStatus = {
  canonical_id: string;
  provider: string;
  session_id: string;
  local: boolean;
  offloaded: boolean;
  remote: boolean;
  state: string;
  policy: CloudEffectivePolicy;
  stored_revision: number | null;
  head: string | null;
};

export type DriveCloudInfo = {
  configured: boolean;
  remote: string | null;
  generation: number | null;
  created_at: string | null;
  device_id: string | null;
};

export type DriveStatusReport = {
  cloud: DriveCloudInfo;
  sessions: CloudSessionStatus[];
  counts: Record<string, number>;
};

export type DrivePolicyView = {
  canonical_id: string;
  provider: string;
  session_id: string;
  local?: boolean;
  offloaded?: boolean;
  stored: CloudPolicyFields | null;
  revision: number;
  policy: CloudEffectivePolicy;
};

export type DrivePolicySetResponse = {
  canonical_id: string;
  provider: string;
  session_id: string;
  stored: CloudPolicyFields;
  revision: number;
  policy: CloudEffectivePolicy;
};

export type CloudVersion = {
  canonical_id: string;
  content_hash: string;
  provider: string;
  session_id: string;
  generation: number;
  device_id: string;
  saved_at: string;
  record_count: number;
  bytes: number;
};

export type DriveVersionsView = {
  canonical_id: string;
  provider: string;
  session_id: string;
  head: string | null;
  remote_current: string | null;
  cas_head: string;
  versions: CloudVersion[];
};

export type DriveRestoredBranch = {
  canonical_id: string;
  provider: string;
  session_id: string;
  content_hash: string;
  parent_canonical_id: string;
};

export type DrivePullView = {
  mode: string;
  pull: Record<string, unknown>;
  requested: string[];
  restored_offloaded: string[];
  heads_updated: number;
  skipped: { canonical_id: string; provider: string; session_id: string; reason: string }[];
  org_sync?: unknown;
};

export type ReplicaStatusView = {
  op: "replica_status";
  remote: string;
  device_id: string;
  replica_version: number;
  encrypted: boolean;
  scope: string;
  replicas: number;
  replica_bytes: number;
  local_revisions: number;
  include_attachments: boolean;
};

export type ReplicaListItem = {
  revision: string;
  object: string;
  bytes: number;
  local: boolean;
  item_count: number;
  attachment_count: number;
};

export type ReplicaListView = {
  op: "replica_list";
  remote: string;
  encrypted: boolean;
  scope: string;
  replicas: ReplicaListItem[];
  count: number;
  bytes: number;
  truncated: boolean;
};

export type ReplicaPushResult = {
  revision: string;
  status: "pending-confirmation" | "uploaded" | "present" | string;
  object: string;
  bytes: number;
  package_bytes: number;
  item_count: number;
  attachment_count: number;
  sources: unknown;
};

export type ReplicaPushResponse = {
  op: "replica_push";
  remote: string;
  confirmed: boolean;
  encrypted: boolean;
  scope: string;
  format: unknown;
  version: unknown;
  results: ReplicaPushResult[];
  uploaded: number;
  present: number;
};

export type ReplicaPullResponse = {
  op: "replica_pull";
  remote: string;
  encrypted: boolean;
  scope: string;
  results: {
    revision: string;
    status: string;
    item_count: number;
    attachment_count: number;
  }[];
  imported: number;
  already_local: number;
};

export type OrgWithheld = { comments: number; local_only: number };

export type OrgBlocked = { key: string; reason: string; revisions: string[] };

export type OrgConflictCandidate = {
  op?: string;
  instance?: string;
  seq?: number;
  wall_ms?: number;
  action: string;
  value?: unknown;
  key?: string;
  id?: string;
  name?: string;
};

export type OrgConflict = {
  key: string;
  kind: string;
  effective: { action: string; value?: unknown };
  winner: string | null;
  candidates: OrgConflictCandidate[];
};

export type OrgStatusView = {
  op: "replica_org_status";
  enabled: boolean;
  include_comments: boolean;
  instance_id: string | null;
  device_id: string;
  remote: string;
  encrypted: boolean;
  scope: string;
  prefix: string;
  remote_objects: number;
  local_ops: number;
  pending_local: number;
  counts: Record<string, number>;
  withheld: OrgWithheld;
  blocked: OrgBlocked[];
  conflicts: OrgConflict[];
  last_push_at: string | null;
  last_pull_at: string | null;
};

export type OrgPreviewDirection = "sync" | "pull";

export type OrgPreviewView = {
  op: string;
  preview: true;
  confirmed: false;
  writes: false;
  enabled: boolean;
  include_comments: boolean;
  instance_id: string;
  device_id: string;
  remote: string;
  encrypted: boolean;
  scope: string;
  local_ops: { pending: number; total: number };
  local_changes: { key: string; action: string }[];
  remote_ops: { loaded: number; new: number; ignored_private_comments: number };
  would_apply: { key: string; action: string }[];
  would_apply_count: number;
  conflicts: OrgConflict[];
  blocked: OrgBlocked[];
  withheld: OrgWithheld;
  revisions: {
    to_upload: string[];
    present: string[];
    to_download: string[];
    missing_remote: string[];
    blocked: { revision: string; reason: string }[];
  };
  document: { would_write: boolean };
};

export type OrgSyncResult = {
  op: string;
  preview: false;
  confirmed: true;
  writes: true;
  enabled: boolean;
  include_comments: boolean;
  instance_id: string;
  device_id: string;
  remote: string;
  encrypted: boolean;
  scope: string;
  local_ops: { created: number; total: number };
  remote_ops: { loaded: number; new: number; ignored_private_comments: number };
  merged: { keys: number; applied: number; conflicts: number };
  counts: Record<string, number>;
  withheld: OrgWithheld;
  blocked: OrgBlocked[];
  conflicts: OrgConflict[];
  revisions: {
    uploaded: number;
    present: number;
    pulled: number;
    missing_remote: string[];
    blocked: { revision: string; reason: string }[];
  };
  objects: { remote: number; written: number; unchanged: boolean };
};

export type OrgEnablePlan = {
  op: "replica_org_enable";
  confirmed: false;
  enabled: boolean;
  include_comments: boolean;
  requested: { enabled: boolean; include_comments: boolean };
  would_change: boolean;
  note?: string;
};

export type OrgEnableResult = {
  op: "replica_org_enable";
  confirmed: true;
  enabled: boolean;
  include_comments: boolean;
  instance_id: string;
  changed: boolean;
  encrypted: boolean;
  scope: string;
};

export type OrgResolveResult = {
  op: "replica_org_resolve";
  key: string;
  resolved: true;
  action: string;
  applied: number;
  effective: { action: string; value?: unknown };
  conflicts: OrgConflict[];
};

/** Compact snapshot a confirm request must echo from a fresh preview. */
export type OrgPreviewExpectation = {
  enabled: boolean;
  include_comments: boolean;
  remote: string;
  local_ops: { pending: number; total: number };
  remote_ops: { loaded: number; new: number; ignored_private_comments: number };
  would_apply_count: number;
  conflict_keys: string[];
  blocked_keys: string[];
  withheld: { comments: number; local_only: number };
  revisions: { to_upload: string[]; to_download: string[]; missing_remote: string[] };
  document: { would_write: boolean };
};

/** Exact frozen-upload plan metadata a confirm request must echo. */
export type ReplicaPushExpectation = {
  revision: string;
  object: string;
  bytes: number;
  package_bytes: number;
  item_count: number;
  attachment_count: number;
};

export type ReplicaListExpectation = {
  revision: string;
  object: string;
  bytes: number;
};

export type OrgEnableExpectation = {
  enabled: boolean;
  include_comments: boolean;
};

export type StudioCloudResolveRequest =
  | { op: "replica_org_resolve"; key: string; choose: string; confirm: true }
  | {
      op: "replica_org_resolve";
      key: string;
      action: "set";
      value: Record<string, unknown>;
      confirm: true;
    }
  | { op: "replica_org_resolve"; key: string; action: "delete"; confirm: true };

export type StudioCloudRequest =
  | { op: "drive_status"; session?: string }
  | { op: "drive_policy"; session: string }
  | { op: "drive_policies"; limit?: number }
  | {
      op: "drive_policy_set";
      session: string;
      expected: number;
      policy: CloudPolicyFields;
      confirm: true;
    }
  | { op: "drive_pull"; sessions: string[]; mode?: "auto" | "all"; confirm: true }
  | { op: "drive_versions"; session: string }
  | {
      op: "drive_restore_version";
      session: string;
      version: string;
      expected: string;
      confirm: true;
    }
  | { op: "replica_status" }
  | { op: "replica_list" }
  | { op: "replica_push"; revision: string; confirm: false }
  | {
      op: "replica_push";
      revision: string;
      confirm: true;
      expected: ReplicaPushExpectation;
    }
  | {
      op: "replica_pull";
      revisions: string[];
      expected: ReplicaListExpectation[];
      confirm: true;
    }
  | { op: "replica_org_status" }
  | { op: "replica_org_preview"; direction?: OrgPreviewDirection }
  | {
      op: "replica_org_enable";
      enabled: boolean;
      include_comments?: boolean;
      expected: OrgEnableExpectation;
      confirm: true;
    }
  | { op: "replica_org_push"; expected: OrgPreviewExpectation; confirm: true }
  | { op: "replica_org_pull"; expected: OrgPreviewExpectation; confirm: true }
  | StudioCloudResolveRequest;

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function numberValue(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? value : 0;
}

function booleanValue(value: unknown): boolean {
  return value === true;
}

function stringArray(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((entry): entry is string => typeof entry === "string")
    : [];
}

function isNonNegativeInt(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isBoundedString(value: unknown, max: number): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= max;
}

function isSha256(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
}

function isBoundedStringArray(value: unknown, maxEntries: number, maxLength: number): value is string[] {
  return Array.isArray(value)
    && value.length <= maxEntries
    && value.every((entry) => typeof entry === "string" && entry.length <= maxLength);
}

/** Build the compact preview expectation sent back when confirming org sync. */
export function orgPreviewExpectation(preview: OrgPreviewView): OrgPreviewExpectation {
  const conflicts = Array.isArray(preview.conflicts) ? preview.conflicts : [];
  const blocked = Array.isArray(preview.blocked) ? preview.blocked : [];
  return {
    enabled: booleanValue(preview.enabled),
    include_comments: booleanValue(preview.include_comments),
    remote: typeof preview.remote === "string" ? preview.remote : "",
    local_ops: {
      pending: numberValue(preview.local_ops?.pending),
      total: numberValue(preview.local_ops?.total),
    },
    remote_ops: {
      loaded: numberValue(preview.remote_ops?.loaded),
      new: numberValue(preview.remote_ops?.new),
      ignored_private_comments: numberValue(preview.remote_ops?.ignored_private_comments),
    },
    would_apply_count: numberValue(preview.would_apply_count),
    conflict_keys: conflicts
      .map((conflict) => (isRecord(conflict) && typeof conflict.key === "string" ? conflict.key : ""))
      .filter(Boolean)
      .sort(),
    blocked_keys: blocked
      .map((entry) => (isRecord(entry) && typeof entry.key === "string" ? entry.key : ""))
      .filter(Boolean)
      .sort(),
    withheld: {
      comments: numberValue(preview.withheld?.comments),
      local_only: numberValue(preview.withheld?.local_only),
    },
    revisions: {
      to_upload: stringArray(preview.revisions?.to_upload).slice().sort(),
      to_download: stringArray(preview.revisions?.to_download).slice().sort(),
      missing_remote: stringArray(preview.revisions?.missing_remote).slice().sort(),
    },
    document: { would_write: booleanValue(preview.document?.would_write) },
  };
}

/** Build the exact preview expectation for one frozen replica upload plan. */
export function replicaPushExpectation(result: ReplicaPushResult): ReplicaPushExpectation {
  return {
    revision: result.revision,
    object: result.object,
    bytes: result.bytes,
    package_bytes: result.package_bytes,
    item_count: result.item_count,
    attachment_count: result.attachment_count,
  };
}

export function replicaListExpectation(row: ReplicaListItem): ReplicaListExpectation {
  return { revision: row.revision, object: row.object, bytes: row.bytes };
}

export function orgEnableExpectation(status: {
  enabled: boolean;
  include_comments: boolean;
}): OrgEnableExpectation {
  return { enabled: status.enabled, include_comments: status.include_comments };
}

/** Stable JSON used to compare preview expectations regardless of key order. */
export function canonicalJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (isRecord(value)) {
    const entries = Object.keys(value)
      .sort()
      .map((key) => `${JSON.stringify(key)}:${canonicalJson(value[key])}`);
    return `{${entries.join(",")}}`;
  }
  return JSON.stringify(value ?? null);
}

export function expectationsEqual(left: unknown, right: unknown): boolean {
  return canonicalJson(left) === canonicalJson(right);
}

export function parseOrgPreviewExpectation(value: unknown): OrgPreviewExpectation | null {
  if (!isRecord(value) || !isRecord(value.local_ops) || !isRecord(value.remote_ops)) return null;
  if (!isRecord(value.withheld) || !isRecord(value.revisions) || !isRecord(value.document)) return null;
  if (
    typeof value.enabled !== "boolean"
    || typeof value.include_comments !== "boolean"
    || !isBoundedString(value.remote, 4_096)
    || !isNonNegativeInt(value.would_apply_count)
    || typeof value.document.would_write !== "boolean"
  ) {
    return null;
  }
  const localPending = value.local_ops.pending;
  const localTotal = value.local_ops.total;
  const remoteLoaded = value.remote_ops.loaded;
  const remoteNew = value.remote_ops.new;
  const remoteIgnored = value.remote_ops.ignored_private_comments;
  if (
    !isNonNegativeInt(localPending)
    || !isNonNegativeInt(localTotal)
    || !isNonNegativeInt(remoteLoaded)
    || !isNonNegativeInt(remoteNew)
    || !isNonNegativeInt(remoteIgnored)
  ) {
    return null;
  }
  if (
    !isBoundedStringArray(value.conflict_keys, 50_000, 1_024)
    || !isBoundedStringArray(value.blocked_keys, 50_000, 1_024)
    || !isBoundedStringArray(value.revisions.to_upload, 50_000, 64)
    || !isBoundedStringArray(value.revisions.to_download, 50_000, 64)
    || !isBoundedStringArray(value.revisions.missing_remote, 50_000, 64)
  ) {
    return null;
  }
  const conflictKeys = value.conflict_keys;
  const blockedKeys = value.blocked_keys;
  const toUpload = value.revisions.to_upload;
  const toDownload = value.revisions.to_download;
  const missingRemote = value.revisions.missing_remote;
  const withheldComments = value.withheld.comments;
  const withheldLocalOnly = value.withheld.local_only;
  if (!isNonNegativeInt(withheldComments) || !isNonNegativeInt(withheldLocalOnly)) {
    return null;
  }
  return {
    enabled: value.enabled,
    include_comments: value.include_comments,
    remote: value.remote,
    local_ops: { pending: localPending, total: localTotal },
    remote_ops: { loaded: remoteLoaded, new: remoteNew, ignored_private_comments: remoteIgnored },
    would_apply_count: value.would_apply_count,
    conflict_keys: conflictKeys,
    blocked_keys: blockedKeys,
    withheld: { comments: withheldComments, local_only: withheldLocalOnly },
    revisions: {
      to_upload: toUpload,
      to_download: toDownload,
      missing_remote: missingRemote,
    },
    document: { would_write: value.document.would_write },
  };
}

export function parseReplicaPushExpectation(value: unknown): ReplicaPushExpectation | null {
  if (!isRecord(value)) return null;
  if (
    !isSha256(value.revision)
    || !isBoundedString(value.object, 1_024)
    || !isNonNegativeInt(value.bytes)
    || !isNonNegativeInt(value.package_bytes)
    || !isNonNegativeInt(value.item_count)
    || !isNonNegativeInt(value.attachment_count)
  ) {
    return null;
  }
  return {
    revision: value.revision,
    object: value.object,
    bytes: value.bytes,
    package_bytes: value.package_bytes,
    item_count: value.item_count,
    attachment_count: value.attachment_count,
  };
}

export function parseReplicaListExpectation(value: unknown): ReplicaListExpectation[] | null {
  if (!Array.isArray(value) || value.length === 0 || value.length > 16) return null;
  const result: ReplicaListExpectation[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) return null;
    if (
      !isSha256(entry.revision)
      || !isBoundedString(entry.object, 1_024)
      || !isNonNegativeInt(entry.bytes)
    ) {
      return null;
    }
    result.push({ revision: entry.revision, object: entry.object, bytes: entry.bytes });
  }
  return result;
}

export function parseOrgEnableExpectation(value: unknown): OrgEnableExpectation | null {
  if (!isRecord(value)) return null;
  if (typeof value.enabled !== "boolean" || typeof value.include_comments !== "boolean") {
    return null;
  }
  return { enabled: value.enabled, include_comments: value.include_comments };
}
