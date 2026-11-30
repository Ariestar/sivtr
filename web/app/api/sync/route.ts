import { NextResponse } from "next/server";
import { invalidateCloudStatus, syncNow } from "@/lib/sivtr";

export async function POST() {
  invalidateCloudStatus();
  try {
    return NextResponse.json(await syncNow());
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  } finally {
    invalidateCloudStatus();
  }
}
