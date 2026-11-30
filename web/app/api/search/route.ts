import { NextResponse } from "next/server";
import { searchSessions } from "@/lib/sivtr";

export async function GET(request: Request) {
  try {
    const query = new URL(request.url).searchParams.get("q") ?? "";
    return NextResponse.json({ matches: await searchSessions(query) });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
