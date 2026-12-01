import { NextResponse } from "next/server";
import { getSessionRecordPage } from "@/lib/sivtr";

const MAX_PAGE = 20;

export async function GET(request: Request) {
  const params = new URL(request.url).searchParams;
  const id = params.get("id");
  const rawOffset = params.get("offset");
  const offset = rawOffset === null ? 0 : Number(rawOffset);
  if (!Number.isSafeInteger(offset) || offset < 0) {
    return NextResponse.json({ error: "offset must be a non-negative safe integer" }, { status: 400 });
  }
  const rawLimit = params.get("limit");
  const limit = rawLimit === null ? 20 : Number(rawLimit);
  if (!Number.isSafeInteger(limit) || limit < 1) {
    return NextResponse.json({ error: "limit must be a positive safe integer" }, { status: 400 });
  }
  if (!id) return NextResponse.json({ error: "A session id is required" }, { status: 400 });
  const separator = id.indexOf("/");
  if (separator <= 0) {
    return NextResponse.json({ error: "A session id must have the form provider/sessionId" }, { status: 400 });
  }
  const page = await getSessionRecordPage(id.slice(0, separator), id.slice(separator + 1), offset, Math.min(MAX_PAGE, limit));
  if (!page) return NextResponse.json({ error: "Session not found" }, { status: 404 });
  return NextResponse.json(page);
}
