import { signal } from "nsh";

/** Ephemeral Turn selection shared across Thread pages and navigation. */
export type SelectedTurn = {
  key: string;
  threadId: string;
  threadTitle: string;
  versionId: string;
  turnId: string;
  number?: number;
  preview: string;
};

export const selectedTurns = signal<SelectedTurn[]>([]);

/** Explicit reference-handoff intent from Terminal history into one destination Thread. */
export type ReferenceHandoff = {
  threadId: string;
  keys: string[];
};

export const referenceHandoff = signal<ReferenceHandoff | null>(null);

export function clearReferenceHandoff(): void {
  referenceHandoff.set(null);
}

/** Mark the current selection as pinned references handed to `threadId`. */
export function handoffSelectionTo(threadId: string): boolean {
  const target = threadId.trim();
  const keys = selectedTurns().map((item) => item.key);
  if (!target || keys.length === 0) return false;
  referenceHandoff.set({ threadId: target, keys });
  return true;
}

/** True when `items` are the exact selection handed off as references to `threadId`. */
export function isReferenceHandoff(
  threadId: string,
  items: SelectedTurn[] = selectedTurns(),
): boolean {
  const handoff = referenceHandoff();
  if (!handoff || !threadId || handoff.threadId !== threadId) return false;
  if (handoff.keys.length !== items.length) return false;
  const keys = new Set(items.map((item) => item.key));
  return handoff.keys.every((key) => keys.has(key));
}

export function selectionKey(
  threadId: string,
  versionId: string,
  turnId: string,
): string {
  return `${threadId}@${versionId}:${turnId}`;
}

export function isTurnSelected(key: string): boolean {
  return selectedTurns().some((item) => item.key === key);
}

export function selectTurn(item: SelectedTurn): void {
  let changed = false;
  selectedTurns.update((current) => {
    const index = current.findIndex((candidate) => candidate.key === item.key);
    if (index === -1) {
      changed = true;
      return [...current, item];
    }
    if (current[index] === item) return current;
    changed = true;
    const next = [...current];
    next[index] = item;
    return next;
  });
  if (changed) clearReferenceHandoff();
}

export function deselectTurn(key: string): void {
  let changed = false;
  selectedTurns.update((current) => {
    const next = current.filter((item) => item.key !== key);
    if (next.length === current.length) return current;
    changed = true;
    return next;
  });
  if (changed) clearReferenceHandoff();
}

export function toggleTurnSelection(item: SelectedTurn): void {
  if (isTurnSelected(item.key)) {
    deselectTurn(item.key);
  } else {
    selectTurn(item);
  }
}

export function selectTurns(items: SelectedTurn[]): void {
  if (items.length === 0) return;
  let changed = false;
  selectedTurns.update((current) => {
    const next = [...current];
    const seen = new Set(current.map((item) => item.key));
    for (const item of items) {
      if (seen.has(item.key)) continue;
      seen.add(item.key);
      changed = true;
      next.push(item);
    }
    return changed ? next : current;
  });
  if (changed) clearReferenceHandoff();
}

export function deselectTurns(keys: Iterable<string>): void {
  const remove = new Set(keys);
  if (remove.size === 0) return;
  let changed = false;
  selectedTurns.update((current) => {
    const next = current.filter((item) => !remove.has(item.key));
    if (next.length === current.length) return current;
    changed = true;
    return next;
  });
  if (changed) clearReferenceHandoff();
}

export function clearSelection(): void {
  selectedTurns.set([]);
  clearReferenceHandoff();
}

export function selectionSources(): {
  thread: string;
  version?: string;
  turns: string[];
}[] {
  const groups = new Map<string, { thread: string; version?: string; turns: string[] }>();
  for (const item of selectedTurns()) {
    const groupKey = `${item.threadId}:${item.versionId}`;
    let group = groups.get(groupKey);
    if (!group) {
      group = {
        thread: item.threadId,
        ...(item.versionId ? { version: item.versionId } : {}),
        turns: [],
      };
      groups.set(groupKey, group);
    }
    if (!group.turns.includes(item.turnId)) group.turns.push(item.turnId);
  }
  return [...groups.values()];
}
