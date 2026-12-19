import { signal } from "nsh";

export type SpaceView = "threads" | "replica" | "workspace-settings";
export type ThreadTab = "timeline" | "versions" | "studio" | "share";

export type AppRoute =
  | {
      name: "space";
      spaceId: string;
      view?: SpaceView;
      threadId?: string;
      tab?: ThreadTab;
    }
  // Legacy route variants remain in the type only so unused legacy modules
  // still type-check; the Thread shell never navigates to them.
  | { name: "library"; workspace?: string; provider?: string }
  | { name: "session"; id: string }
  | { name: "studio"; source?: string }
  | { name: "shares" }
  | { name: "cloud" }
  | { name: "settings" };

export type NavKey = "spaces" | "settings";

export const DEFAULT_SPACE_ID = "personal";
export const DEFAULT_ROUTE: AppRoute = { name: "space", spaceId: DEFAULT_SPACE_ID };

export const route = signal<AppRoute>(DEFAULT_ROUTE);

const history: AppRoute[] = [];

function routeKey(value: AppRoute): string {
  switch (value.name) {
    case "space":
      return `space:${value.spaceId}:${value.view ?? "threads"}:${value.threadId ?? ""}:${value.tab ?? "timeline"}`;
    case "library":
      return `library:${value.workspace ?? ""}:${value.provider ?? ""}`;
    case "session":
      return `session:${value.id}`;
    case "studio":
      return `studio:${value.source ?? ""}`;
    default:
      return value.name;
  }
}

export function navigate(next: AppRoute): void {
  const current = route();
  if (routeKey(current) === routeKey(next)) return;
  history.push(current);
  if (history.length > 50) history.shift();
  route.set(next);
}

export function replaceRoute(next: AppRoute): void {
  route.set(next);
}

export function goBack(fallback: AppRoute = DEFAULT_ROUTE): void {
  const previous = history.pop();
  route.set(previous ?? fallback);
}

export function canGoBack(): boolean {
  return history.length > 0;
}

export function routeTitle(current: AppRoute): string {
  switch (current.name) {
    case "space":
      return "Spaces";
    case "library":
      return "Library";
    case "session":
      return "Session";
    case "studio":
      return "Studio";
    case "shares":
      return "Shares";
    case "cloud":
      return "Cloud";
    case "settings":
      return "Settings";
  }
}

export function activeNav(current: AppRoute): NavKey {
  if (current.name === "settings") return "settings";
  return "spaces";
}

export function isNavActive(current: AppRoute, key: NavKey): boolean {
  return activeNav(current) === key;
}

export function navTarget(key: NavKey): AppRoute {
  switch (key) {
    case "spaces":
      return DEFAULT_ROUTE;
    case "settings":
      return { name: "settings" };
  }
}

export function currentSpaceId(): string {
  const current = route();
  return current.name === "space" ? current.spaceId : DEFAULT_SPACE_ID;
}

export function currentThreadId(): string | undefined {
  const current = route();
  return current.name === "space" ? current.threadId : undefined;
}
