import { NextResponse } from "next/server";
import { syncNow } from "@/lib/sivtr";

export async function POST() {
  try {
    return NextResponse.json(await syncNow());
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
