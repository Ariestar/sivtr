import { NextResponse } from "next/server";
import { getSessions } from "@/lib/sivtr";

export async function GET(request: Request) {
  try {
    const url = new URL(request.url);
    const offset = Number.parseInt(url.searchParams.get("offset") ?? "0", 10) || 0;
    const limit = Number.parseInt(url.searchParams.get("limit") ?? "0", 10) || 0;
    return NextResponse.json({ sessions: await getSessions(offset, limit) });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
