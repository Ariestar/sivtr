import { NextResponse } from "next/server";
import { getCloudStatus } from "@/lib/sivtr";

export async function GET() {
  try {
    return NextResponse.json({ cloudStatus: await getCloudStatus() });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
