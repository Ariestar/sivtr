import { NextResponse } from "next/server";
import { createCapability, createHostedShare, getCapabilities, revokeCapability } from "@/lib/sivtr";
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
  const rawRecipient = body?.recipient;
  if (rawRecipient !== undefined && (typeof rawRecipient !== "string" || !rawRecipient.trim())) {
    return NextResponse.json({ error: "recipient must be a non-empty string" }, { status: 400 });
  }
  const recipient = typeof rawRecipient === "string" ? rawRecipient.trim() : null;
  const rawMode = body?.mode;
  if (rawMode !== undefined && typeof rawMode !== "string") {
    return NextResponse.json({ error: "mode must be device or hosted" }, { status: 400 });
  }
  const mode = rawMode === undefined ? (recipient ? "device" : "hosted") : rawMode.trim();
  const expiresIn = stringField(body, "expiresIn");
  const includeAttachments = body?.includeAttachments !== false;
  if (!scope) {
    return NextResponse.json({ error: "A valid scope is required" }, { status: 400 });
  }
  if (mode === "device" && !recipient) {
    return NextResponse.json({ error: "Device shares require a recipient" }, { status: 400 });
  }
  if (mode !== "device" && mode !== "hosted") {
    return NextResponse.json({ error: "mode must be device or hosted" }, { status: 400 });
  }
  try {
    return NextResponse.json(
      mode === "hosted"
        ? await createHostedShare(scope, expiresIn ?? undefined, includeAttachments)
        : await createCapability(scope, recipient!, expiresIn ?? undefined, includeAttachments),
    );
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
