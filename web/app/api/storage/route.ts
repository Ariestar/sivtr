import { NextResponse } from "next/server";
import { mutationRejection, readJsonObject } from "@/lib/api-request";
import { storageAction, storageStatus } from "@/lib/sivtr";

export async function GET() {
  try {
    return NextResponse.json({ storage: await storageStatus() });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const action = body?.action;
  if (action !== "vacuum" && action !== "prune-cache") {
    return NextResponse.json({ error: "Unsupported storage action" }, { status: 400 });
  }
  try {
    return NextResponse.json({ output: await storageAction(action) });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
