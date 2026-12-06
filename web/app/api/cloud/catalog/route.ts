import { NextResponse } from "next/server";
import { getCloudCatalog } from "@/lib/sivtr";

export async function GET(request: Request) {
  const url = new URL(request.url);
  const query = url.searchParams.get("query") ?? undefined;
  const limit = Number(url.searchParams.get("limit") ?? 50);
  try {
    return NextResponse.json({
      sessions: await getCloudCatalog(query, Number.isFinite(limit) ? limit : 50),
    });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
