/**
 * Session Studio contracts shared by the local API route and the desktop workbench.
 *
 * The daemon owns capture, edit, view, history, undo/redo and compose
 * semantics. This module only describes the wire shape, validates nothing that
 * the server must not trust, and projects daemon-returned items for display.
 */
import { displayTime, valueText } from "./conversation";
import {
  classifyFieldValue,
  FIELD_HIDDEN,
  FIELD_MASKED,
} from "./studio-protection";
import { fetchJson } from "./utils";
import type { StudioBranchRequest } from "./studio-branch";

export type StudioDestination = "branch" | "cloud" | "share";

export const STUDIO_DESTINATIONS: {
  key: StudioDestination;
  label: string;
  description: string;
}[] = [
  { key: "branch", label: "Branch", description: "Independent branch draft" },
  { key: "cloud", label: "Cloud", description: "Cloud-bound draft" },
  { key: "share", label: "Share", description: "Share-bound draft" },
];

export type StudioItem = {
  source: string;
  revision: string;
  index: number;
  kind: "event" | "record";
  value: unknown;
};

export type StudioItems = {
  revision: string;
  items: StudioItem[];
};

export type StudioView = {
  name: string;
  revision: string;
  [key: string]: unknown;
};

export type StudioHistoryEntry = {
  revision: string;
  [key: string]: unknown;
};

/**
 * Edit payloads use 1-based display indices of the current revision. `mask`
 * and `replace` write a derived value; the captured source revision stays
 * untouched.
 */
export type StudioEdit =
  | { action: "keep" | "exclude" | "order"; indices: number[] }
  | { action: "mask"; index: number; path: string }
  | { action: "replace"; index: number; path: string; value: unknown };

export type StudioRequestPayload =
  | { op: "capture"; source: string; name?: string; expected?: string }
  | { op: "show"; revision: string; name?: string; expected?: string }
  | { op: "edit"; revision: string; edits: StudioEdit[]; name?: string; expected?: string }
  | { op: "views" }
  | { op: "history"; name: string }
  | { op: "undo" | "redo"; name: string; expected: string }
  | { op: "compose"; revisions: string[]; name?: string; expected?: string }
  | { op: "fork"; revision: string }
  | { op: "disclose"; revision: string; include_attachments?: boolean; export: true }
  | { op: "context"; revision: string; budget_tokens?: number }
  | { op: "inspect"; revision: string }
  | { op: "diff"; left: string; right: string }
  | { op: "marks"; revision: string }
  | { op: "mark"; revision: string; index: number; kind: StudioMarkKind; label?: string }
  | { op: "checkpoint"; name: string; revision: string }
  | { op: "checkpoints" }
  | { op: "restore"; checkpoint: string }
  | { op: "pinned"; revision: string }
  | { op: "library_list"; state?: string; query?: string; limit?: number; offset?: number }
  | { op: "library_restore"; sessions: string[] }
  | { op: "collection_list" }
  // P1 field protection and attachment adapter.
  | StudioFieldProtectionPayload
  | { op: "attachment_list"; revision: string }
  | { op: "attachment_read"; hashes: string[] }
  | { op: "attachment_verify"; hashes: string[] }
  | { op: "attachment_refs"; hash: string }
  | ({ op: "attachment_attach" } & StudioAttachmentAttachInput)
  | ({ op: "attachment_detach" } & StudioAttachmentDetachInput)
  | StudioBranchRequest;

export type StudioFieldRequestTarget = {
  index: number;
  path: string;
};

export type StudioFieldProtectionPayload =
  | { op: "field_hide"; revision: string; fields: StudioFieldRequestTarget[] }
  | {
    op: "field_encrypt" | "field_decrypt";
    revision: string;
    fields: StudioFieldRequestTarget[];
    key: string;
  };

export type StudioAttachment = {
  index: number;
  source: string;
  origin_revision: string;
  hash: string;
  media_type: string;
  name: string | null;
  at: string | null;
  bytes: number;
};

export type StudioAttachmentMeta = Omit<StudioAttachment, "source" | "origin_revision">;

export type StudioAttachmentList = {
  revision: string;
  attachments: StudioAttachment[];
  total_bytes: number;
};

export type StudioAttachmentVerify = {
  attachments: { hash: string; bytes: number; verified: true }[];
  total_bytes: number;
};

export type StudioAttachmentRef = Omit<StudioAttachment, "hash"> & { revision: string };

export type StudioAttachmentRefs = {
  hash: string;
  refs: StudioAttachmentRef[];
  count: number;
  truncated: boolean;
};

export type StudioAttachmentPayload = {
  hash: string;
  bytes: number;
  data: string;
};

export type StudioAttachmentRead = {
  attachments: StudioAttachmentPayload[];
  total_bytes: number;
};

export type StudioAttachmentAttachInput = {
  revision: string;
  media_type: string;
  data: string;
  name?: string;
  expected_hash?: string;
  source?: string;
};

export type StudioAttachmentAttachResult = {
  revision: string;
  items: StudioItem[];
  attachment: StudioAttachmentMeta;
};

export type StudioAttachmentDetachInput = {
  revision: string;
  index: number;
  source?: string;
};

export type StudioAttachmentDetachResult = {
  revision: string;
  items: StudioItem[];
  removed: StudioAttachmentMeta;
  remaining_refs: number;
};

export type StudioMarkKind = "pin" | "comment" | "bookmark" | "fold";

export type StudioMark = {
  index: number;
  kind: StudioMarkKind;
  label: string;
};

export const STUDIO_MARKS: {
  kind: StudioMarkKind;
  label: string;
  description: string;
}[] = [
  { kind: "pin", label: "Pin", description: "Pin this item; pinned items can seed a new revision" },
  { kind: "bookmark", label: "Bookmark", description: "Bookmark this item for later navigation" },
  { kind: "comment", label: "Comment", description: "Attach a local note to this item" },
  { kind: "fold", label: "Fold", description: "Mark this item as folded for reading" },
];

export type StudioFork = {
  session_id: string;
  revision: string;
  sources?: string[];
  native?: boolean;
};

export type StudioCheckpoint = {
  name: string;
  revision: string;
  op?: string;
  created?: string;
};

export type StudioDiffChange = {
  index: number;
  before: unknown;
  after: unknown;
};

export type StudioDiff = {
  changes: StudioDiffChange[];
};

export type StudioDisclosureRecord = {
  ref: string;
  title: string;
  parts: number;
  bytes: number;
};

export type StudioDisclosureAttachment = {
  hash: string;
  media_type: string;
  name?: string | null;
  at?: string | null;
  bytes: number;
  included: boolean;
};

export type StudioDisclosure = {
  op: "disclose";
  revision: string;
  digest: string;
  scope: string;
  include_attachments: boolean;
  session: string;
  record_count: number;
  attachment_count: number;
  attachment_bytes: number;
  record_bytes: number;
  redactions: number;
  warnings: string[];
  records: StudioDisclosureRecord[];
  attachments: StudioDisclosureAttachment[];
  export?: { records: unknown[]; attachments: StudioDisclosureAttachment[] };
};

export type StudioContextItem = {
  source?: string;
  kind: string;
  index: number;
  estimated_tokens: number;
  preview: string;
};

export type StudioContext = {
  source: string;
  revision: string;
  runtime: { mode: string; provider: string | null; reason: string };
  selection: {
    item_kind: string;
    sources: string[];
    total: number;
    included: number;
  };
  budget: {
    limit_tokens: number | null;
    estimated_tokens: number;
    truncated: boolean;
    dropped: unknown[];
  };
  cost: {
    model: string | null;
    estimated_input_tokens: number;
    cost_microdollars: number | null;
    priced: boolean;
    note?: string | null;
  };
  items: StudioContextItem[];
  text_kind: string | null;
  context_text: string | null;
  loss: string[];
  notice: string | null;
};

export type StudioLibrarySession = {
  session: string;
  global_id: string;
  provider: string;
  session_id: string;
  title: string | null;
  record_count: number;
  started_at: string | null;
  ended_at: string | null;
  state: string;
  tags: string[];
  collections: string[];
};

export type StudioLibraryList = {
  op: "library_list";
  state: string;
  total: number;
  count: number;
  offset: number;
  limit: number;
  items: StudioLibrarySession[];
  counts: Record<string, number>;
};

export type StudioLibraryRestore = {
  op: "library_restore";
  state: string;
  audit: number | null;
  changed: { session: string; global_id: string; before?: string; after?: string }[];
  unchanged: { session: string; global_id: string; state?: string }[];
};

export type StudioCollection = {
  id: string;
  name: string;
  description: string;
  created_at: string;
  updated_at: string;
  explicit_members?: number;
  members?: number | null;
  members_truncated?: boolean;
};

export type StudioCollectionList = {
  op: "collection_list";
  collections: StudioCollection[];
  members_truncated: boolean;
};

/**
 * Browser-side entry point. The route validates the payload and rebuilds the
 * daemon request from an explicit allowlist; the raw body is never forwarded.
 */
export function studioApi<T>(payload: StudioRequestPayload): Promise<T> {
  return fetchJson<T>("/api/studio", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
}

/** Restore library sessions through the allowlisted studio operation. */
export function restoreLibrarySessions(sessions: string[]): Promise<StudioLibraryRestore> {
  return studioApi<StudioLibraryRestore>({ op: "library_restore", sessions });
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

export function revisionLabel(revision: string | null | undefined): string {
  if (!revision) return "—";
  return revision.length > 12 ? revision.slice(0, 12) : revision;
}

/** Default view name for a destination's draft. */
export function defaultDraftName(destination: StudioDestination, source: string): string {
  const segments = source.replace(/\\/g, "/").split("/").filter(Boolean);
  const label = segments
    .slice(-2)
    .join("-")
    .replace(/[^a-zA-Z0-9._-]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return `${destination}-${(label || "session").slice(0, 48)}`;
}

function displayProjectedText(text: string): string {
  if (text === FIELD_MASKED || text === FIELD_HIDDEN) return text;
  if (classifyFieldValue(text) === "encrypted") return "[encrypted field]";
  return text;
}

export function studioItemTitle(item: StudioItem): string {
  const value = asRecord(item.value);
  if (typeof value?.title === "string" && value.title.trim()) {
    return displayProjectedText(value.title.trim());
  }
  if (item.kind === "event") {
    for (const key of ["kind", "type", "role"]) {
      const candidate = value?.[key];
      if (typeof candidate === "string" && candidate.trim()) return candidate.trim();
    }
    return "Event";
  }
  return "Record";
}

/** Text projection for the preview. The raw item value is never sent onward. */
export function studioItemBody(item: StudioItem): string {
  const value = asRecord(item.value);
  if (item.kind === "record") {
    const parts = Array.isArray(value?.parts) ? value.parts : [];
    const chunks: string[] = [];
    for (const part of parts) {
      const partRecord = asRecord(part);
      if (!partRecord) continue;
      const input = displayProjectedText(valueText(partRecord.content ?? partRecord.input).trim());
      if (input) chunks.push(input);
      const output = displayProjectedText(valueText(partRecord.output).trim());
      if (output && output !== input) chunks.push(output);
    }
    if (chunks.length > 0) return chunks.join("\n\n");
  }
  const content = value?.content ?? value?.text ?? value?.message ?? value?.output ?? value?.input;
  const projected = displayProjectedText(valueText(content).trim());
  if (projected) return projected;
  if (value) return valueText(value).trim();
  return typeof item.value === "string" ? displayProjectedText(item.value) : "";
}

export function studioItemAt(item: StudioItem): string {
  const value = asRecord(item.value);
  const time = asRecord(value?.time);
  const at = time?.started_at ?? time?.ended_at ?? value?.occurred_at ?? value?.at;
  return typeof at === "string" ? displayTime(at) : "—";
}

export function studioItemStatus(item: StudioItem): string {
  const value = asRecord(item.value);
  if (typeof value?.status === "string") return value.status;
  const status = asRecord(value?.status);
  if (typeof status?.outcome === "string") return status.outcome;
  return "—";
}

export function studioItemJsonLength(item: StudioItem): number {
  try {
    return JSON.stringify(item.value)?.length ?? 0;
  } catch {
    return 0;
  }
}

export function studioJson(value: unknown, limit = 8_000): string {
  let text: string;
  try {
    text = JSON.stringify(value, null, 2) ?? String(value);
  } catch {
    text = String(value);
  }
  if (text.length <= limit) return text;
  return `${text.slice(0, limit)}\n… [truncated for display]`;
}

/** List top-level JSON Pointer paths so the mask/replace fields have hints. */
export function topLevelJsonPaths(value: unknown): string[] {
  const record = asRecord(value);
  if (!record) return [];
  return Object.keys(record)
    .slice(0, 40)
    .map((key) => `/${key.replace(/~/g, "~0").replace(/\//g, "~1")}`);
}

export function composeSummary(source: string, revision: string, itemCount: number): string {
  return `${source} · ${itemCount} item(s) · ${revisionLabel(revision)}`;
}

export function markKindLabel(kind: StudioMarkKind): string {
  return STUDIO_MARKS.find((mark) => mark.kind === kind)?.label ?? kind;
}

/** Short label for a raw daemon value such as a diff-side item. */
export function studioValueLabel(value: unknown): string {
  const record = asRecord(value);
  if (typeof record?.title === "string" && record.title.trim()) return record.title.trim();
  const text = valueText(
    record?.text ?? record?.content ?? record?.message ?? record?.input ?? record?.output ?? value,
  ).trim();
  if (text) return text.length > 80 ? `${text.slice(0, 80)}…` : text;
  for (const key of ["kind", "type", "role", "name"]) {
    const candidate = record?.[key];
    if (typeof candidate === "string" && candidate.trim()) return candidate.trim();
  }
  return "(empty)";
}
