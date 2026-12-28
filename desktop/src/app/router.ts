import { signal } from "nsh";

export type ThreadTab = "workline" | "history";

export type AppRoute =
  | { name: "home" }
  | { name: "inbox" }
  | { name: "tasks" }
  | { name: "terminal" }
  | { name: "threads"; threadId?: string; tab?: ThreadTab; archived?: boolean }
  | { name: "replica" }
  | { name: "settings" };

export type NavKey = "inbox" | "tasks" | "terminal" | "home" | "threads" | "archive" | "replica" | "settings";

export const DEFAULT_ROUTE: AppRoute = { name: "home" };

export const route = signal<AppRoute>(DEFAULT_ROUTE);

const history: AppRoute[] = [];

function routeKey(value: AppRoute): string {
  if (value.name === "threads") {
    return `threads:${value.archived ? "archive" : "all"}:${value.threadId ?? ""}:${value.tab ?? "workline"}`;
  }
  return value.name;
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
    case "home":
      return "Now";
    case "terminal": return "Terminal history";
    case "inbox": return "Inbox";
    case "tasks": return "Tasks";
    case "threads":
      return current.archived ? "Archive" : "All Threads";
    case "replica":
      return "Replica";
    case "settings":
      return "Settings";
  }
}

export function activeNav(current: AppRoute): NavKey {
  if (current.name === "threads") return current.archived ? "archive" : "threads";
  return current.name;
}

export function isNavActive(current: AppRoute, key: NavKey): boolean {
  return activeNav(current) === key;
}

export function navTarget(key: NavKey): AppRoute {
  switch (key) {
    case "home":
      return { name: "home" };
    case "inbox": return { name: "inbox" };
    case "tasks": return { name: "tasks" };
    case "terminal": return { name: "terminal" };
    case "threads":
      return { name: "threads" };
    case "archive":
      return { name: "threads", archived: true };
    case "replica":
      return { name: "replica" };
    case "settings":
      return { name: "settings" };
  }
}

export function currentThreadId(): string | undefined {
  const current = route();
  return current.name === "threads" ? current.threadId : undefined;
}
