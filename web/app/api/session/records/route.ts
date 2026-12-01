import { NextResponse } from "next/server";
import { getSession, getSessionRecordPage } from "@/lib/sivtr";

const MAX_PAGE = 20;

export async function GET(request: Request) {
  const params = new URL(request.url).searchParams;
  const id = params.get("id");
  const offset = Math.max(0, Number.parseInt(params.get("offset") ?? "0", 10) || 0);
  const limit = Math.min(MAX_PAGE, Math.max(1, Number.parseInt(params.get("limit") ?? "20", 10) || 20));
  if (!id) return NextResponse.json({ error: "A session id is required" }, { status: 400 });
  const session = await getSession(id);
  if (!session) return NextResponse.json({ error: "Session not found" }, { status: 404 });
  const separator = id.indexOf("/");
  const page = await getSessionRecordPage(
    separator >= 0 ? id.slice(0, separator) : session.provider,
    separator >= 0 ? id.slice(separator + 1) : id,
    offset,
    limit,
  );
  return NextResponse.json(page);
}
