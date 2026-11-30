import { NextResponse } from "next/server";
import { getSessions } from "@/lib/sivtr";

export async function GET() {
  try {
    return NextResponse.json({ sessions: await getSessions() });
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
