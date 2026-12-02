import { NextResponse } from "next/server";
import { daemonRequest } from "@/lib/daemon";

export async function GET() {
  return NextResponse.json(await daemonRequest("WebSystem"));
}
