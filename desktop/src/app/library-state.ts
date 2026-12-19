import { signal } from "nsh";
import type { SessionFacet, SessionPage, SessionStateFilter } from "../lib/sivtr";
import type { Session } from "../lib/types";
import type { LibrarySort } from "../console/library-model";
import {
  libraryRouteTarget,
  normalizeProviderParam,
  normalizeWorkspaceParam,
} from "../console/library-model";
import { navigate, replaceRoute, route } from "./router";

export type LibraryFacets = {
  workspaces: SessionFacet[];
  providers: SessionFacet[];
};

/**
 * Shared Library workspace state. The sidebar, the master-detail screen, the
 * command layer and the application menu all read the same signals so facets
 * load once and selections stay consistent across routes.
 */
export const libraryStateFilter = signal<SessionStateFilter>("active");
export const libraryDraftQuery = signal("");
export const libraryQuery = signal("");
export const librarySort = signal<LibrarySort>("recent");
export const librarySelectedId = signal<string | null>(null);
export const libraryFacets = signal<LibraryFacets>({ workspaces: [], providers: [] });
export const libraryTotal = signal(0);
export const librarySessions = signal<Session[]>([]);
export const libraryListIds = signal<string[]>([]);
export const librarySearchFocusRequest = signal(0);
export const libraryFocusedRowId = signal<string | null>(null);
export const libraryRestoringId = signal<string | null>(null);

export function publishLibraryPage(page: SessionPage): void {
  libraryFacets.set({ workspaces: page.workspaces, providers: page.providers });
  libraryTotal.set(page.total);
  librarySessions.set(page.sessions);
  libraryListIds.set(page.sessions.map((session) => session.id));
}

export function selectedLibrarySessionId(): string | null {
  const explicit = librarySelectedId();
  const ids = libraryListIds();
  if (explicit && ids.includes(explicit)) return explicit;
  return ids[0] ?? null;
}

export function selectedLibrarySession(): Session | null {
  const id = selectedLibrarySessionId();
  if (!id) return null;
  return librarySessions().find((session) => session.id === id) ?? null;
}

/** The session a command or menu item acts on, following the active route. */
export function activeSessionId(): string | null {
  const current = route();
  if (current.name === "session") return current.id;
  if (current.name === "studio") return current.source || selectedLibrarySessionId();
  if (current.name === "library") return selectedLibrarySessionId();
  return null;
}

export function focusLibrarySearch(): void {
  libraryFocusedRowId.set(null);
  librarySearchFocusRequest.update((value) => value + 1);
}

export function currentLibraryFilters(): { workspace: string; provider: string } {
  const current = route();
  if (current.name === "library") {
    return {
      workspace: normalizeWorkspaceParam(current.workspace),
      provider: normalizeProviderParam(current.provider),
    };
  }
  return { workspace: "all", provider: "all" };
}

/** Change workspace/provider filters, preserving the rest and the Library route. */
export function applyLibraryFilters(next: { workspace?: string; provider?: string }): void {
  const current = currentLibraryFilters();
  const workspace =
    next.workspace !== undefined
      ? normalizeWorkspaceParam(next.workspace)
      : current.workspace;
  const provider =
    next.provider !== undefined
      ? normalizeProviderParam(next.provider)
      : current.provider;
  libraryFocusedRowId.set(null);
  const target = libraryRouteTarget({ workspace, provider });
  if (route().name === "library") replaceRoute(target);
  else navigate(target);
}

/** Switch the state filter and bring the user to the Library. */
export function openLibraryState(state: SessionStateFilter): void {
  libraryStateFilter.set(state);
  libraryFocusedRowId.set(null);
  const current = currentLibraryFilters();
  const target = libraryRouteTarget(current);
  if (route().name === "library") replaceRoute(target);
  else navigate(target);
}
