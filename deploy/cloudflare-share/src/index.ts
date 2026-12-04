import { x25519 } from "@noble/curves/ed25519.js";
import { sha256 } from "@noble/hashes/sha2.js";

interface R2ObjectLike {
  text(): Promise<string>;
}
interface R2BucketLike {
  put(key: string, value: string, options?: unknown): Promise<unknown>;
  head(key: string): Promise<unknown>;
  get(key: string): Promise<R2ObjectLike | null>;
  delete(key: string): Promise<unknown>;
}
interface Env {
  SHARES: R2BucketLike;
  SHARE_RECIPIENT_KEY: string;
}

const MAGIC = new TextEncoder().encode("SIVBKP01");
const CAPABILITY_AAD = (id: string) => `sivtr-capability-v1:${id}`;
const CHUNK_AAD = (sessionId: string, hash: string) => `sivtr-cloud-chunk-v1:${sessionId}:${hash}`;
const SHARE_PREFIX = "shares/";
const MAX_CHUNK_BYTES = 8 * 1024 * 1024;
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

async function openBundle(bundle: any, secret: Uint8Array) {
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
      const envelope =
        chunkMap.get(`${entry.provider}:${entry.session_id}:${chunk.hash}`) ??
        // Provider-less keys belong to bundles published before chunks carried provider identity.
        chunkMap.get(`:${entry.session_id}:${chunk.hash}`);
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
    sessions.push({ ...entry, records });
  }
  return sessions;
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function partText(part: any): string {
  if (part.kind === "message") {
    const content = part.content ?? {};
    if (content.Text?.content) return content.Text.content;
    return JSON.stringify(content);
  }
  const pieces = [part.input, part.output].filter((value) => typeof value === "string" && value.trim());
  return pieces.join("\n");
}

function renderSession(session: any): string {
  const recordList = Array.isArray(session.records) ? session.records : [];
  const records = recordList.map((record: any, index: number) => {
    const title = record.title || `Record ${index + 1}`;
    const parts = (record.parts ?? [])
      .map((part: any) => {
        const text = partText(part).trim();
        if (!text) return "";
        const label = part.kind === "message" ? part.role ?? "message" : part.target ?? part.actor ?? "action";
        return `<details class="part"><summary><span class="kind">${escapeHtml(String(label))}</span><span>${escapeHtml(part.title ?? "")}</span></summary><pre>${escapeHtml(text)}</pre></details>`;
      })
      .join("");
    return `<section class="record"><h2>${escapeHtml(title)}</h2>${parts || `<pre>${escapeHtml(JSON.stringify(record))}</pre>`}</section>`;
  });
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex,nofollow"><title>${escapeHtml(String(session.title || "sivtr shared session"))}</title><style>
:root{color-scheme:dark}*{box-sizing:border-box}body{margin:0;background:#0a0a0a;color:#e8e8e8;font:14px/1.55 Inter,ui-sans-serif,system-ui,sans-serif}.shell{max-width:900px;margin:0 auto;padding:24px 16px}header{display:flex;justify-content:space-between;border:1px solid #262626;background:#111;padding:12px 16px;font-weight:600}.badge{border:1px solid #3a3a3a;border-radius:4px;padding:2px 6px;font:10px ui-monospace,monospace;color:#a3a3a3}.meta{display:flex;gap:14px;color:#8a8a8a;font-size:11px;margin:8px 0 16px}.record{border:1px solid #262626;background:#111;margin:10px 0;padding:12px 14px}.record h2{font-size:13px;margin:0 0 10px;color:#f0f0f0}.part{border-top:1px solid #222;padding:8px 0}.part summary{cursor:pointer;color:#b3b3b3;font-size:12px;display:flex;gap:10px;list-style:none}.kind{font:10px ui-monospace,monospace;color:#737373;min-width:64px}.part pre{white-space:pre-wrap;word-break:break-word;background:#0a0a0a;border:1px solid #222;padding:10px;margin:8px 0 0;font:12px/1.5 ui-monospace,monospace;color:#d4d4d4;max-height:360px;overflow:auto}p.note{color:#737373;font-size:11px}
</style></head><body><div class="shell"><header><span>sivtr</span><span class="badge">Read-only</span></header><div class="meta"><span>${escapeHtml(String(session.provider || ""))}</span><span>${escapeHtml(String(session.project || ""))}</span><span>${recordList.length} records</span></div>${records.join("")}<p class="note">Shared read-only session. The owner can revoke this link at any time.</p></div></body></html>`;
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
    const revoke = url.pathname.match(/^\/api\/shares\/(cap-web-[A-Za-z0-9_-]+)$/);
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
        if (expiresAt && Date.now() > Date.parse(expiresAt)) {
          return new Response("Not found", { status: 404 });
        }
        const sessions = await openBundle(bundle, secretKey(env));
        if (sessions.length === 0) return new Response("Not found", { status: 404 });
        if (request.method === "HEAD") {
          return new Response(null, { status: 200, headers: PAGE_HEADERS });
        }
        return new Response(sessions.map(renderSession).join(""), {
          headers: PAGE_HEADERS,
        });
      } catch {
        return new Response("Not found", { status: 404 });
      }
    }
    return new Response("Not found", { status: 404 });
  },
};
