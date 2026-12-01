import { NextResponse } from "next/server";
import { credentialStatus, deleteCloudCredentials, saveCloudCredentials } from "@/lib/sivtr";

type Body = { profile?: unknown; accessKeyId?: unknown; secretAccessKey?: unknown; sessionToken?: unknown };

function profile(value: unknown) {
  return typeof value === "string" && value.trim() ? value.trim() : "default";
}

export async function GET(request: Request) {
  const name = profile(new URL(request.url).searchParams.get("profile"));
  try {
    return NextResponse.json(await credentialStatus(name));
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  let body: Body;
  try {
    body = await request.json() as Body;
  } catch {
    return NextResponse.json({ error: "Expected JSON" }, { status: 400 });
  }
  if (typeof body.accessKeyId !== "string" || !body.accessKeyId.trim()
    || typeof body.secretAccessKey !== "string" || !body.secretAccessKey.trim()) {
    return NextResponse.json({ error: "accessKeyId and secretAccessKey are required" }, { status: 400 });
  }
  try {
    return NextResponse.json(await saveCloudCredentials(
      profile(body.profile),
      body.accessKeyId.trim(),
      body.secretAccessKey.trim(),
      typeof body.sessionToken === "string" ? body.sessionToken : undefined,
    ));
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function DELETE(request: Request) {
  let body: Body;
  try {
    body = await request.json() as Body;
  } catch {
    return NextResponse.json({ error: "Expected JSON" }, { status: 400 });
  }
  try {
    return NextResponse.json(await deleteCloudCredentials(profile(body.profile)));
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
