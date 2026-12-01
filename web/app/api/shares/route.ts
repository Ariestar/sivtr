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
  if (!scope || !/^(all|session:.+|provider:.+)$/.test(scope) || !recipient) {
    return NextResponse.json({ error: "A valid scope and recipient are required" }, { status: 400 });
  }
  try {
    return NextResponse.json(await createCapability(scope, recipient));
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
