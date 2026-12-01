import { NextResponse } from "next/server";
import { getSessionRecordPage } from "@/lib/sivtr";

const MAX_PAGE = 20;

export async function GET(request: Request) {
  const params = new URL(request.url).searchParams;
  const id = params.get("id");
  const offset = Math.max(0, Number.parseInt(params.get("offset") ?? "0", 10) || 0);
  const limit = Math.min(MAX_PAGE, Math.max(1, Number.parseInt(params.get("limit") ?? "20", 10) || 20));
  if (!id) return NextResponse.json({ error: "A session id is required" }, { status: 400 });
  const separator = id.indexOf("/");
  if (separator <= 0 || separator === id.length - 1) {
    return NextResponse.json({ error: "A session id must have the form provider/sessionId" }, { status: 400 });
  }
  const page = await getSessionRecordPage(id.slice(0, separator), id.slice(separator + 1), offset, limit);
  if (!page) return NextResponse.json({ error: "Session not found" }, { status: 404 });
  return NextResponse.json(page);
}
