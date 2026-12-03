import { NextResponse } from "next/server";
import { createCapability, getCapabilities, revokeCapability } from "@/lib/sivtr";
import { mutationRejection, readJsonObject, stringField } from "@/lib/api-request";

export async function GET() {
  try {
    return NextResponse.json({ capabilities: await getCapabilities() });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const scope = stringField(body, "scope");
  const recipient = stringField(body, "recipient");
  const expiresIn = stringField(body, "expiresIn");
  if (!scope || !/^(all|session:.+|provider:.+)$/.test(scope) || !recipient) {
    return NextResponse.json({ error: "A valid scope and recipient are required" }, { status: 400 });
  }
  const expiryMs: Record<string, number> = {
    "2h": 2 * 60 * 60 * 1000,
    "1d": 24 * 60 * 60 * 1000,
    "3d": 3 * 24 * 60 * 60 * 1000,
    "7d": 7 * 24 * 60 * 60 * 1000,
    "30d": 30 * 24 * 60 * 60 * 1000,
  };
  if (expiresIn && !expiryMs[expiresIn]) {
    return NextResponse.json({ error: "expiresIn must be one of 2h, 1d, 3d, 7d, 30d" }, { status: 400 });
  }
  const expiresAt = expiresIn ? new Date(Date.now() + expiryMs[expiresIn]).toISOString() : undefined;
  try {
    const created = await createCapability(scope, recipient, expiresAt);
    const base = (process.env.SIVTR_SHARE_BASE_URL ?? new URL(request.url).origin).replace(/\/+$/, "");
    return NextResponse.json({
      ...created,
      url: created.capability_id ? `${base}/s/${created.capability_id}` : null,
    });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function DELETE(request: Request) {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const id = stringField(body, "id");
  if (!id) {
    return NextResponse.json({ error: "A non-empty capability id is required" }, { status: 400 });
  }
  try {
    await revokeCapability(id);
    return NextResponse.json({ revoked: id });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
