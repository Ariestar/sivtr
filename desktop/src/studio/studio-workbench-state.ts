/**
 * Pure state helpers and shared types for the NSH Studio workbench.
 *
 * The workbench signal store (`use-studio-workbench.ts`) and the Studio
 * panels both read these helpers so seed, validation, paste-position and
 * attachment-source rules stay in one place and are covered by tests.
 */
import {
  defaultDraftName,
  type StudioAttachment,
  type StudioCheckpoint,
  type StudioContext,
  type StudioDestination,
  type StudioDiff,
  type StudioDisclosure,
  type StudioFork,
  type StudioHistoryEntry,
  type StudioItem,
  type StudioItems,
  type StudioView,
} from "../lib/studio";
import {
  defaultInsertionPosition,
  type StudioClipboardEntry,
  type StudioFieldAction,
  type StudioFieldActionContext,
} from "../lib/studio-editor";

export type Draft = {
  name: string;
  revision: string;
  items: StudioItem[];
  /** 1-based display positions of selected items. */
  selected: number[];
  /** 0-based array position of the focused item; -1 when the draft is empty. */
  focus: number;
  /** Saved view head this draft was based on, used for CAS writes. */
  expected: string | null;
  /** Whether the working revision is exactly the saved view head. */
  saved: boolean;
};

export type Drafts = Record<StudioDestination, Draft | null>;

export type Phase = "idle" | "loading" | "ready" | "error";

export type Confirm =
  | { kind: "fork"; revision: string; itemCount: number }
  | { kind: "save"; name: string; head: string; revision: string };

export type PendingFieldAction = {
  action: StudioFieldAction;
  context: StudioFieldActionContext;
};

export type ComposePart = {
  source: string;
  revision: string;
  itemCount: number;
};

export type StudioSourcePane = {
  source: string;
  revision: string;
  items: StudioItem[];
  selected: number[];
  focus: number;
};

export type ContextPreview = {
  revision: string;
  preview: StudioContext;
};

export type DisclosurePreview = {
  revision: string;
  result: StudioDisclosure;
};

export type DiffPreview = {
  left: string;
  right: string;
  changes: StudioDiff["changes"];
};

export type BranchResult = StudioFork;
export type StudioClipboardRecord = StudioClipboardEntry;
export type StudioHistoryRecord = StudioHistoryEntry;
export type StudioCheckpointEntry = StudioCheckpoint;
export type StudioAttachmentEntry = StudioAttachment;
export type StudioViewEntry = StudioView;

export const CONTEXT_BUDGET_DEFAULT = "8000";

export function errorMessage(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

export function emptyDrafts(): Drafts {
  return { branch: null, cloud: null, share: null };
}

export function seedDraft(
  destination: StudioDestination,
  source: string,
  seed: StudioItems,
  views: readonly StudioView[],
): Draft {
  const name = defaultDraftName(destination, source);
  const view = views.find((entry) => entry.name === name);
  return {
    name,
    revision: seed.revision,
    items: seed.items,
    selected: [],
    focus: seed.items.length > 0 ? 0 : -1,
    expected: view?.revision ?? null,
    saved: view?.revision === seed.revision,
  };
}

export type BudgetValidation =
  | { ok: true; budget: number }
  | { ok: false; error: string };

export function validateContextBudget(value: string): BudgetValidation {
  const budget = Number(value);
  if (!Number.isSafeInteger(budget) || budget < 1 || budget > 1_000_000) {
    return { ok: false, error: "Token budget must be a whole number between 1 and 1000000." };
  }
  return { ok: true, budget };
}

/** Clamp a paste insertion position to the active draft's 1..count+1 range. */
export function clampPastePosition(value: number, itemCount: number): number {
  const count = Number.isSafeInteger(itemCount) && itemCount > 0 ? itemCount : 0;
  return Math.min(Math.max(value, 1), count + 1);
}

/** Current insertion position shown by the clipboard bar. */
export function currentPastePosition(
  selected: readonly number[],
  focus: number,
  itemCount: number,
  override: number | null,
): number {
  const base = override ?? defaultInsertionPosition(selected, focus, itemCount);
  return clampPastePosition(base, itemCount);
}

/** Distinct, sorted non-empty item sources used for attachment source choice. */
export function attachmentSourceOptions(items: readonly StudioItem[]): string[] {
  return Array.from(
    new Set(items.map((item) => item.source).filter((entry) => entry.length > 0)),
  ).sort();
}

/**
 * Resolve the source attached to a new attachment: multi-source drafts must
 * choose explicitly (`""`), single-source or source-less drafts use the
 * available source.
 */
export function resolveAttachmentSource(
  sourceOptions: readonly string[],
  sourceChoice: string,
  fallback: string,
): string {
  if (sourceOptions.length > 1) return sourceChoice;
  return sourceOptions[0] ?? fallback;
}

/** Next source selection when the draft's source set changes. */
export function nextSourceChoice(
  sourceOptions: readonly string[],
  fallback: string,
  current: string,
): string {
  if (sourceOptions.length === 0) return fallback;
  if (sourceOptions.length === 1) return sourceOptions[0];
  return sourceOptions.includes(current) ? current : "";
}

/** Default merge insertion position for the active draft item count. */
export function defaultMergeInsertAt(itemCount: number): string {
  const count = Number.isSafeInteger(itemCount) && itemCount > 0 ? itemCount : 0;
  return String(count + 1);
}

/** Human detail line for a history entry (first four non-empty fields). */
export function historyDetail(entry: StudioHistoryEntry): string {
  return Object.entries(entry)
    .filter(([key, value]) => key !== "revision" && value !== null && value !== undefined && value !== "")
    .slice(0, 4)
    .map(([key, value]) => `${key}=${typeof value === "string" ? value : JSON.stringify(value)}`)
    .join(" · ");
}

export function attachmentKey(
  attachment: Pick<StudioAttachment, "source" | "index" | "hash" | "origin_revision">,
): string {
  return `${attachment.source}\u0000${attachment.index}\u0000${attachment.hash}\u0000${attachment.origin_revision}`;
}

export function shortHash(hash: string): string {
  return hash.length > 12 ? `${hash.slice(0, 12)}…` : hash;
}

export function attachmentLabel(attachment: Pick<StudioAttachment, "name" | "hash">): string {
  return attachment.name || `attachment ${shortHash(attachment.hash)}`;
}

export function composeQueueHasRevision(parts: readonly ComposePart[], revision: string): boolean {
  return parts.some((part) => part.revision === revision);
}
