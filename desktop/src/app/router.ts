import { signal } from "nsh";

export type AppRoute =
  | { name: "overview" }
  | { name: "library"; workspace?: string; provider?: string }
  | { name: "session"; id: string }
  | { name: "studio"; source?: string }
  | { name: "shares" }
  | { name: "cloud" }
  | { name: "settings" };

export type NavKey = "overview" | "library" | "studio" | "shares" | "cloud" | "settings";

export const route = signal<AppRoute>({ name: "overview" });

const history: AppRoute[] = [];

function routeKey(value: AppRoute): string {
  switch (value.name) {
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

export function goBack(fallback: AppRoute = { name: "library" }): void {
  const previous = history.pop();
  route.set(previous ?? fallback);
}

export function canGoBack(): boolean {
  return history.length > 0;
}

export function routeTitle(current: AppRoute): string {
  switch (current.name) {
    case "overview":
      return "Overview";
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
  if (current.name === "session") return "library";
  return current.name;
}

export function isNavActive(current: AppRoute, key: NavKey): boolean {
  return activeNav(current) === key;
}

export function navTarget(key: NavKey): AppRoute {
  switch (key) {
    case "overview":
      return { name: "overview" };
    case "library":
      return { name: "library" };
    case "studio":
      return { name: "studio" };
    case "shares":
      return { name: "shares" };
    case "cloud":
      return { name: "cloud" };
    case "settings":
      return { name: "settings" };
  }
}
