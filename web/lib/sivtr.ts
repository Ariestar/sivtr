import { randomUUID } from "node:crypto";
import { readdir, readFile, rename, unlink, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { decode } from "@msgpack/msgpack";
import { daemonRequest } from "./daemon";
import { parseJson, runSivtr } from "./sivtr-cli";
import type { Capability, CloudEnrichment, CloudStatus, ConversationPart, LibraryStats, Session, SessionRecord } from "./types";

type RawSession = {
  provider?: string;
  session_id?: string;
  source_path?: string;
  title?: string | null;
  cwd?: string | null;
  started_at?: string | null;
  ended_at?: string | null;
  record_count?: number;
  project?: string | null;
  starred?: boolean;
  size?: number;
  input_tokens?: number;
  output_tokens?: number;
  cache_read_tokens?: number;
  models?: string | null;
};

function sivtrHome() {
  return process.env.SIVTR_HOME || join(homedir(), ".sivtr");
}

function leafId(sessionId: string) {
  const leaf = sessionId.split(/[\\/]/).pop() || sessionId;
  return leaf.replace(/[^a-zA-Z0-9]/g, "").slice(0, 8).toUpperCase();
}

function callNumber(sessionId: string) {
  return `SIV-${leafId(sessionId) || "SESSION"}`;
}

function durationBetween(started?: string | null, ended?: string | null) {
  if (!started || !ended) return "—";
  const ms = new Date(ended).getTime() - new Date(started).getTime();
  if (!Number.isFinite(ms) || ms <= 0) return "—";
  const minutes = Math.round(ms / 60_000);
  if (minutes < 1) return `${Math.max(1, Math.round(ms / 1000))}s`;
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  return `${hours}h${minutes % 60}m`;
}

function displayTime(value?: string | null) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleTimeString("en-GB", { hour12: false, hour: "2-digit", minute: "2-digit" });
}

function displayWhen(value?: string | null) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  const today = new Date();
  const sameDay = date.getFullYear() === today.getFullYear()
    && date.getMonth() === today.getMonth()
    && date.getDate() === today.getDate();
  return sameDay
    ? displayTime(value)
    : `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")} ${displayTime(value)}`;
}

async function configuredRemote() {
  try {
    const text = await readFile(join(sivtrHome(), "cloud.toml"), "utf8");
    return new RegExp('remote\\s*=\\s*"([^"]*)"').exec(text)?.[1] ?? null;
  } catch {
    return null;
  }
}

let cloudStatusCache: { value: Promise<CloudStatus | null>; expiresAt: number } | null = null;

export function invalidateCloudStatus() {
  cloudStatusCache = null;
}

export function getCloudStatus(): Promise<CloudStatus | null> {
  if (cloudStatusCache && cloudStatusCache.expiresAt > Date.now()) {
    return cloudStatusCache.value;
  }
  const value = loadCloudStatus();
  cloudStatusCache = { value, expiresAt: Number.MAX_SAFE_INTEGER };
  value.then(
    () => {
      if (cloudStatusCache?.value === value) {
        cloudStatusCache = { value, expiresAt: Date.now() + 30_000 };
      }
    },
    () => {
      if (cloudStatusCache?.value === value) cloudStatusCache = null;
    },
  );
  return value;
}

async function loadCloudStatus(): Promise<CloudStatus | null> {
  const remote = await configuredRemote();
  try {
    const output = await runSivtr(["sync", "status", "--json"]);
    const raw = parseJson<{
      generation?: number;
      local_sessions?: number;
      remote_sessions?: number;
      missing?: string[];
      changed?: string[];
      device_id?: string;
      created_at?: string;
    }>(output);
    return {
      generation: raw.generation ?? 0,
      localSessions: raw.local_sessions ?? 0,
      remoteSessions: raw.remote_sessions ?? 0,
      missing: raw.missing ?? [],
      changed: raw.changed ?? [],
      remote,
      deviceId: raw.device_id ?? null,
      createdAt: raw.created_at ?? null,
    };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    if (message.includes("not initialized")) return null;
    throw error;
  }
}

export async function getCloudEnrichment(): Promise<CloudEnrichment> {
  try {
    return { status: await getCloudStatus(), available: true };
  } catch {
    return { status: null, available: false };
  }
}

export async function getLibraryStats(): Promise<LibraryStats> {
  return daemonRequest<LibraryStats>("WebStats");
}

export async function getSessions(): Promise<Session[]> {
  const rows = await daemonRequest<RawSession[]>("WebSessions");
  return rows.map((row) => {
    const provider = row.provider || "unknown";
    const sessionId = row.session_id || "";
    const id = `${provider}/${sessionId}`;
    const state: Session["state"] = "unavailable";
    return {
      id,
      callNumber: callNumber(sessionId),
      title: row.title || row.project || `Untitled ${provider} session`,
      provider,
      workspace: row.cwd || "—",
      project: row.project || "—",
      sourcePath: row.source_path || "—",
      records: row.record_count ?? 0,
      duration: durationBetween(row.started_at, row.ended_at),
      state,
      revision: null,
      source: "local archive",
      cloudGeneration: null,
      updatedAt: displayWhen(row.ended_at || row.started_at),
      startedAt: row.started_at ?? null,
      endedAt: row.ended_at ?? null,
      starred: row.starred ?? false,
      sizeBytes: row.size ?? 0,
      inputTokens: row.input_tokens ?? 0,
      outputTokens: row.output_tokens ?? 0,
      cacheReadTokens: row.cache_read_tokens ?? 0,
      models: row.models ? row.models.split(",") : [],
      preview: row.project || row.cwd || "No preview available",
      turns: [],
      recordEntries: [],
    };
  });
}

type DecodedPart = {
  seq?: number;
  occurred_at?: string;
  kind?: string;
  role?: string;
  actor?: string;
  target?: unknown;
  title?: string;
  content?: unknown;
  input?: unknown;
  output?: unknown;
  status?: string | { [key: string]: unknown };
  exit_code?: number | null;
};

type DecodedRecord = {
  work_ref?: string;
  title?: string;
  time?: { started_at?: string; ended_at?: string };
  status?: { outcome?: string; exit_code?: number | null } | string;
  parts?: DecodedPart[];
};

function valueText(value: unknown): string {
  if (typeof value === "string") return value;
  if (!value || typeof value !== "object") return "";
  const record = value as Record<string, unknown>;
  if (record.Text && typeof record.Text === "object") {
    const content = (record.Text as { content?: unknown }).content;
    if (typeof content === "string") return content;
  }
  if ("Json" in record) return JSON.stringify(record.Json, null, 2);
  if ("Ansi" in record) return valueText(record.Ansi);
  return JSON.stringify(value, null, 2);
}

function partCategory(part: DecodedPart): "user" | "assistant" | "thinking" | "skill" | "tool-call" | "tool-output" | "shell" | "error" {
  const status = typeof part.status === "string" ? part.status.toLowerCase() : "";
  if (status.includes("fail") || status.includes("cancel")) return "error";
  if (part.kind === "message") {
    if (part.role === "assistant") return "assistant";
    if (part.role === "system") return "skill";
    if (part.role === "reasoning") return "thinking";
    return "user";
  }
  const target = targetText(part.target).toLowerCase();
  if (target === "shell") return "shell";
  if (!part.input && part.output) return "tool-output";
  return "tool-call";
}

function targetText(target: unknown): string {
  if (typeof target === "string") return target;
  if (!target || typeof target !== "object") return "action";
  const record = target as Record<string, unknown>;
  if (record.Tool && typeof record.Tool === "object") {
    const name = (record.Tool as { name?: unknown }).name;
    return typeof name === "string" ? name : "tool";
  }
  if (record.Mcp && typeof record.Mcp === "object") {
    const mcp = record.Mcp as { server?: unknown; tool?: unknown };
    return `${String(mcp.server ?? "mcp")}:${String(mcp.tool ?? "tool")}`;
  }
  if (record.Agent && typeof record.Agent === "object") {
    return String((record.Agent as { name?: unknown }).name ?? "agent");
  }
  return Object.keys(record)[0] ?? "action";
}

const PART_TEXT_LIMIT = 16_384;
const RECORD_TEXT_BUDGET = 64 * 1024;
const TITLE_LIMIT = 512;
const TRUNCATION_MARKER = "\n\n[truncated in web view]";

function takeText(value: string, limit: number) {
  if (value.length <= limit) return { text: value, used: value.length };
  return { text: `${value.slice(0, limit)}${TRUNCATION_MARKER}`, used: limit };
}

function clipTitle(value: string) {
  return takeText(value, TITLE_LIMIT).text;
}

function decodeSessionRecord(
  provider: string,
  sessionId: string,
  idx: number,
  blob: Uint8Array,
): SessionRecord {
  try {
    const record = decode(new Uint8Array(blob)) as DecodedRecord;
    const sourceParts = record.parts ?? [];
    const parts: ConversationPart[] = [];
    let remaining = RECORD_TEXT_BUDGET;
    let omitted = 0;
    for (let index = 0; index < sourceParts.length; index += 1) {
      if (remaining <= 0) {
        omitted = sourceParts.length - index;
        break;
      }
      const part = sourceParts[index];
      const input = takeText(valueText(part.content ?? part.input), Math.min(PART_TEXT_LIMIT, remaining));
      remaining -= input.used;
      const output = takeText(valueText(part.output), Math.min(PART_TEXT_LIMIT, remaining));
      remaining -= output.used;
      parts.push({
        seq: part.seq ?? 0,
        at: displayTime(part.occurred_at ?? record.time?.started_at),
        kind: part.kind === "message" ? "message" as const : "action" as const,
        category: partCategory(part),
        role: part.role ?? (part.kind === "message" ? "message" : part.actor ?? "agent"),
        actor: part.actor ?? "—",
        target: part.kind === "message" ? "message" : targetText(part.target),
        title: part.title ?? "",
        input: input.text,
        output: output.text,
        status: typeof part.status === "string" ? part.status : part.status ? JSON.stringify(part.status) : "—",
        exitCode: part.exit_code ?? null,
      } satisfies ConversationPart);
    }
    if (omitted > 0) {
      parts.push({
        seq: parts.length,
        at: "",
        kind: "action",
        category: "tool-output",
        role: "system",
        actor: "system",
        target: "web",
        title: `${omitted} parts omitted in web view`,
        input: TRUNCATION_MARKER.trim(),
        output: "",
        status: "done",
        exitCode: null,
      });
    }
    const status = typeof record.status === "string" ? record.status : record.status?.outcome ?? "unknown";
    const exitCode = typeof record.status === "string" ? null : record.status?.exit_code ?? null;
    return {
      idx,
      workRef: record.work_ref ?? `${provider}/${sessionId}/${idx}`,
      title: clipTitle(record.title || parts[0]?.title || `Record ${idx + 1}`),
      at: displayTime(record.time?.started_at ?? record.time?.ended_at),
      outcome: status,
      exitCode,
      parts,
    };
  } catch {
    return {
      idx,
      workRef: `${provider}/${sessionId}/${idx}`,
      title: `Record ${idx + 1} could not be decoded`,
      at: "—",
      outcome: "decode-error",
      exitCode: null,
      parts: [],
    };
  }
}

export async function getSessionRecordPage(
  provider: string,
  sessionId: string,
  offset: number,
  limit: number,
): Promise<{ total: number; records: SessionRecord[] } | null> {
  const page = await daemonRequest<{ total: number; records: Array<{ idx: number; blob: string }> } | null>({
    WebSessionRecords: { provider, session_id: sessionId, offset, limit },
  });
  if (!page) return null;
  return {
    total: page.total,
    records: page.records.map((row) =>
      decodeSessionRecord(provider, sessionId, row.idx, new Uint8Array(Buffer.from(row.blob, "base64"))),
    ),
  };
}

export async function getSession(id: string): Promise<Session | null> {
  const sessions = await getSessions();
  const session = sessions.find((item) => item.id === id);
  if (!session) return null;
  session.recordEntries = [];
  session.turns = [];
  return session;
}

export async function searchSessions(query: string): Promise<Session[]> {
  const needle = query.trim().toLowerCase();
  if (!needle) return [];
  const sessions = await getSessions();
  return sessions
    .filter((session) =>
      [session.title, session.workspace, session.project, session.provider, session.callNumber, session.id]
        .some((value) => value.toLowerCase().includes(needle)),
    )
    .slice(0, 100);
}

const outgoingCapabilitiesPath = () => join(sivtrHome(), "web-shares.json");

async function readOutgoingCapabilities(): Promise<Capability[]> {
  let raw: string;
  try {
    raw = await readFile(outgoingCapabilitiesPath(), "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  }
  const parsed: unknown = JSON.parse(raw);
  return Array.isArray(parsed)
    ? parsed.filter((value): value is Capability =>
        Boolean(value) && typeof value === "object" && typeof (value as Capability).id === "string",
      ).map((value) => ({ ...value, direction: "outgoing" as const }))
    : [];
}

async function writeOutgoingCapabilities(capabilities: Capability[]) {
  const path = outgoingCapabilitiesPath();
  const temporary = `${path}.tmp`;
  await writeFile(temporary, JSON.stringify(capabilities, null, 2), "utf8");
  await rename(temporary, path);
}

let outgoingCapabilitiesQueue: Promise<unknown> = Promise.resolve();

function updateOutgoingCapabilities<T>(operation: () => Promise<T>): Promise<T> {
  const next = outgoingCapabilitiesQueue.then(operation, operation);
  outgoingCapabilitiesQueue = next.catch(() => undefined);
  return next;
}

async function recordOutgoingCapability(capability: Capability) {
  await updateOutgoingCapabilities(async () => {
    const current = await readOutgoingCapabilities();
    if (current.some((item) => item.id === capability.id)) return;
    await writeOutgoingCapabilities([...current, { ...capability, direction: "outgoing" }]);
  });
}

export async function getCapabilities(): Promise<Capability[]> {
  const outgoing = await readOutgoingCapabilities();
  const capsDir = join(sivtrHome(), "caps");
  let files: string[] = [];
  try {
    files = (await readdir(capsDir)).filter((name) => name.endsWith(".toml"));
  } catch {
    // The caps directory appears after the first attached capability.
  }
  const incoming = await Promise.all(
    files.map(async (file) => {
      const text = await readFile(join(capsDir, file), "utf8");
      const value = (key: string) => new RegExp(`${key}\\s*=\\s*"([^"]*)"`).exec(text)?.[1] ?? "";
      const id = file.replace(/\.toml$/, "");
      return {
        id,
        scope: value("scope") || "—",
        recipient: value("recipient") || "—",
        permission: (value("permission") === "copy" ? "copy" : "read") as Capability["permission"],
        createdAt: value("created_at") || "—",
        expiresAt: value("expires_at") || null,
        status: "active" as const,
        direction: "incoming" as const,
      };
    }),
  );
  return [...outgoing, ...incoming];
}

export async function createCapability(scope: string, recipient: string) {
  const output = await runSivtr(["share", "create", "--scope", scope, "--to", recipient, "--json"]);
  const result = parseJson<{ capability_id?: string }>(output);
  if (result.capability_id) {
    try {
      await recordOutgoingCapability({
        id: result.capability_id,
        scope,
        recipient,
        permission: "read",
        createdAt: new Date().toISOString(),
        expiresAt: null,
        status: "active",
        direction: "outgoing",
      });
    } catch (error) {
      console.error("Could not record outgoing capability", error);
    }
  }
  return result;
}

export async function revokeCapability(id: string) {
  await runSivtr(["share", "revoke", id, "--json"]);
  try {
    await updateOutgoingCapabilities(async () => {
      const outgoing = await readOutgoingCapabilities();
      if (outgoing.some((capability) => capability.id === id)) {
        await writeOutgoingCapabilities(outgoing.filter((capability) => capability.id !== id));
      }
    });
  } catch (error) {
    console.error("Could not update outgoing capability bookkeeping", error);
  }
}

export async function syncNow() {
  const output = await runSivtr(["sync", "now", "--json"]);
  return parseJson<Record<string, unknown>>(output);
}

export async function storageStatus() {
  return parseJson<Record<string, unknown>>(await runSivtr(["storage", "status", "--json"]));
}

export async function storageAction(action: "vacuum" | "prune-cache") {
  return action === "vacuum"
    ? runSivtr(["storage", "vacuum"])
    : runSivtr(["storage", "prune-cache", "--apply", "--include-bm25", "--json"]);
}

export async function credentialStatus(profile = "default") {
  return parseJson<{ profile: string; configured: boolean }>(
    await runSivtr(["sync", "credentials", "status", "--profile", profile, "--json"]),
  );
}

export async function saveCloudCredentials(profile: string, accessKeyId: string, secretAccessKey: string, sessionToken?: string) {
  const path = join(tmpdir(), `sivtr-credentials-${randomUUID()}.json`);
  try {
    await writeFile(path, JSON.stringify({
      access_key_id: accessKeyId,
      secret_access_key: secretAccessKey,
      session_token: sessionToken?.trim() || null,
    }), { encoding: "utf8", mode: 0o600 });
    return parseJson<{ profile: string; configured: boolean }>(
      await runSivtr(["sync", "credentials", "set", "--profile", profile, "--from-file", path, "--json"]),
    );
  } finally {
    await unlink(path).catch(() => undefined);
  }
}

export async function deleteCloudCredentials(profile = "default") {
  return parseJson<{ profile: string; configured: boolean }>(
    await runSivtr(["sync", "credentials", "delete", "--profile", profile, "--json"]),
  );
}
