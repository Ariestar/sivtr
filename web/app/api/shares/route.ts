import { NextResponse } from "next/server";
import { getCapabilities, revokeCapability } from "@/lib/sivtr";

export async function GET() {
  try {
    return NextResponse.json({ capabilities: await getCapabilities() });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function DELETE(request: Request) {
  try {
    const { id } = await request.json();
    await revokeCapability(id);
    return NextResponse.json({ revoked: id });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
