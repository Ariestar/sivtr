import { NextResponse } from "next/server";
import { storageAction, storageStatus } from "@/lib/sivtr";

export async function GET() {
  try {
    return NextResponse.json({ storage: await storageStatus() });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  let body: unknown;
  try {
    body = await request.json();
  } catch {
    return NextResponse.json({ error: "Expected JSON" }, { status: 400 });
  }
  const action = body && typeof body === "object" ? (body as { action?: unknown }).action : null;
  if (action !== "vacuum" && action !== "prune-cache") {
    return NextResponse.json({ error: "Unsupported storage action" }, { status: 400 });
  }
  try {
    return NextResponse.json({ output: await storageAction(action) });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
