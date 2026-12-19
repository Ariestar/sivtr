import { x25519 } from "@noble/curves/ed25519.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { renderShare, type SharedSession } from "./render";

interface R2ObjectLike {
  text(): Promise<string>;
}
interface R2ListedObject {
  key: string;
}
interface R2BucketLike {
  put(key: string, value: string, options?: unknown): Promise<unknown>;
  head(key: string): Promise<unknown>;
  get(key: string): Promise<R2ObjectLike | null>;
  delete(key: string): Promise<unknown>;
  list(options?: {
    prefix?: string;
    cursor?: string;
  }): Promise<{ objects: R2ListedObject[]; truncated?: boolean; cursor?: string }>;
}
interface Env {
  SHARES: R2BucketLike;
  SHARE_RECIPIENT_KEY: string;
}

const MAGIC = new TextEncoder().encode("SIVBKP01");
const CAPABILITY_AAD = (id: string) => `sivtr-capability-v1:${id}`;
const CHUNK_AAD = (sessionId: string, hash: string) => `sivtr-cloud-chunk-v1:${sessionId}:${hash}`;
const SHARE_PREFIX = "shares/";
const AUDIT_PREFIX = "audit/";
const MAX_AUDIT_EVENTS = 1000;
const MAX_CHUNK_BYTES = 8 * 1024 * 1024;
// Keep in sync with sivtr-core's MAX_ATTACHMENT_BUNDLE_BYTES.
const MAX_BUNDLE_BYTES = 48 * 1024 * 1024;

function decodeBase64Url(value: string): Uint8Array {
  const normalized = value.replace(/-/g, "+").replace(/_/g, "/");
  const padded = normalized + "=".repeat((4 - (normalized.length % 4)) % 4);
  const binary = atob(padded);
  return Uint8Array.from(binary, (char) => char.charCodeAt(0));
}

function encodeBase64Url(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function encodeBase64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

function concat(...parts: Uint8Array[]): Uint8Array {
  const total = parts.reduce((sum, part) => sum + part.length, 0);
  const out = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
}

async function decryptEnvelope(envelope: number[], key: Uint8Array, aad: string): Promise<Uint8Array> {
  const bytes = Uint8Array.from(envelope);
  if (bytes.length < 37) throw new Error("envelope truncated");
  for (let index = 0; index < MAGIC.length; index += 1) {
    if (bytes[index] !== MAGIC[index]) throw new Error("envelope header invalid");
  }
  if (bytes[8] !== 1) throw new Error("unsupported envelope version");
  const iv = bytes.slice(9, 21);
  const sealed = bytes.slice(21);
  const cryptoKey = await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["decrypt"]);
  const plaintext = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv, additionalData: new TextEncoder().encode(aad) },
    cryptoKey,
    sealed,
  );
  return new Uint8Array(plaintext);
}

async function gunzip(
  bytes: Uint8Array,
  limit: number,
  message = "decompressed chunk too large",
): Promise<Uint8Array> {
  const stream = new DecompressionStream("gzip");
  const writer = stream.writable.getWriter();
  void writer.write(bytes);
  void writer.close();
  const reader = stream.readable.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.length;
    if (total > limit) {
      await reader.cancel();
      throw new Error(message);
    }
    chunks.push(value);
  }
  return concat(...chunks);
}

function capabilityKey(shared: Uint8Array, id: string): Uint8Array {
  return sha256(concat(shared, new TextEncoder().encode("sivtr-capability-v1"), new TextEncoder().encode(id)));
}

export async function openBundle(bundle: any, secret: Uint8Array) {
  const capability = bundle.capability;
  const shared = x25519.getSharedSecret(secret, Uint8Array.from(capability.ephemeral_public));
  const payloadBytes = await decryptEnvelope(
    capability.wrapped_payload,
    capabilityKey(shared, capability.id),
    CAPABILITY_AAD(capability.id),
  );
  const payload = JSON.parse(new TextDecoder().decode(payloadBytes));
  const chunkMap = new Map<string, number[]>();
  for (const chunk of bundle.chunks ?? []) {
    chunkMap.set(`${chunk.provider ?? ""}:${chunk.session_id}:${chunk.hash}`, chunk.envelope);
  }
  const sessions = [] as any[];
  let bundleBytes = 0;
  for (const scoped of payload.sessions ?? []) {
    const entry = scoped.entry;
    const sessionKey = Uint8Array.from(scoped.session_key);
    const jsonl: Uint8Array[] = [];
    for (const chunk of entry.chunks ?? []) {
      const envelope = chunkMap.get(`${entry.provider}:${entry.session_id}:${chunk.hash}`);
      if (!envelope) throw new Error(`chunk ${chunk.hash} missing`);
      const compressed = await decryptEnvelope(envelope, sessionKey, CHUNK_AAD(entry.session_id, chunk.hash));
      const remaining = MAX_BUNDLE_BYTES - bundleBytes;
      if (remaining <= 0) throw new Error("bundle too large");
      const plain = await gunzip(
        compressed,
        Math.min(MAX_CHUNK_BYTES, remaining),
        remaining < MAX_CHUNK_BYTES ? "bundle too large" : "decompressed chunk too large",
      );
      bundleBytes += plain.length;
      jsonl.push(plain);
    }
    const text = new TextDecoder().decode(concat(...jsonl));
    const records = text
      .split("\n")
      .filter((line) => line.trim().length > 0)
      .map((line) => JSON.parse(line));
    if (!Array.isArray(records)) throw new Error("invalid session records");
    const attachments = [] as any[];
    for (const attachment of entry.attachments ?? []) {
      const parts: Uint8Array[] = [];
      for (const chunk of attachment.chunks ?? []) {
        const envelope = chunkMap.get(`${entry.provider}:${entry.session_id}:${chunk.hash}`);
        if (!envelope) throw new Error(`attachment chunk ${chunk.hash} missing`);
        const compressed = await decryptEnvelope(envelope, sessionKey, CHUNK_AAD(entry.session_id, chunk.hash));
        const remaining = MAX_BUNDLE_BYTES - bundleBytes;
        if (remaining <= 0) throw new Error("bundle too large");
        const plain = await gunzip(
          compressed,
          Math.min(MAX_CHUNK_BYTES, remaining),
          remaining < MAX_CHUNK_BYTES ? "bundle too large" : "decompressed attachment too large",
        );
        bundleBytes += plain.length;
        parts.push(plain);
      }
      const data = concat(...parts);
      if (data.length !== attachment.bytes) throw new Error("attachment size mismatch");
      const digest = Array.from(sha256(data))
        .map((byte) => byte.toString(16).padStart(2, "0"))
        .join("");
      if (digest !== attachment.hash) throw new Error("attachment hash mismatch");
      attachments.push({
        media_type: attachment.media_type,
        name: attachment.name ?? null,
        at: attachment.at ?? null,
        data: encodeBase64(data),
      });
    }
    sessions.push({ ...entry, records, attachments });
  }
  return sessions;
}

function secretKey(env: Env): Uint8Array {
  const key = decodeBase64Url(env.SHARE_RECIPIENT_KEY ?? "");
  if (key.length !== 32) throw new Error("invalid service key");
  return key;
}

async function tokenHash(token: string): Promise<string> {
  return Array.from(sha256(new TextEncoder().encode(token)))
    .map((byte) => byte.toString(16).padStart(2, "0"))
    .join("");
}

function randomToken(): string {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  return encodeBase64Url(bytes);
}

async function readJsonLimited(request: Request, limit: number): Promise<any> {
  const reader = request.body?.getReader();
  if (!reader) return {};
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.length;
    if (total > limit) {
      await reader.cancel();
      throw new Error("request body too large");
    }
    chunks.push(value);
  }
  return JSON.parse(new TextDecoder().decode(concat(...chunks)));
}

type ExpiryState = "none" | "active" | "expired" | "invalid";

function expiryState(expiresAt: unknown, now: number): ExpiryState {
  if (expiresAt === undefined || expiresAt === null || expiresAt === "") return "none";
  if (typeof expiresAt !== "string") return "invalid";
  const parsed = Date.parse(expiresAt);
  if (!Number.isFinite(parsed)) return "invalid";
  return now >= parsed ? "expired" : "active";
}

/**
 * Whether the hosted page must refuse a share at `now`. Missing expiry never
 * expires; malformed expiry fails closed; the exact expiry instant is expired,
 * matching the local registry's `<= now` boundary.
 */
export function isExpired(expiresAt: unknown, now = Date.now()): boolean {
  const state = expiryState(expiresAt, now);
  return state === "expired" || state === "invalid";
}

async function collectKeys(env: Env, prefix: string): Promise<string[]> {
  const keys: string[] = [];
  let cursor: string | undefined;
  do {
    const page = await env.SHARES.list({ prefix, cursor });
    for (const item of page.objects ?? []) keys.push(item.key);
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
  return keys;
}

async function deleteAudit(env: Env, id: string): Promise<void> {
  const keys = await collectKeys(env, `${AUDIT_PREFIX}${id}/`);
  for (const key of keys) await env.SHARES.delete(key);
}

async function recordAccess(env: Env, id: string): Promise<void> {
  const now = Date.now();
  const key = `${AUDIT_PREFIX}${id}/${String(now).padStart(16, "0")}-${randomToken()}.json`;
  await env.SHARES.put(
    key,
    JSON.stringify({ at: new Date(now).toISOString(), event: "page_view" }),
  );
}

async function readAudit(
  env: Env,
  id: string,
): Promise<{ events: { at: string; event: string }[]; truncated: boolean }> {
  const keys = (await collectKeys(env, `${AUDIT_PREFIX}${id}/`)).sort();
  const truncated = keys.length > MAX_AUDIT_EVENTS;
  const selected = truncated ? keys.slice(keys.length - MAX_AUDIT_EVENTS) : keys;
  const events: { at: string; event: string }[] = [];
  for (const key of selected) {
    const object = await env.SHARES.get(key);
    if (!object) continue;
    const value = JSON.parse(await object.text());
    if (typeof value?.at !== "string" || typeof value?.event !== "string") {
      throw new Error("invalid audit event");
    }
    events.push({ at: value.at, event: value.event });
  }
  events.sort((left, right) => left.at.localeCompare(right.at));
  return { events, truncated };
}

export async function cleanupExpired(env: Env, now = Date.now()): Promise<number> {
  let cursor: string | undefined;
  let removed = 0;
  do {
    const page = await env.SHARES.list({ prefix: SHARE_PREFIX, cursor });
    for (const item of page.objects ?? []) {
      const object = await env.SHARES.get(item.key);
      if (!object) continue;
      let stored: any;
      try {
        stored = JSON.parse(await object.text());
      } catch {
        // A malformed bundle stays for manual inspection.
        continue;
      }
      const expiresAt = stored?.bundle?.capability?.expires_at;
      if (expiryState(expiresAt, now) !== "expired") continue;
      await env.SHARES.delete(item.key);
      const id = item.key.startsWith(SHARE_PREFIX) && item.key.endsWith(".json")
        ? item.key.slice(SHARE_PREFIX.length, -".json".length)
        : "";
      if (id) await deleteAudit(env, id);
      removed += 1;
    }
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
  return removed;
}

const PAGE_HEADERS = {
  "content-type": "text/html; charset=utf-8",
  "x-robots-tag": "noindex, nofollow",
  "cache-control": "no-store",
};

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/api/key" && request.method === "GET") {
      try {
        const publicKey = x25519.getPublicKey(secretKey(env));
        return Response.json({ public_key: encodeBase64Url(publicKey) });
      } catch {
        return new Response("Share service unavailable", { status: 503 });
      }
    }
    if (url.pathname === "/api/shares" && request.method === "POST") {
      const size = Number(request.headers.get("content-length") ?? "0");
      if (size > 32 * 1024 * 1024) return new Response("bundle too large", { status: 413 });
      let body: { id?: string; bundle?: unknown };
      try {
        body = await readJsonLimited(request, 32 * 1024 * 1024);
      } catch {
        return new Response("invalid or oversized body", { status: 413 });
      }
      const id = body.id ?? "";
      if (!/^cap-web-[A-Za-z0-9_-]+$/.test(id) || !body.bundle) {
        return new Response("invalid share id or bundle", { status: 400 });
      }
      const key = `${SHARE_PREFIX}${id}.json`;
      if (await env.SHARES.head(key)) {
        return new Response("share id already exists", { status: 409 });
      }
      const revokeToken = randomToken();
      const stored = await env.SHARES.put(
        key,
        JSON.stringify({ token_hash: await tokenHash(revokeToken), bundle: body.bundle }),
        { onlyIf: { etagDoesNotMatch: "*" } },
      );
      if (stored === null) {
        return new Response("share id already exists", { status: 409 });
      }
      return Response.json({ id, revoke_token: revokeToken });
    }
    const auditRoute = url.pathname.match(/^\/api\/shares\/(cap-web-[A-Za-z0-9_-]+)\/audit$/);
    if (auditRoute && request.method === "GET") {
      const key = `${SHARE_PREFIX}${auditRoute[1]}.json`;
      const object = await env.SHARES.get(key);
      if (!object) return new Response("Not found", { status: 404 });
      const authorization = request.headers.get("authorization") ?? "";
      const token = authorization.replace(/^Bearer\s+/i, "");
      if (!token) return new Response("Forbidden", { status: 403 });
      const stored = JSON.parse(await object.text());
      if (stored.token_hash !== (await tokenHash(token))) {
        return new Response("Forbidden", { status: 403 });
      }
      try {
        const { events, truncated } = await readAudit(env, auditRoute[1]);
        return Response.json({
          id: auditRoute[1],
          origin: "server",
          truncated,
          events,
        });
      } catch {
        return new Response("Audit log unreadable", { status: 500 });
      }
    }
    const revoke = url.pathname.match(/^\/api\/shares\/(cap-web-[A-Za-z0-9_-]+)$/);
    if (revoke && request.method === "GET") {
      const key = `${SHARE_PREFIX}${revoke[1]}.json`;
      const object = await env.SHARES.get(key);
      if (!object) return new Response("Not found", { status: 404 });
      const authorization = request.headers.get("authorization") ?? "";
      const token = authorization.replace(/^Bearer\s+/i, "");
      if (!token) return new Response("Forbidden", { status: 403 });
      const stored = JSON.parse(await object.text());
      if (stored.token_hash !== (await tokenHash(token))) {
        return new Response("Forbidden", { status: 403 });
      }
      return Response.json({
        id: revoke[1],
        revision: Number(stored?.bundle?.capability?.revision ?? 0),
        content_hash: String(stored?.bundle?.content_hash ?? ""),
      });
    }
    if (revoke && request.method === "PUT") {
      const key = `${SHARE_PREFIX}${revoke[1]}.json`;
      const object = await env.SHARES.get(key);
      if (!object) return new Response("Not found", { status: 404 });
      const authorization = request.headers.get("authorization") ?? "";
      const token = authorization.replace(/^Bearer\s+/i, "");
      if (!token) return new Response("Forbidden", { status: 403 });
      const stored = JSON.parse(await object.text());
      if (stored.token_hash !== (await tokenHash(token))) {
        return new Response("Forbidden", { status: 403 });
      }
      const size = Number(request.headers.get("content-length") ?? "0");
      if (size > 32 * 1024 * 1024) return new Response("bundle too large", { status: 413 });
      let body: { bundle?: any } | null;
      try {
        body = await readJsonLimited(request, 32 * 1024 * 1024);
      } catch {
        return new Response("invalid or oversized body", { status: 413 });
      }
      if (!body?.bundle || body.bundle?.capability?.id !== revoke[1]) {
        return new Response("invalid bundle", { status: 400 });
      }
      const storedRevision = Number(stored?.bundle?.capability?.revision ?? 0);
      const nextRevision = Number(body.bundle?.capability?.revision ?? 0);
      if (!Number.isFinite(nextRevision) || nextRevision <= storedRevision) {
        return Response.json(
          { error: "stale refresh", revision: storedRevision },
          { status: 409 },
        );
      }
      const updated = await env.SHARES.put(
        key,
        JSON.stringify({ token_hash: stored.token_hash, bundle: body.bundle }),
        { onlyIf: { etagMatches: "*" } },
      );
      if (updated === null) {
        return new Response("Not found", { status: 404 });
      }
      return Response.json({ id: revoke[1], revised: true });
    }
    if (revoke && request.method === "DELETE") {
      const key = `${SHARE_PREFIX}${revoke[1]}.json`;
      const object = await env.SHARES.get(key);
      if (!object) return new Response("Not found", { status: 404 });
      const authorization = request.headers.get("authorization") ?? "";
      const token = authorization.replace(/^Bearer\s+/i, "");
      if (!token) return new Response("Forbidden", { status: 403 });
      const stored = JSON.parse(await object.text());
      if (stored.token_hash !== (await tokenHash(token))) {
        return new Response("Forbidden", { status: 403 });
      }
      await env.SHARES.delete(key);
      await deleteAudit(env, revoke[1]);
      return Response.json({ id: revoke[1], revoked: true });
    }
    const page = url.pathname.match(/^\/s\/(cap-web-[A-Za-z0-9_-]+)$/);
    if (page && (request.method === "GET" || request.method === "HEAD")) {
      const object = await env.SHARES.get(`${SHARE_PREFIX}${page[1]}.json`);
      if (!object) return new Response("Not found", { status: 404 });
      try {
        const stored = JSON.parse(await object.text());
        const bundle = stored.bundle;
        const expiresAt = bundle?.capability?.expires_at;
        if (isExpired(expiresAt)) {
          return new Response("Not found", { status: 404 });
        }
        const sessions = await openBundle(bundle, secretKey(env));
        if (sessions.length === 0) return new Response("Not found", { status: 404 });
        if (request.method === "HEAD") {
          return new Response(null, { status: 200, headers: PAGE_HEADERS });
        }
        const html = renderShare(sessions as SharedSession[], expiresAt);
        try {
          await recordAccess(env, page[1]);
        } catch (error) {
          console.error("failed to record share access", error);
        }
        return new Response(html, { headers: PAGE_HEADERS });
      } catch {
        return new Response("Not found", { status: 404 });
      }
    }
    return new Response("Not found", { status: 404 });
  },

  async scheduled(_event: unknown, env: Env): Promise<void> {
    await cleanupExpired(env);
  },
};
