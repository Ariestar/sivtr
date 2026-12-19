import { NextResponse } from "next/server";

export type JsonObject = Record<string, unknown>;

export class RequestBodyTooLargeError extends Error {
  constructor(readonly limit: number) {
    super(`Request body exceeds the ${limit} byte limit`);
  }
}

async function readTextLimited(request: Request, maxBytes: number): Promise<string> {
  const declared = request.headers.get("content-length");
  if (declared !== null && Number(declared) > maxBytes) {
    throw new RequestBodyTooLargeError(maxBytes);
  }
  const body = request.body;
  if (!body) return "";
  const reader = body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!value || value.byteLength === 0) continue;
      total += value.byteLength;
      if (total > maxBytes) {
        await reader.cancel().catch(() => undefined);
        throw new RequestBodyTooLargeError(maxBytes);
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return new TextDecoder().decode(merged);
}

export async function readJsonObject(
  request: Request,
  options: { maxBytes?: number } = {},
): Promise<JsonObject | null> {
  try {
    let value: unknown;
    if (options.maxBytes !== undefined) {
      const text = await readTextLimited(request, options.maxBytes);
      value = JSON.parse(text);
    } else {
      value = await request.json();
    }
    return value !== null && typeof value === "object" && !Array.isArray(value)
      ? value as JsonObject
      : null;
  } catch (error) {
    if (error instanceof RequestBodyTooLargeError) throw error;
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
