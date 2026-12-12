import { NextResponse } from "next/server";
import { getSessionPage, type SessionQuery } from "@/lib/sivtr";

const SORTS = new Set(["recent", "title", "records", "tokens"]);

export async function GET(request: Request) {
  try {
    const url = new URL(request.url);
    const sort = url.searchParams.get("sort") ?? "recent";
    const query: SessionQuery = {
      query: url.searchParams.get("q") ?? undefined,
      workspace: url.searchParams.get("workspace") ?? undefined,
      provider: url.searchParams.get("provider") ?? undefined,
      sort: SORTS.has(sort) ? (sort as SessionQuery["sort"]) : "recent",
      offset: Math.max(0, Number.parseInt(url.searchParams.get("offset") ?? "0", 10) || 0),
      limit: Math.max(0, Number.parseInt(url.searchParams.get("limit") ?? "0", 10) || 0),
    };
    return NextResponse.json(await getSessionPage(query));
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
