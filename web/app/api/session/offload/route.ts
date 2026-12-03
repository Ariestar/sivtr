import { NextResponse } from "next/server";
import { mutationRejection, readJsonObject, stringField } from "@/lib/api-request";
import { offloadSession } from "@/lib/sivtr";

export async function POST(request: Request) {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const provider = stringField(body, "provider");
  const sessionId = stringField(body, "sessionId");
  if (!provider || !sessionId) {
    return NextResponse.json({ error: "provider and sessionId are required" }, { status: 400 });
  }
  try {
    return NextResponse.json({ output: await offloadSession(provider, sessionId) });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
