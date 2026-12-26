import { jsonResponse } from "./http";

export type JsonObject = Record<string, unknown>;

export class RequestBodyTooLargeError extends Error {
  constructor(readonly limit: number) {
    super(`Request body exceeds the ${limit} byte limit`);
    this.name = "RequestBodyTooLargeError";
  }
}

const UTF8 = new TextEncoder();

export async function readJsonObject(
  request: Request,
  options: { maxBytes?: number } = {},
): Promise<JsonObject | null> {
  try {
    let text: string;
    if (options.maxBytes !== undefined) {
      const declared = request.headers.get("content-length");
      if (declared !== null && Number(declared) > options.maxBytes) {
        throw new RequestBodyTooLargeError(options.maxBytes);
      }
      text = await request.text();
      if (UTF8.encode(text).byteLength > options.maxBytes) {
        throw new RequestBodyTooLargeError(options.maxBytes);
      }
    } else {
      text = await request.text();
    }
    if (!text.trim()) return null;
    const value: unknown = JSON.parse(text);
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

/**
 * Rejects mutations that are not same-origin JSON, mirroring the former console API
 * routes. The local dispatcher supplies a loopback Host and matching Origin
 * for in-process calls, so these checks stay meaningful.
 */
export function mutationRejection(
  request: Request,
  options: { requireOrigin?: boolean } = {},
): Response | null {
  const mediaType = request.headers.get("content-type")?.split(";")[0].trim().toLowerCase();
  if (mediaType !== "application/json") {
    return jsonResponse({ error: "Expected application/json" }, 415);
  }
  const origin = request.headers.get("origin");
  if (!origin) {
    if (options.requireOrigin) {
      return jsonResponse({ error: "Missing Origin header" }, 403);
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
    return jsonResponse({ error: "Cross-origin request rejected" }, 403);
  }
  return null;
}
