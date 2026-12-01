import { NextResponse } from "next/server";
import { profileField, mutationRejection, readJsonObject, stringField } from "@/lib/api-request";
import { credentialStatus, deleteCloudCredentials, saveCloudCredentials } from "@/lib/sivtr";

export async function GET(request: Request) {
  const profile = new URL(request.url).searchParams.get("profile");
  const name = profile === null ? "default" : profile.trim();
  if (!name) return NextResponse.json({ error: "A profile is required" }, { status: 400 });
  try {
    return NextResponse.json(await credentialStatus(name));
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const profile = profileField(body);
  const accessKeyId = stringField(body, "accessKeyId");
  const secretAccessKey = stringField(body, "secretAccessKey");
  const sessionToken = body?.sessionToken;
  if (!profile || !accessKeyId || !secretAccessKey
    || (sessionToken !== undefined && typeof sessionToken !== "string")) {
    return NextResponse.json({ error: "profile, accessKeyId and secretAccessKey are required" }, { status: 400 });
  }
  try {
    return NextResponse.json(await saveCloudCredentials(profile, accessKeyId, secretAccessKey, sessionToken));
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}

export async function DELETE(request: Request) {
  const rejection = mutationRejection(request);
  if (rejection) return rejection;
  const body = await readJsonObject(request);
  const profile = stringField(body, "profile");
  if (!profile) return NextResponse.json({ error: "A profile is required" }, { status: 400 });
  try {
    return NextResponse.json(await deleteCloudCredentials(profile));
  } catch (error) {
    return NextResponse.json({ error: (error as Error).message }, { status: 500 });
  }
}
