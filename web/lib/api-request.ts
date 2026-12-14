import { NextResponse } from "next/server";

export type JsonObject = Record<string, unknown>;

export async function readJsonObject(request: Request): Promise<JsonObject | null> {
  try {
    const value: unknown = await request.json();
    return value !== null && typeof value === "object" && !Array.isArray(value)
      ? value as JsonObject
      : null;
  } catch {
    return null;
  }
}

export function stringField(body: JsonObject | null, key: string) {
  const value = body?.[key];
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

export function profileField(body: JsonObject | null, fallback = "default") {
  if (body?.profile === undefined) return fallback;
  return stringField(body, "profile");
}
export function mutationRejection(
  request: Request,
  options: { requireOrigin?: boolean } = {},
) {
  const mediaType = request.headers.get("content-type")?.split(";")[0].trim().toLowerCase();
  if (mediaType !== "application/json") {
    return NextResponse.json({ error: "Expected application/json" }, { status: 415 });
  }
  const origin = request.headers.get("origin");
  // Data-changing page routes set requireOrigin: a browser always sends Origin
  // on a same-origin POST, so a missing header means an untrusted caller.
  if (!origin) {
    if (options.requireOrigin) {
      return NextResponse.json({ error: "Missing Origin header" }, { status: 403 });
    }
    return null;
  }
  let sameOrigin = false;
  try {
    sameOrigin = new URL(origin).host === request.headers.get("host");
  } catch {
    // A malformed Origin cannot be the current page.
  }
  if (!sameOrigin) {
    return NextResponse.json({ error: "Cross-origin request rejected" }, { status: 403 });
  }
  return null;
}
