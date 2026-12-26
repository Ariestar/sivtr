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
  selectedTurns.update((current) => {
    const index = current.findIndex((candidate) => candidate.key === item.key);
    if (index === -1) return [...current, item];
    if (current[index] === item) return current;
    const next = [...current];
    next[index] = item;
    return next;
  });
}

export function deselectTurn(key: string): void {
  selectedTurns.update((current) => {
    const next = current.filter((item) => item.key !== key);
    return next.length === current.length ? current : next;
  });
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
  selectedTurns.update((current) => {
    const next = [...current];
    const seen = new Set(current.map((item) => item.key));
    for (const item of items) {
      if (seen.has(item.key)) continue;
      seen.add(item.key);
      next.push(item);
    }
    return next;
  });
}

export function deselectTurns(keys: Iterable<string>): void {
  const remove = new Set(keys);
  if (remove.size === 0) return;
  selectedTurns.update((current) => {
    const next = current.filter((item) => !remove.has(item.key));
    return next.length === current.length ? current : next;
  });
}

export function clearSelection(): void {
  selectedTurns.set([]);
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
