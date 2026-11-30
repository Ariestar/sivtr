import { NextResponse } from "next/server";
import { invalidateCloudStatus, syncNow } from "@/lib/sivtr";

export async function POST() {
  invalidateCloudStatus();
  try {
    const report = await syncNow();
    invalidateCloudStatus();
    return NextResponse.json(report);
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
