import { signal } from "nsh";

export type SpaceView = "threads" | "replica" | "workspace-settings";
export type ThreadTab = "workline" | "history";

export type AppRoute =
  | {
      name: "space";
      spaceId: string;
      view?: SpaceView;
      threadId?: string;
      tab?: ThreadTab;
    }
  | { name: "settings" };

export type NavKey = "threads" | "replica" | "policy" | "settings";

export const DEFAULT_SPACE_ID = "personal";
export const DEFAULT_ROUTE: AppRoute = { name: "space", spaceId: DEFAULT_SPACE_ID };

export const route = signal<AppRoute>(DEFAULT_ROUTE);

const history: AppRoute[] = [];

function routeKey(value: AppRoute): string {
  switch (value.name) {
    case "space":
      return `space:${value.spaceId}:${value.view ?? "threads"}:${value.threadId ?? ""}:${value.tab ?? "workline"}`;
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
      switch (current.view) {
        case "replica":
          return "Replica";
        case "workspace-settings":
          return "Policy & keys";
        default:
          return "Threads";
      }
    case "settings":
      return "Settings";
  }
}

export function activeNav(current: AppRoute): NavKey {
  if (current.name === "settings") return "settings";
  switch (current.view) {
    case "replica":
      return "replica";
    case "workspace-settings":
      return "policy";
    default:
      return "threads";
  }
}

export function isNavActive(current: AppRoute, key: NavKey): boolean {
  return activeNav(current) === key;
}

export function navTarget(key: NavKey): AppRoute {
  const spaceId = currentSpaceId();
  switch (key) {
    case "threads":
      return { name: "space", spaceId, view: "threads" };
    case "replica":
      return { name: "space", spaceId, view: "replica" };
    case "policy":
      return { name: "space", spaceId, view: "workspace-settings" };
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
