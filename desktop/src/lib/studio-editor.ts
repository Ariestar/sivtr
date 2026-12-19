/**
 * Framework-free state and projection helpers for the desktop Studio editor.
 *
 * Everything here is deterministic and synchronous unless it explicitly takes
 * a request function. The workbench and its components call these helpers so
 * selection, clipboard planning, field projection, tool pairing, folding and
 * diff explanations are exercised by repeatable pure tests.
 */
import {
  revisionLabel,
  studioItemAt,
  studioItemBody,
  studioItemTitle,
  type StudioDiffChange,
  type StudioEdit,
  type StudioItem,
  type StudioItems,
  type StudioMark,
  type StudioRequestPayload,
} from "./studio";
import { classifyFieldValue } from "./studio-protection";

const MISSING = Symbol("missing");
const MAX_VISUAL_FIELDS = 80;
const MAX_FIELD_DEPTH = 8;
const MAX_DIFF_FIELDS = 24;
const MAX_DIFF_DEPTH = 8;
const MAX_DIFF_TEXT = 140;
const MAX_COMPOSE_REVISIONS = 128;
const MAX_PASTE_INDICES = 10_000;

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function isSafePosition(value: number, count: number): boolean {
  return Number.isSafeInteger(value) && value >= 1 && value <= count;
}

// ---------------------------------------------------------------------------
// Selection and keyboard intent
// ---------------------------------------------------------------------------

export type StudioListIntent =
  | { type: "focus"; focus: number; extend: boolean }
  | { type: "toggle"; position: number }
  | { type: "all" }
  | { type: "none" }
  | { type: "invert" }
  | { type: "exclude" }
  | { type: "move"; position: number; direction: -1 | 1 };

export type StudioFocusState = {
  selected: number[];
  focus: number;
  anchor: number | null;
};

export function rangePositions(anchor: number, target: number): number[] {
  if (!Number.isSafeInteger(anchor) || !Number.isSafeInteger(target) || anchor < 1 || target < 1) {
    return [];
  }
  const low = Math.min(anchor, target);
  const high = Math.max(anchor, target);
  return Array.from({ length: high - low + 1 }, (_, offset) => low + offset);
}

export function normalizeSelection(selected: readonly number[], count: number): number[] {
  const limit = Number.isSafeInteger(count) && count > 0 ? count : 0;
  const unique = new Set<number>();
  for (const position of selected) {
    if (isSafePosition(position, limit)) unique.add(position);
  }
  return [...unique].sort((left, right) => left - right);
}

export function allPositions(count: number): number[] {
  if (!Number.isSafeInteger(count) || count < 1) return [];
  return Array.from({ length: count }, (_, index) => index + 1);
}

export function toggleSelection(
  selected: readonly number[],
  position: number,
  count: number,
): number[] {
  if (!isSafePosition(position, count)) return normalizeSelection(selected, count);
  const current = normalizeSelection(selected, count);
  return current.includes(position)
    ? current.filter((entry) => entry !== position)
    : normalizeSelection([...current, position], count);
}

export function addRangeSelection(
  selected: readonly number[],
  anchor: number,
  target: number,
  count: number,
): number[] {
  const range = rangePositions(anchor, target).filter((position) => isSafePosition(position, count));
  return normalizeSelection([...normalizeSelection(selected, count), ...range], count);
}

export function replaceRangeSelection(anchor: number, target: number, count: number): number[] {
  const range = rangePositions(anchor, target).filter((position) => isSafePosition(position, count));
  return normalizeSelection(range, count);
}

export function invertSelection(selected: readonly number[], count: number): number[] {
  const current = new Set(normalizeSelection(selected, count));
  return allPositions(count).filter((position) => !current.has(position));
}

export function clampDraftFocus(focus: number, length: number): number {
  if (length <= 0) return -1;
  if (!Number.isSafeInteger(focus)) return 0;
  return Math.min(Math.max(focus, 0), length - 1);
}

/**
 * Apply a focus move from the keyboard. Moving without `extend` only moves the
 * cursor (matching the existing workbench contract); extending unions the
 * inclusive anchor..next range into the selection.
 */
export function applyFocusMove(
  state: StudioFocusState,
  nextFocus: number,
  extend: boolean,
  count: number,
): StudioFocusState {
  if (count <= 0) return { selected: [], focus: -1, anchor: null };
  const focus = clampDraftFocus(nextFocus, count);
  if (!extend) {
    return {
      selected: normalizeSelection(state.selected, count),
      focus,
      anchor: state.focus < 0 ? focus + 1 : state.anchor,
    };
  }
  if (state.focus < 0) {
    return {
      selected: addRangeSelection(state.selected, focus + 1, focus + 1, count),
      focus,
      anchor: focus + 1,
    };
  }
  const anchor = state.anchor ?? state.focus + 1;
  const selected = addRangeSelection(state.selected, anchor, focus + 1, count);
  return { selected, focus, anchor };
}

export function listKeyIntent(input: {
  key: string;
  shiftKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  count: number;
  focus: number;
  reorderable: boolean;
  canExclude: boolean;
}): StudioListIntent | null {
  const { key, shiftKey, ctrlKey, metaKey, altKey, count, focus, reorderable, canExclude } = input;
  if (altKey && !ctrlKey && !metaKey && (key === "ArrowUp" || key === "ArrowDown")) {
    if (!reorderable || count < 2 || focus < 0 || focus >= count) return null;
    const direction = key === "ArrowUp" ? -1 : 1;
    const target = focus + direction;
    if (target < 0 || target >= count) return null;
    return { type: "move", position: focus + 1, direction };
  }
  if (ctrlKey || metaKey || altKey) return null;
  if (count <= 0) return null;
  if (key === "ArrowDown" || key === "j") {
    return { type: "focus", focus: focus < 0 ? 0 : Math.min(count - 1, focus + 1), extend: shiftKey };
  }
  if (key === "ArrowUp" || key === "k") {
    return { type: "focus", focus: focus < 0 ? 0 : Math.max(0, focus - 1), extend: shiftKey };
  }
  if (key === "Home" || key === "End") {
    return { type: "focus", focus: key === "Home" ? 0 : count - 1, extend: shiftKey };
  }
  if (key === " " || key === "Spacebar") {
    return { type: "toggle", position: clampDraftFocus(focus, count) + 1 };
  }
  if (key === "Escape") return { type: "none" };
  if (key === "a") return { type: "all" };
  if (key === "i") return { type: "invert" };
  if ((key === "x" || key === "Delete" || key === "Backspace") && canExclude) {
    return { type: "exclude" };
  }
  return null;
}

/** Default insertion point: after the last selected item, else after focus. */
export function defaultInsertionPosition(
  selected: readonly number[],
  focus: number,
  count: number,
): number {
  const positions = normalizeSelection(selected, count);
  if (positions.length > 0) return Math.min(count + 1, positions[positions.length - 1] + 1);
  if (focus >= 0 && focus < count) return Math.min(count + 1, focus + 2);
  return 1;
}

// ---------------------------------------------------------------------------
// Reorder
// ---------------------------------------------------------------------------

/**
 * Permutation for the daemon's `order` edit: the returned array lists the old
 * 1-based positions in their new order. Returns null for a no-op/invalid move.
 */
export function movePermutation(count: number, from: number, to: number): number[] | null {
  if (!Number.isSafeInteger(count) || count < 1) return null;
  if (!isSafePosition(from, count) || !isSafePosition(to, count) || from === to) return null;
  const order = allPositions(count);
  const [moved] = order.splice(from - 1, 1);
  order.splice(to - 1, 0, moved);
  return order;
}

export function dragDropTarget(
  from: number,
  over: number,
): { to: number; side: "before" | "after" | null } {
  if (!Number.isSafeInteger(from) || !Number.isSafeInteger(over) || from === over) {
    return { to: over, side: null };
  }
  return { to: over, side: from < over ? "after" : "before" };
}

// ---------------------------------------------------------------------------
// Item provenance and tool-call/result pairing
// ---------------------------------------------------------------------------

export function itemRecordRef(item: StudioItem): string | null {
  const raw = (item as StudioItem & { record_ref?: unknown }).record_ref;
  return typeof raw === "string" && raw.length > 0 ? raw : null;
}

/** Human title for lists, clipboard entries, reading and diffs. */
export function itemDisplayTitle(item: StudioItem): string {
  const title = studioItemTitle(item);
  const value = asRecord(item.value);
  if (!value) return title;
  if (item.kind === "event") {
    const kind = typeof value.kind === "string" ? value.kind : "";
    if (title === kind || title === "Event") {
      if (kind === "tool_call" && typeof value.name === "string" && value.name.trim()) {
        return value.name.trim();
      }
      if (kind === "message" && typeof value.text === "string" && value.text.trim()) {
        return clipText(value.text, 64);
      }
    }
  }
  return title;
}

export type ToolPairInfo = {
  role: "call" | "result" | null;
  pairingId: string | null;
  pairedPositions: number[];
  hint: string | null;
};

type ToolRole = {
  role: "call" | "result";
  pairingId: string;
};

function eventToolRole(item: StudioItem): ToolRole | null {
  if (item.kind !== "event") return null;
  const value = asRecord(item.value);
  const kind = typeof value?.kind === "string" ? value.kind : "";
  const role = kind === "tool_call" ? "call" : kind === "tool_update" ? "result" : null;
  if (!role) return null;
  const rawId = value?.call_id;
  return { role, pairingId: typeof rawId === "string" ? rawId.trim() : "" };
}

export function buildToolPairMap(items: readonly StudioItem[]): Map<number, ToolPairInfo> {
  const roles = items.map((item) => eventToolRole(item));
  const calls = new Map<string, number[]>();
  const results = new Map<string, number[]>();
  const scopeKey = (item: StudioItem, pairingId: string) =>
    `${item.source}\u0000${item.revision}\u0000${pairingId}`;
  roles.forEach((role, index) => {
    if (!role || !role.pairingId) return;
    const key = scopeKey(items[index], role.pairingId);
    const target = role.role === "call" ? calls : results;
    const list = target.get(key) ?? [];
    list.push(index + 1);
    target.set(key, list);
  });
  const map = new Map<number, ToolPairInfo>();
  roles.forEach((role, index) => {
    const position = index + 1;
    if (!role) {
      map.set(position, { role: null, pairingId: null, pairedPositions: [], hint: null });
      return;
    }
    if (!role.pairingId) {
      const hint = role.role === "call"
        ? "This tool call has no call_id, so no result is linked."
        : "This tool result has no call_id, so no call is linked.";
      map.set(position, { role: role.role, pairingId: null, pairedPositions: [], hint });
      return;
    }
    const key = scopeKey(items[index], role.pairingId);
    const counterpart = (role.role === "call" ? results : calls).get(key) ?? [];
    const pairedPositions = counterpart.filter((entry) => entry !== position).sort((a, b) => a - b);
    const missingHint = pairedPositions.length === 0
      ? role.role === "call"
        ? `No matching tool_update with call_id "${role.pairingId}" in this revision.`
        : `No matching tool_call with call_id "${role.pairingId}" in this revision.`
      : null;
    map.set(position, {
      role: role.role,
      pairingId: role.pairingId,
      pairedPositions,
      hint: missingHint,
    });
  });
  return map;
}

export function toolPairForPosition(
  items: readonly StudioItem[],
  position: number,
): ToolPairInfo {
  const info = buildToolPairMap(items).get(position);
  return info ?? { role: null, pairingId: null, pairedPositions: [], hint: null };
}

/**
 * Toggle one position. When tool-pair linking is on, adding selects the paired
 * call/result together and removing drops the selected pair together, so a
 * linked pair can still be toggled off in one action.
 */
export function toggleSelectionWithPairs(
  items: readonly StudioItem[],
  selected: readonly number[],
  position: number,
  linkPairs: boolean,
): number[] {
  const count = items.length;
  const current = normalizeSelection(selected, count);
  if (!isSafePosition(position, count)) return current;
  if (!linkPairs) return toggleSelection(current, position, count);
  const pairs = buildToolPairMap(items).get(position)?.pairedPositions ?? [];
  if (current.includes(position)) {
    const remove = new Set<number>([position, ...pairs]);
    return current.filter((entry) => !remove.has(entry));
  }
  return normalizeSelection([...current, position, ...pairs], count);
}

/**
 * Link tool calls and results only when a non-empty call_id pairs them.
 * Items without a matching ID are never guessed by name or adjacency.
 */
export function expandSelectionWithPairs(
  items: readonly StudioItem[],
  selected: readonly number[],
): number[] {
  const count = items.length;
  const next = new Set(normalizeSelection(selected, count));
  if (next.size === 0) return [];
  const pairs = buildToolPairMap(items);
  let changed = true;
  let guard = 0;
  while (changed && guard <= count) {
    changed = false;
    guard += 1;
    for (const position of [...next]) {
      const info = pairs.get(position);
      if (!info) continue;
      for (const paired of info.pairedPositions) {
        if (isSafePosition(paired, count) && !next.has(paired)) {
          next.add(paired);
          changed = true;
        }
      }
    }
  }
  return normalizeSelection([...next], count);
}

// ---------------------------------------------------------------------------
// Visual fields: labels, plain-text message editing, masking
// ---------------------------------------------------------------------------

export type StudioVisualFieldGroup = "message" | "tool-call" | "tool-result" | "title" | "other";

export type StudioVisualField = {
  path: string;
  label: string;
  text: string;
  group: StudioVisualFieldGroup;
  maskable: boolean;
};

export function escapePointerToken(token: string): string {
  return token.replace(/~/g, "~0").replace(/\//g, "~1");
}

export function unescapePointerToken(token: string): string {
  return token.replace(/~1/g, "/").replace(/~0/g, "~");
}

function pointerFromTokens(tokens: readonly string[]): string {
  return tokens.length === 0 ? "" : `/${tokens.map(escapePointerToken).join("/")}`;
}

/** Human suffix for nested JSON leaves inside an editable content field. */
function nestedFieldSuffix(tokens: readonly string[]): string {
  if (tokens.length === 0) return "";
  // Drop WorkContent wrappers ({Text:{content:...}}, {Json:...}) and array indices.
  const cleaned = tokens.filter(
    (token) => !/^(0|[1-9]\d*)$/.test(token) && token !== "Text" && token !== "Json" && token !== "content",
  );
  return cleaned.length > 0 ? ` (${cleaned.join(".")})` : "";
}

export function resolveJsonPointer(value: unknown, path: string): unknown {
  if (path === "") return value;
  if (!path.startsWith("/")) return undefined;
  let current: unknown = value;
  for (const raw of path.split("/").slice(1)) {
    const token = unescapePointerToken(raw);
    if (Array.isArray(current)) {
      if (!/^(0|[1-9]\d*)$/.test(token)) return undefined;
      const index = Number(token);
      if (index >= current.length) return undefined;
      current = current[index];
      continue;
    }
    const record = asRecord(current);
    if (!record || !Object.prototype.hasOwnProperty.call(record, token)) return undefined;
    current = record[token];
  }
  return current;
}

export function humanizePointer(path: string): string {
  if (!path) return "value";
  return path
    .split("/")
    .slice(1)
    .map((token) => unescapePointerToken(token))
    .join(" / ");
}

function fieldLabelForEvent(
  kind: string,
  role: string,
  root: string,
  nestedTokens: string[],
  path: string,
): { label: string; group: StudioVisualFieldGroup } {
  let base: string;
  let group: StudioVisualFieldGroup = "other";
  if (root === "text") {
    base = kind === "message" || !kind ? "Message text" : "Event text";
    group = "message";
  } else if (root === "input") {
    base = kind === "tool_call" ? "Tool call input" : "Input";
    group = kind === "tool_call" ? "tool-call" : "other";
  } else if (root === "output") {
    base = kind === "tool_update" ? "Tool result" : "Output";
    group = kind === "tool_update" ? "tool-result" : "other";
  } else if (root === "request") {
    base = "Permission request";
  } else if (root === "name") {
    base = kind === "tool_call" ? "Tool name" : kind === "attachment" ? "Attachment name" : "Name";
    group = kind === "attachment" ? "other" : "title";
  } else if (root === "items") {
    base = "Plan item";
  } else if (root === "model") {
    base = "Model";
  } else if (root === "payload") {
    base = "Payload";
  } else {
    base = humanizePointer(path);
  }
  return { label: `${base}${nestedFieldSuffix(nestedTokens)}`, group };
}

function fieldLabelForRecordPart(
  partKind: string,
  role: string,
  partIndex: number,
  field: string,
  nestedTokens: string[],
): { label: string; group: StudioVisualFieldGroup } {
  const part = `Part ${partIndex + 1}`;
  let base: string;
  let group: StudioVisualFieldGroup = "other";
  if (field === "content") {
    base = partKind === "message" ? "Message text" : "Content";
    group = partKind === "message" ? "message" : "other";
  } else if (field === "input") {
    base = "Tool call input";
    group = "tool-call";
  } else if (field === "output") {
    base = "Tool result";
    group = "tool-result";
  } else if (field === "title") {
    base = "Title";
    group = "title";
  } else {
    base = field === "label" ? "Label" : humanizePointer(field);
  }
  const roleSuffix = partKind === "message" && role ? ` (${role})` : "";
  const nested = nestedFieldSuffix(nestedTokens);
  return { label: `${base}${roleSuffix} · ${part}${nested}`, group };
}

export function visualFields(item: StudioItem): StudioVisualField[] {
  const fields: StudioVisualField[] = [];
  const seen = new Set<string>();
  const value = asRecord(item.value);
  if (!value) return fields;

  const push = (
    path: string,
    text: string,
    label: string,
    group: StudioVisualFieldGroup,
  ) => {
    if (fields.length >= MAX_VISUAL_FIELDS || seen.has(path) || !path.startsWith("/")) return;
    seen.add(path);
    fields.push({ path, label, text, group, maskable: true });
  };

  const walkStrings = (
    node: unknown,
    baseTokens: string[],
    onLeaf: (tokens: string[], text: string) => void,
    depth = 0,
  ) => {
    if (typeof node === "string") {
      onLeaf(baseTokens, node);
      return;
    }
    if (depth >= MAX_FIELD_DEPTH || node === null || typeof node !== "object") return;
    if (Array.isArray(node)) {
      node.forEach((entry, index) => {
        walkStrings(entry, [...baseTokens, String(index)], onLeaf, depth + 1);
      });
      return;
    }
    for (const [key, child] of Object.entries(node as Record<string, unknown>)) {
      walkStrings(child, [...baseTokens, key], onLeaf, depth + 1);
    }
  };

  if (item.kind === "event") {
    const kind = typeof value.kind === "string" ? value.kind : "";
    const role = typeof value.role === "string" ? value.role : "";
    const roots = ["text", "request", "output", "input", "name", "items", "model", "payload"];
    for (const root of roots) {
      if (!Object.prototype.hasOwnProperty.call(value, root)) continue;
      walkStrings(value[root], [root], (tokens, text) => {
        const nested = tokens.slice(1);
        const label = fieldLabelForEvent(kind, role, root, nested, pointerFromTokens(tokens));
        push(pointerFromTokens(tokens), text, label.label, label.group);
      });
    }
  } else {
    if (typeof value.title === "string") push("/title", value.title, "Title", "title");
    if (typeof value.cwd === "string") push("/cwd", value.cwd, "Working directory", "other");
    const parts = Array.isArray(value.parts) ? value.parts : [];
    for (let partIndex = 0; partIndex < parts.length; partIndex += 1) {
      const part = asRecord(parts[partIndex]);
      if (!part) continue;
      const partKind = typeof part.kind === "string" ? part.kind : "";
      const role = typeof part.role === "string" ? part.role : "";
      const fieldsToVisit = partKind === "message"
        ? ["content", "label", "title"]
        : ["input", "output", "title", "label"];
      for (const field of fieldsToVisit) {
        if (!Object.prototype.hasOwnProperty.call(part, field)) continue;
        const rootTokens = ["parts", String(partIndex), field];
        walkStrings(part[field], rootTokens, (tokens, text) => {
          const nested = tokens.slice(rootTokens.length);
          const label = fieldLabelForRecordPart(partKind, role, partIndex, field, nested);
          push(pointerFromTokens(tokens), text, label.label, label.group);
        });
      }
    }
  }
  return fields;
}

export function visualFieldAtPath(item: StudioItem, path: string): StudioVisualField | null {
  return visualFields(item).find((field) => field.path === path) ?? null;
}

export function fieldTextAtPath(item: StudioItem, path: string): string | null {
  if (!visualFields(item).some((field) => field.path === path)) return null;
  const value = resolveJsonPointer(item.value, path);
  return typeof value === "string" ? value : null;
}

export function replaceFieldEdit(position: number, path: string, text: string): StudioEdit {
  return { action: "replace", index: position, path, value: text };
}

export function maskFieldEdits(position: number, paths: readonly string[]): StudioEdit[] {
  const unique: string[] = [];
  const seen = new Set<string>();
  for (const path of paths) {
    if (!path.startsWith("/") || path === "" || seen.has(path)) continue;
    seen.add(path);
    unique.push(path);
  }
  return unique.map((path) => ({ action: "mask", index: position, path }));
}

export function defaultEditableField(fields: readonly StudioVisualField[]): StudioVisualField | null {
  return fields.find((field) => field.group === "message") ?? fields[0] ?? null;
}

// ---------------------------------------------------------------------------
// Internal clipboard and paste planning
// ---------------------------------------------------------------------------

export type StudioItemProvenance = {
  source: string;
  revision: string;
  index: number;
  kind: string;
  recordRef: string | null;
};

export type StudioClipboardEntry = {
  key: string;
  provenance: StudioItemProvenance;
  /** Revision used to resolve `position` with the existing show/edit ops. */
  revision: string;
  /** 1-based display position in `revision` at copy time. */
  position: number;
  revisionItemCount: number;
  title: string;
};

export function collectClipboardEntries(
  revision: string,
  items: readonly StudioItem[],
  positions: readonly number[],
): StudioClipboardEntry[] {
  return normalizeSelection(positions, items.length).map((position) => {
    const item = items[position - 1];
    return {
      key: `${revision}:${position}`,
      provenance: {
        source: item.source,
        revision: item.revision,
        index: item.index,
        kind: item.kind,
        recordRef: itemRecordRef(item),
      },
      revision,
      position,
      revisionItemCount: items.length,
      title: itemDisplayTitle(item),
    };
  });
}

export type StudioPasteRef =
  | { kind: "literal"; revision: string }
  | { kind: "step"; key: string };

export type StudioPasteStep =
  | { kind: "edit"; key: string; revision: StudioPasteRef; indices: number[] }
  | { kind: "compose"; revisions: StudioPasteRef[] };

export type StudioPastePlan = {
  steps: StudioPasteStep[];
  insertedCount: number;
  at: number;
  targetRevision: string;
};

export type StudioPastePlanResult =
  | { ok: true; plan: StudioPastePlan }
  | { ok: false; error: string };

/**
 * Plan a clipboard paste using only the existing local Studio ops: `edit keep`
 * derives selected runs from their source revisions, then `compose` joins the
 * before slice, pasted runs and after slice in order. No destructive source
 * edit is ever planned.
 */
export function planPaste(input: {
  targetRevision: string;
  targetCount: number;
  at: number;
  entries: readonly StudioClipboardEntry[];
}): StudioPastePlanResult {
  const { targetRevision, targetCount, at, entries } = input;
  if (!targetRevision) return { ok: false, error: "The target draft has no revision." };
  if (!Number.isSafeInteger(targetCount) || targetCount < 0) {
    return { ok: false, error: "The target draft item count is invalid." };
  }
  if (entries.length === 0) {
    return { ok: false, error: "Clipboard is empty. Copy items from a session pane first." };
  }
  if (!Number.isSafeInteger(at) || at < 1 || at > targetCount + 1) {
    return {
      ok: false,
      error: `Insertion position must be a whole number between 1 and ${targetCount + 1}.`,
    };
  }
  for (const entry of entries) {
    if (
      !entry.revision
      || !isSafePosition(entry.position, entry.revisionItemCount)
      || entry.revisionItemCount < 1
    ) {
      return { ok: false, error: `Clipboard reference "${entry.title || entry.key}" is not valid.` };
    }
  }

  const steps: StudioPasteStep[] = [];
  const clipRefs: StudioPasteRef[] = [];

  type Run = { revision: string; revisionItemCount: number; positions: number[] };
  const runs: Run[] = [];
  for (const entry of entries) {
    const last = runs[runs.length - 1];
    if (
      last
      && last.revision === entry.revision
      && last.revisionItemCount === entry.revisionItemCount
      && entry.position > last.positions[last.positions.length - 1]
    ) {
      last.positions.push(entry.position);
    } else {
      runs.push({
        revision: entry.revision,
        revisionItemCount: entry.revisionItemCount,
        positions: [entry.position],
      });
    }
  }

  runs.forEach((run, index) => {
    const literal: StudioPasteRef = { kind: "literal", revision: run.revision };
    const coversWholeRevision =
      run.positions.length === run.revisionItemCount
      && run.positions[0] === 1
      && run.positions[run.positions.length - 1] === run.revisionItemCount;
    if (coversWholeRevision) {
      clipRefs.push(literal);
      return;
    }
    const key = `clip-${index + 1}`;
    steps.push({ kind: "edit", key, revision: literal, indices: [...run.positions] });
    clipRefs.push({ kind: "step", key });
  });

  const targetLiteral: StudioPasteRef = { kind: "literal", revision: targetRevision };
  const parts: StudioPasteRef[] = [];
  if (targetCount === 0) {
    parts.push(...clipRefs);
  } else if (at <= 1) {
    parts.push(...clipRefs, targetLiteral);
  } else if (at >= targetCount + 1) {
    parts.push(targetLiteral, ...clipRefs);
  } else {
    const beforeIndex = at - 1;
    const beforeIndices = Array.from({ length: beforeIndex }, (_, offset) => offset + 1);
    const afterIndices = Array.from(
      { length: targetCount - beforeIndex },
      (_, offset) => at + offset,
    );
    steps.push({
      kind: "edit",
      key: "before",
      revision: targetLiteral,
      indices: beforeIndices,
    });
    steps.push({
      kind: "edit",
      key: "after",
      revision: targetLiteral,
      indices: afterIndices,
    });
    parts.push(
      { kind: "step", key: "before" },
      ...clipRefs,
      { kind: "step", key: "after" },
    );
  }

  if (parts.length > MAX_COMPOSE_REVISIONS) {
    return {
      ok: false,
      error: `Pasting would compose ${parts.length} revisions; the Studio limit is ${MAX_COMPOSE_REVISIONS}. Copy fewer selections at once.`,
    };
  }
  const oversized = steps.find(
    (step) => step.kind === "edit" && step.indices.length > MAX_PASTE_INDICES,
  );
  if (oversized && oversized.kind === "edit") {
    return {
      ok: false,
      error: `Pasting would need ${oversized.indices.length} indices in one edit; the Studio limit is ${MAX_PASTE_INDICES}. Copy or insert a smaller selection.`,
    };
  }
  steps.push({ kind: "compose", revisions: parts });
  return {
    ok: true,
    plan: { steps, insertedCount: entries.length, at, targetRevision },
  };
}

export type StudioRequestFn = (payload: StudioRequestPayload) => Promise<StudioItems>;

function expectItemsPayload(result: unknown, operation: string): StudioItems {
  const record = asRecord(result);
  if (
    !record
    || typeof record.revision !== "string"
    || !record.revision
    || !Array.isArray(record.items)
  ) {
    throw new Error(`The daemon returned an unexpected ${operation} payload while pasting.`);
  }
  return { revision: record.revision, items: record.items as StudioItem[] };
}

/**
 * Execute a paste plan sequentially through the allowlisted Studio request
 * function. Only `edit keep` and `compose` requests are issued. The final
 * composed revision is returned; any failure throws before the caller touches
 * the draft, leaving the view head and draft intact.
 */
export async function executePastePlan(
  request: StudioRequestFn,
  plan: StudioPastePlan,
): Promise<StudioItems> {
  if (plan.steps.length === 0 || plan.steps[plan.steps.length - 1].kind !== "compose") {
    throw new Error("Paste plan is malformed: it must end with a compose step.");
  }
  const resolved = new Map<string, string>();
  const resolveRef = (ref: StudioPasteRef): string => {
    if (ref.kind === "literal") return ref.revision;
    const revision = resolved.get(ref.key);
    if (!revision) throw new Error(`Paste plan step "${ref.key}" was used before it resolved.`);
    return revision;
  };
  let composed: StudioItems | null = null;
  for (const step of plan.steps) {
    if (step.kind === "edit") {
      const revision = resolveRef(step.revision);
      const result = expectItemsPayload(
        await request({
          op: "edit",
          revision,
          edits: [{ action: "keep", indices: [...step.indices] }],
        }),
        "edit",
      );
      resolved.set(step.key, result.revision);
      continue;
    }
    const revisions = step.revisions.map(resolveRef);
    composed = expectItemsPayload(await request({ op: "compose", revisions }), "compose");
  }
  if (!composed) throw new Error("Paste plan produced no composed revision.");
  return composed;
}

/** 1-based display positions inserted by a paste plan. */
export function pastedPositions(plan: Pick<StudioPastePlan, "at" | "insertedCount">): number[] {
  return Array.from({ length: plan.insertedCount }, (_, offset) => plan.at + offset);
}

// ---------------------------------------------------------------------------
// Folded reading
// ---------------------------------------------------------------------------

export type StudioReadingEntry = {
  position: number;
  item: StudioItem;
  title: string;
  body: string;
  meta: string;
  roleLabel: string;
  folded: boolean;
  marks: StudioMark[];
  pair: ToolPairInfo;
};

export function foldedPositions(marks: readonly Pick<StudioMark, "index" | "kind">[]): number[] {
  return normalizeSelection(
    marks.filter((mark) => mark.kind === "fold").map((mark) => mark.index),
    Number.MAX_SAFE_INTEGER,
  );
}

export function isFoldedPosition(
  position: number,
  marks: readonly Pick<StudioMark, "index" | "kind">[],
  locallyExpanded?: ReadonlySet<number> | readonly number[],
): boolean {
  if (!marks.some((mark) => mark.kind === "fold" && mark.index === position)) return false;
  if (!locallyExpanded) return true;
  if ("includes" in locallyExpanded) return !locallyExpanded.includes(position);
  return !locallyExpanded.has(position);
}

function readingRoleLabel(item: StudioItem): string {
  const value = asRecord(item.value);
  if (item.kind === "event") {
    const kind = typeof value?.kind === "string" ? value.kind : "";
    if (kind === "message") {
      const role = typeof value?.role === "string" && value.role ? value.role : "message";
      const nicely = role.charAt(0).toUpperCase() + role.slice(1);
      return `${nicely} message`;
    }
    if (kind === "tool_call") return "Tool call";
    if (kind === "tool_update") return "Tool result";
    if (kind === "plan") return "Plan";
    if (kind === "permission") return "Permission";
    if (kind === "usage") return "Usage";
    if (kind === "attachment") return "Attachment";
    if (kind === "unknown") {
      const eventKind = typeof value?.event_kind === "string" && value.event_kind
        ? value.event_kind
        : "event";
      return `Event · ${eventKind}`;
    }
    return kind ? `Event · ${kind}` : "Event";
  }
  return "Record";
}

export function buildReadingEntries(
  items: readonly StudioItem[],
  marks: readonly StudioMark[],
): StudioReadingEntry[] {
  const pairs = buildToolPairMap(items);
  return items.map((item, index) => {
    const position = index + 1;
    const itemMarks = marks.filter((mark) => mark.index === position);
    return {
      position,
      item,
      title: itemDisplayTitle(item),
      body: studioItemBody(item),
      meta: `${item.kind} · ${item.source || "—"} · ${studioItemAt(item)}`,
      roleLabel: readingRoleLabel(item),
      folded: itemMarks.some((mark) => mark.kind === "fold"),
      marks: itemMarks,
      pair: pairs.get(position) ?? { role: null, pairingId: null, pairedPositions: [], hint: null },
    };
  });
}

// ---------------------------------------------------------------------------
// Readable version diff
// ---------------------------------------------------------------------------

export type StudioDiffSide = {
  position: number;
  title: string;
  kind: string;
  sourceRef: string;
  preview: string;
};

export type StudioFieldDiff = {
  path: string;
  label: string;
  before: string;
  after: string;
};

export type StudioDiffExplanation = {
  index: number;
  kind: "added" | "removed" | "modified" | "moved";
  before: StudioDiffSide | null;
  after: StudioDiffSide | null;
  fields: StudioFieldDiff[];
  summary: string;
};

type DiffItem = {
  side: StudioDiffSide;
  item: StudioItem;
  contentKey: string;
};

function stableStringify(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value) ?? "null";
  if (Array.isArray(value)) return `[${value.map(stableStringify).join(",")}]`;
  const record = value as Record<string, unknown>;
  return `{${Object.keys(record)
    .sort()
    .map((key) => `${JSON.stringify(key)}:${stableStringify(record[key])}`)
    .join(",")}}`;
}

function clipText(text: string, limit = MAX_DIFF_TEXT): string {
  const normalized = text.replace(/\s+/g, " ").trim();
  return normalized.length > limit ? `${normalized.slice(0, limit)}…` : normalized;
}

function diffSideFromRaw(raw: unknown, position: number): DiffItem | null {
  if (raw === null || raw === undefined) return null;
  const record = asRecord(raw);
  if (!record) return null;
  const source = typeof record.source === "string" ? record.source : "";
  const revision = typeof record.revision === "string" ? record.revision : "";
  const index = typeof record.index === "number" ? record.index : 0;
  const kind = typeof record.kind === "string" ? record.kind : "item";
  const recordRef = typeof record.record_ref === "string" ? record.record_ref : null;
  const value = record.value;
  const item: StudioItem = {
    source,
    revision,
    index,
    kind: kind === "record" ? "record" : "event",
    value,
  };
  const preview = clipText(studioItemBody(item) || studioItemTitle(item), 180);
  const refParts = [
    source || "—",
    revision ? revisionLabel(revision) : "—",
    index ? `#${index}` : null,
    recordRef,
  ].filter((part): part is string => Boolean(part));
  return {
    side: {
      position,
      title: itemDisplayTitle(item),
      kind,
      sourceRef: refParts.join(" · "),
      preview,
    },
    item,
    contentKey: stableStringify({
      source,
      revision,
      index,
      kind,
      record_ref: recordRef,
      value,
    }),
  };
}

type RawFieldDiff = { path: string; before: unknown; after: unknown };

function collectValueDiffs(
  before: unknown,
  after: unknown,
  tokens: string[],
  out: RawFieldDiff[],
  depth: number,
): void {
  if (out.length >= MAX_DIFF_FIELDS) return;
  if (stableStringify(before) === stableStringify(after)) return;
  const beforeIsContainer = before !== null && typeof before === "object";
  const afterIsContainer = after !== null && typeof after === "object";
  if ((!beforeIsContainer && !afterIsContainer) || depth >= MAX_DIFF_DEPTH) {
    out.push({ path: pointerFromTokens(tokens), before, after });
    return;
  }
  const beforeArray = Array.isArray(before);
  const afterArray = Array.isArray(after);
  if (beforeArray && afterArray) {
    const length = Math.max(before.length, after.length);
    for (let index = 0; index < length && out.length < MAX_DIFF_FIELDS; index += 1) {
      if (index >= before.length) {
        out.push({
          path: pointerFromTokens([...tokens, String(index)]),
          before: MISSING,
          after: after[index],
        });
      } else if (index >= after.length) {
        out.push({
          path: pointerFromTokens([...tokens, String(index)]),
          before: before[index],
          after: MISSING,
        });
      } else {
        collectValueDiffs(before[index], after[index], [...tokens, String(index)], out, depth + 1);
      }
    }
    return;
  }
  const beforeRecord = asRecord(before) ?? {};
  const afterRecord = asRecord(after) ?? {};
  const keys = [...new Set([...Object.keys(beforeRecord), ...Object.keys(afterRecord)])].sort();
  for (const key of keys) {
    if (out.length >= MAX_DIFF_FIELDS) break;
    const inBefore = Object.prototype.hasOwnProperty.call(beforeRecord, key);
    const inAfter = Object.prototype.hasOwnProperty.call(afterRecord, key);
    if (!inBefore) {
      out.push({ path: pointerFromTokens([...tokens, key]), before: MISSING, after: afterRecord[key] });
    } else if (!inAfter) {
      out.push({ path: pointerFromTokens([...tokens, key]), before: beforeRecord[key], after: MISSING });
    } else {
      collectValueDiffs(beforeRecord[key], afterRecord[key], [...tokens, key], out, depth + 1);
    }
  }
}

function formatDiffValue(value: unknown): string {
  if (value === MISSING) return "—";
  if (typeof value === "string") {
    const protection = classifyFieldValue(value);
    if (protection !== "plain") return protection;
    return `"${clipText(value, 100)}"`;
  }
  if (value === null || value === undefined) return "null";
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return clipText(JSON.stringify(value) ?? String(value), 100);
}

function fieldLabelLookup(item: StudioItem | null): Map<string, string> {
  const map = new Map<string, string>();
  if (!item) return map;
  for (const field of visualFields(item)) map.set(field.path, field.label);
  return map;
}

function pointerFieldLabel(path: string, lookup: Map<string, string>): string {
  const known = lookup.get(path);
  if (known) return known;
  return humanizePointer(path);
}

export function explainDiffChanges(changes: readonly StudioDiffChange[]): StudioDiffExplanation[] {
  const entries = changes.map((change) => {
    const before = diffSideFromRaw(change.before, change.index);
    const after = diffSideFromRaw(change.after, change.index);
    return { index: change.index, before, after };
  });

  const beforePositions = new Map<string, number>();
  for (const entry of entries) {
    if (entry.before) {
      const positions = beforePositions.get(entry.before.contentKey);
      if (positions === undefined || entry.index < positions) {
        beforePositions.set(entry.before.contentKey, entry.index);
      }
    }
  }

  return entries.map(({ index, before, after }) => {
    if (!before && !after) {
      return {
        index,
        kind: "modified" as const,
        before: null,
        after: null,
        fields: [],
        summary: `Item #${index} changed, but both sides are empty.`,
      };
    }
    if (!before && after) {
      return {
        index,
        kind: "added" as const,
        before: null,
        after: after.side,
        fields: [],
        summary: `Added "${after.side.title}" at #${index}.`,
      };
    }
    if (before && !after) {
      return {
        index,
        kind: "removed" as const,
        before: before.side,
        after: null,
        fields: [],
        summary: `Removed "${before.side.title}" from #${index}.`,
      };
    }
    if (!before || !after) {
      return {
        index,
        kind: "modified" as const,
        before: before?.side ?? null,
        after: after?.side ?? null,
        fields: [],
        summary: `Item #${index} changed.`,
      };
    }

    const movedFrom = beforePositions.get(after.contentKey);
    if (movedFrom !== undefined && movedFrom !== index) {
      return {
        index,
        kind: "moved" as const,
        before: before.side,
        after: after.side,
        fields: [],
        summary: `"${after.side.title}" moved from #${movedFrom} to #${index}.`,
      };
    }

    const rawDiffs: RawFieldDiff[] = [];
    collectValueDiffs(before.item.value, after.item.value, [], rawDiffs, 0);
    const labels = fieldLabelLookup(after.item);
    for (const [path, label] of fieldLabelLookup(before.item)) {
      if (!labels.has(path)) labels.set(path, label);
    }
    const fields: StudioFieldDiff[] = rawDiffs.map((diff) => ({
      path: diff.path,
      label: pointerFieldLabel(diff.path, labels),
      before: formatDiffValue(diff.before),
      after: formatDiffValue(diff.after),
    }));
    let summary: string;
    if (fields.length === 1) {
      const field = fields[0];
      const protectedValue = field.after === "masked"
        || field.after === "hidden"
        || field.after === "encrypted";
      summary = protectedValue
        ? `Item #${index} "${after.side.title}": ${field.label} was ${field.after}.`
        : `Item #${index} "${after.side.title}": ${field.label} changed from ${field.before} to ${field.after}.`;
    } else if (fields.length > 1) {
      summary = `Item #${index} "${after.side.title}": ${fields.length} fields changed.`;
    } else if (before.contentKey === after.contentKey) {
      summary = `Item #${index} changed position.`;
    } else {
      summary = `Item #${index} "${after.side.title}" replaced "${before.side.title}".`;
    }
    return {
      index,
      kind: "modified" as const,
      before: before.side,
      after: after.side,
      fields,
      summary,
    };
  });
}

// ---------------------------------------------------------------------------
// Visual field action plug-in (sensitive-field integration point)
// ---------------------------------------------------------------------------

/**
 * A pluggable action over visually selected string fields. This stage only
 * defines the shape and selection contract; encryption/secure endpoints are
 * wired by the later integration task. Actions are rendered only when passed
 * in, so the workbench never shows a dead placeholder button.
 */
export type StudioFieldTarget = {
  position: number;
  path: string;
};

export type StudioFieldActionContext = {
  revision: string;
  position: number;
  item: StudioItem;
  fields: StudioFieldTarget[];
  fieldsByName: StudioVisualField[];
  /** Transient secret for keyed actions; never persisted or logged. */
  key?: string;
};

export type StudioFieldActionConfirmation = {
  title: string;
  description: string;
  confirmLabel: string;
  /** Ask for a 64-character hex key in a transient password field. */
  requiresKey?: boolean;
};

export type StudioFieldAction = {
  id: string;
  label: string;
  description?: string;
  /** When present, the workbench asks for explicit confirmation first. */
  confirmation?: StudioFieldActionConfirmation;
  supports?: (field: StudioVisualField, item: StudioItem) => boolean;
  run: (context: StudioFieldActionContext) => Promise<StudioItems>;
};

export function fieldActionTargets(
  fields: readonly StudioVisualField[],
  position: number,
): StudioFieldTarget[] {
  return fields.map((field) => ({ position, path: field.path }));
}

export function fieldActionSupportsSelection(
  action: StudioFieldAction,
  item: StudioItem,
  fields: readonly StudioVisualField[],
): boolean {
  if (fields.length === 0) return false;
  if (!action.supports) return true;
  return fields.every((field) => action.supports?.(field, item));
}
