/** Pure filter, paging and copy helpers for the Library console screen. */
import type { SessionStateFilter } from "../lib/sivtr";
import { durationLabel, workspaceKey, workspaceLabel } from "../lib/utils";

export const SESSION_PAGE_SIZE = 50;
export const WORKSPACE_PAGE_SIZE = 20;

export type LibrarySort = "recent" | "title" | "records" | "tokens";

export const LIBRARY_SORTS: { value: LibrarySort; label: string }[] = [
  { value: "recent", label: "Recent" },
  { value: "title", label: "Title" },
  { value: "records", label: "Records" },
  { value: "tokens", label: "Tokens" },
];

export const LIBRARY_STATES: { value: SessionStateFilter; label: string }[] = [
  { value: "active", label: "Active" },
  { value: "archived", label: "Archived" },
  { value: "trashed", label: "Trashed" },
  { value: "all", label: "All states" },
];

/** Primary Library navigation entries: every one is backed by the API state filter. */
export const LIBRARY_NAV_STATES: { value: SessionStateFilter; label: string }[] = [
  { value: "active", label: "All sessions" },
  { value: "archived", label: "Archived" },
  { value: "trashed", label: "Trashed" },
];

export function stateFromParam(value: string | null | undefined): SessionStateFilter {
  return value === "archived" || value === "trashed" || value === "all" ? value : "active";
}

export function normalizeWorkspaceParam(value: string | null | undefined): string {
  const trimmed = value?.trim();
  if (!trimmed || trimmed === "all") return "all";
  return workspaceKey(trimmed);
}

export function normalizeProviderParam(value: string | null | undefined): string {
  const trimmed = value?.trim();
  return trimmed && trimmed !== "all" ? trimmed : "all";
}

export type LibraryFacet = { key: string; label: string; count: number };

export function workspaceFacets(
  facets: readonly { key: string; sessions: number; records: number }[],
): LibraryFacet[] {
  return facets.map((facet) => ({
    key: facet.key,
    label: workspaceLabel(facet.key),
    count: facet.sessions,
  }));
}

export function providerKeys(
  facets: readonly { key: string; sessions: number; records: number }[],
): string[] {
  return facets.map((facet) => facet.key);
}

export function filterWorkspaceFacets(
  facets: readonly LibraryFacet[],
  needle: string,
): LibraryFacet[] {
  const query = needle.trim().toLowerCase();
  if (!query) return [...facets];
  return facets.filter(
    (facet) =>
      facet.key.toLowerCase().includes(query) || facet.label.toLowerCase().includes(query),
  );
}

export function pageWindow<T>(
  items: readonly T[],
  page: number,
  size: number,
): { items: T[]; page: number; pageCount: number } {
  const pageCount = Math.max(1, Math.ceil(items.length / size));
  const current = Math.min(Math.max(0, Math.floor(page)), pageCount - 1);
  return {
    items: items.slice(current * size, (current + 1) * size),
    page: current,
    pageCount,
  };
}

export function pageCountFor(total: number, size: number): number {
  return Math.max(1, Math.ceil(total / size));
}

export function clampPage(page: number, total: number, size: number): number {
  return Math.min(Math.max(0, page), pageCountFor(total, size) - 1);
}

export type LibraryFilterChipKey = "workspace" | "provider" | "state" | "query";

export type LibraryFilterChip = {
  key: LibraryFilterChipKey;
  label: string;
};

export type LibraryFilterInput = {
  workspace: string;
  workspaceLabel?: string;
  provider: string;
  state: SessionStateFilter;
  query: string;
};

export function activeFilterChips(input: LibraryFilterInput): LibraryFilterChip[] {
  const chips: LibraryFilterChip[] = [];
  if (input.workspace !== "all") {
    chips.push({
      key: "workspace",
      label: input.workspaceLabel || workspaceLabel(input.workspace),
    });
  }
  if (input.provider !== "all") {
    chips.push({ key: "provider", label: input.provider });
  }
  if (input.state !== "active") {
    chips.push({
      key: "state",
      label: LIBRARY_STATES.find((item) => item.value === input.state)?.label ?? input.state,
    });
  }
  const query = input.query.trim();
  if (query) {
    chips.push({ key: "query", label: `“${query}”` });
  }
  return chips;
}

export function emptyLibraryCopy(input: {
  query: string;
  state: SessionStateFilter;
  hasFilters: boolean;
}): { title: string; description: string } {
  return {
    title: input.query.trim()
      ? "No matching sessions"
      : input.state === "active"
        ? "No sessions"
        : `No ${input.state} sessions`,
    description: input.hasFilters
      ? "No sessions match the current filters."
      : "Captured terminal and agent sessions will appear here.",
  };
}

export function sessionRowMobileMeta(session: {
  callNumber: string;
  provider: string;
  records: number;
  duration: string;
}): string {
  const parts = [
    session.callNumber,
    session.provider,
    `${session.records} ${session.records === 1 ? "record" : "records"}`,
  ];
  if (session.duration !== "—") parts.push(durationLabel(session.duration));
  return parts.join(", ");
}

export type LibraryQueryKey = {
  query: string;
  workspace: string;
  provider: string;
  state: SessionStateFilter;
  sort: LibrarySort;
  page: number;
  version: number;
};

export function libraryQueryKey(input: LibraryQueryKey): string {
  return JSON.stringify([
    input.query.trim(),
    input.workspace,
    input.provider,
    input.state,
    input.sort,
    input.page,
    input.version,
  ]);
}

export function libraryQueryFromKey(key: string): LibraryQueryKey {
  const parsed = JSON.parse(key) as unknown;
  if (!Array.isArray(parsed) || parsed.length < 7) {
    throw new Error("Invalid library query key");
  }
  const sortValue = parsed[4];
  const sort: LibrarySort =
    sortValue === "title" || sortValue === "records" || sortValue === "tokens"
      ? sortValue
      : "recent";
  return {
    query: typeof parsed[0] === "string" ? parsed[0] : "",
    workspace: typeof parsed[1] === "string" ? parsed[1] : "all",
    provider: typeof parsed[2] === "string" ? parsed[2] : "all",
    state: stateFromParam(typeof parsed[3] === "string" ? parsed[3] : null),
    sort,
    page: typeof parsed[5] === "number" ? parsed[5] : 0,
    version: typeof parsed[6] === "number" ? parsed[6] : 0,
  };
}

export function libraryOffset(query: LibraryQueryKey): number {
  return Math.max(0, query.page) * SESSION_PAGE_SIZE;
}

/** Merge route params with a local selection, omitting defaults. */
export function libraryRouteTarget(input: {
  workspace: string;
  provider: string;
}): { name: "library"; workspace?: string; provider?: string } {
  const target: { name: "library"; workspace?: string; provider?: string } = { name: "library" };
  if (input.workspace !== "all") target.workspace = input.workspace;
  if (input.provider !== "all") target.provider = input.provider;
  return target;
}
