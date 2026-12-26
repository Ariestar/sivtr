/**
 * In-process dispatcher for the validated desktop Thread endpoint.
 */
import { jsonResponse } from "./http";
import { setApiTransport } from "../lib/utils";
import { handleThreadPost } from "./thread-route";

function isRequestLike(value: unknown): value is Request {
  return typeof value === "object"
    && value !== null
    && "url" in value
    && "headers" in value
    && "method" in value;
}

function resolveUrl(input: string | URL | Request): URL {
  if (typeof input === "string") return new URL(input, "http://localhost");
  if (input instanceof URL) return input;
  return new URL(input.url, "http://localhost");
}

async function toRequest(input: string | URL | Request, init?: RequestInit): Promise<Request> {
  const url = resolveUrl(input);
  const headers = new Headers();
  let method = (init?.method ?? "GET").toUpperCase();
  let body: BodyInit | null | undefined = init?.body;
  if (isRequestLike(input)) {
    method = (init?.method ?? input.method ?? "GET").toUpperCase();
    new Headers(input.headers).forEach((value, key) => headers.set(key, value));
    if (body === undefined && method !== "GET" && method !== "HEAD" && !input.bodyUsed) {
      body = await input.text();
    }
  }
  if (init?.headers) {
    new Headers(init.headers).forEach((value, key) => headers.set(key, value));
  }
  const host = url.hostname || "localhost";
  if (!headers.has("host")) headers.set("host", host);
  if (!headers.has("origin")) headers.set("origin", `http://${host}`);
  const finalMethod = method.toUpperCase();
  return new Request(url.toString(), {
    method: finalMethod,
    headers,
    body: finalMethod === "GET" || finalMethod === "HEAD" ? undefined : body,
  });
}

export async function apiFetch(input: string | URL | Request, init?: RequestInit): Promise<Response> {
  const request = await toRequest(input, init);
  const url = new URL(request.url);
  const method = request.method.toUpperCase();
  const path = url.pathname;
  if (path === "/api/thread" && method === "POST") return handleThreadPost(request);
  return jsonResponse({ error: "Not found" }, 404);
}

setApiTransport(apiFetch);
