import { jsonResponse } from "./http";
import {
  SESSION_STATE_FILTERS,
  getSessionPage,
  isSessionStateFilter,
  type SessionQuery,
} from "../lib/sivtr";

const SORTS = new Set(["recent", "title", "records", "tokens"]);
const STATES = new Set<string>(SESSION_STATE_FILTERS);

export async function handleSessionsGet(
  request: Request,
  loadPage: typeof getSessionPage = getSessionPage,
): Promise<Response> {
  try {
    const url = new URL(request.url);
    const sort = url.searchParams.get("sort") ?? "recent";
    const stateParam = url.searchParams.get("state");
    if (stateParam && !STATES.has(stateParam)) {
      return jsonResponse(
        { error: `Unsupported session state. Allowed: ${SESSION_STATE_FILTERS.join(", ")}` },
        400,
      );
    }
    const query: SessionQuery = {
      query: url.searchParams.get("q")?.trim() || undefined,
      workspace: url.searchParams.get("workspace") || undefined,
      provider: url.searchParams.get("provider") || undefined,
      state: isSessionStateFilter(stateParam) ? stateParam : undefined,
      sort: SORTS.has(sort) ? (sort as SessionQuery["sort"]) : "recent",
      offset: Math.max(0, Number.parseInt(url.searchParams.get("offset") ?? "0", 10) || 0),
      limit: Math.max(0, Number.parseInt(url.searchParams.get("limit") ?? "0", 10) || 0),
    };
    return jsonResponse(await loadPage(query));
  } catch (error) {
    return jsonResponse({ error: (error as Error).message }, 500);
  }
}

export async function GET(request: Request) {
  return handleSessionsGet(request);
}
