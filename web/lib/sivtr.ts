import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { DatabaseSync } from "node:sqlite";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { promisify } from "node:util";
import { decode } from "@msgpack/msgpack";
import type { Capability, CloudEnrichment, CloudStatus, ConversationPart, LibraryStats, Session, SessionRecord, Turn } from "./types";

const execFileAsync = promisify(execFile);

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

type RawWorkRecord = {
  work_ref?: string;
  title?: string | null;
  session?: { id?: string; cwd?: string | null };
  time?: { started_at?: string | null; ended_at?: string | null };
  parts?: Array<{
    kind?: string;
    actor?: string;
    input?: unknown;
    output?: unknown;
    text?: string;
  }>;
};

type RawWorkSet = { records?: RawWorkRecord[] };

function cliBinary() {
  if (process.env.SIVTR_BIN) return process.env.SIVTR_BIN;
  const root = resolve(process.cwd(), "..");
  const binary = process.platform === "win32" ? "sivtr.exe" : "sivtr";
  return join(root, "target", "debug", binary);
}

async function runSivtr(args: string[]) {
  try {
    const { stdout } = await execFileAsync(cliBinary(), args, {
      cwd: resolve(process.cwd(), ".."),
      maxBuffer: 32 * 1024 * 1024,
      timeout: 180_000,
    });
    return stdout;
  } catch (error) {
    const failure = error as Error & { stderr?: string };
    throw new Error(failure.stderr?.trim() || failure.message);
  }
}

function parseJson<T>(text: string): T {
  const start = text.search(/[{[]/);
  if (start < 0) throw new Error("sivtr returned no JSON payload");
  return JSON.parse(text.slice(start)) as T;
}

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

type RawPart = { text?: string; input?: unknown; output?: unknown; kind?: string; actor?: string };

function partText(part: RawPart | undefined) {
  if (!part) return "";
  const record = part as { text?: string; input?: unknown; output?: unknown };
  if (typeof record.text === "string") return record.text;
  const value = record.input ?? record.output;
  if (typeof value === "string") return value;
  if (value && typeof value === "object" && "Text" in value) {
    const inner = (value as { Text?: { content?: string } }).Text;
    if (typeof inner?.content === "string") return inner.content;
  }
  return "";
}

function turnsFromRecords(records: RawWorkRecord[]): Turn[] {
  return records.flatMap((record) =>
    (record.parts ?? []).map((part) => ({
      role: (part.kind === "action" || part.actor === "user" ? "action" : part.kind === "prompt" ? "user" : "assistant") as Turn["role"],
      at: displayTime(record.time?.started_at),
      text: partText(part).slice(0, 400) || record.title || "",
    })),
  ).filter((turn) => turn.text).slice(0, 20);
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
    }>(output);
    return {
      generation: raw.generation ?? 0,
      localSessions: raw.local_sessions ?? 0,
      remoteSessions: raw.remote_sessions ?? 0,
      missing: raw.missing ?? [],
      changed: raw.changed ?? [],
      remote,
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
  const dbPath = join(sivtrHome(), "cache", "archive.db");
  if (!existsSync(dbPath)) {
    return {
      activeDays: 0,
      sessions: 0,
      records: 0,
      workspaces: 0,
      secretFindings: 0,
      starredSessions: 0,
      totalDurationMs: 0,
      providers: [],
      projects: [],
      usage: { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, requests: 0, costMicrodollars: 0 },
    };
  }
  const db = new DatabaseSync(dbPath, { readOnly: true });
  try {
    const summary = db.prepare(`
      SELECT COUNT(*) AS sessions,
             COALESCE(SUM(record_count), 0) AS records,
             COUNT(DISTINCT cwd) AS workspaces,
             COUNT(DISTINCT provider) AS providers,
             COUNT(DISTINCT substr(COALESCE(ended_at, started_at), 1, 10)) AS active_days,
             COALESCE(SUM(CASE WHEN starred = 1 THEN 1 ELSE 0 END), 0) AS starred_sessions,
             COALESCE(SUM((julianday(COALESCE(ended_at, started_at)) - julianday(started_at)) * 86400000), 0) AS total_duration_ms
      FROM sessions
    `).get() as Record<string, number>;
    const secretFindings = db.prepare("SELECT COUNT(*) AS n FROM secret_findings").get() as { n?: number };
    const usage = db.prepare(`
      SELECT COALESCE(SUM(input_tokens), 0) AS input_tokens,
             COALESCE(SUM(output_tokens), 0) AS output_tokens,
             COALESCE(SUM(cache_read_tokens), 0) AS cache_read_tokens,
             COUNT(*) AS requests
      FROM usage_events
    `).get() as Record<string, number>;
    const providers = db.prepare(`
      SELECT provider AS key, COUNT(*) AS sessions, COALESCE(SUM(record_count), 0) AS records
      FROM sessions GROUP BY provider ORDER BY sessions DESC
    `).all() as Array<{ key: string; sessions: number; records: number }>;
    const projects = db.prepare(`
      SELECT COALESCE(NULLIF(project, ''), '—') AS key, COUNT(*) AS sessions, COALESCE(SUM(record_count), 0) AS records
      FROM sessions GROUP BY project ORDER BY sessions DESC
    `).all() as Array<{ key: string; sessions: number; records: number }>;
    return {
      activeDays: Number(summary.active_days ?? 0),
      sessions: Number(summary.sessions ?? 0),
      records: Number(summary.records ?? 0),
      workspaces: Number(summary.workspaces ?? 0),
      secretFindings: Number(secretFindings.n ?? 0),
      starredSessions: Number(summary.starred_sessions ?? 0),
      totalDurationMs: Number(summary.total_duration_ms ?? 0),
      providers,
      projects,
      usage: {
        inputTokens: Number(usage.input_tokens ?? 0),
        outputTokens: Number(usage.output_tokens ?? 0),
        cacheReadTokens: Number(usage.cache_read_tokens ?? 0),
        requests: Number(usage.requests ?? 0),
        costMicrodollars: 0,
      },
    };
  } finally {
    db.close();
  }
}

export async function getSessions(): Promise<Session[]> {
  const dbPath = join(sivtrHome(), "cache", "archive.db");
  if (!existsSync(dbPath)) return [];
  const db = new DatabaseSync(dbPath, { readOnly: true });
  let rows: RawSession[];
  try {
    rows = db.prepare(`
      SELECT s.provider, s.session_id, s.source_path, s.title, s.cwd,
             s.started_at, s.ended_at, s.record_count, s.project, s.starred, s.size,
             COALESCE(SUM(u.input_tokens), 0) AS input_tokens,
             COALESCE(SUM(u.output_tokens), 0) AS output_tokens,
             COALESCE(SUM(u.cache_read_tokens), 0) AS cache_read_tokens,
             GROUP_CONCAT(DISTINCT u.model) AS models
      FROM sessions s
      LEFT JOIN usage_events u ON u.session_row = s.id
      GROUP BY s.id
      ORDER BY COALESCE(s.ended_at, s.started_at, '') DESC
    `).all() as RawSession[];
  } finally {
    db.close();
  }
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
      updatedAt: displayTime(row.ended_at || row.started_at),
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

function getSessionRecords(provider: string, sessionId: string): SessionRecord[] {
  const dbPath = join(sivtrHome(), "cache", "archive.db");
  if (!existsSync(dbPath)) return [];
  const db = new DatabaseSync(dbPath, { readOnly: true });
  try {
    const session = db.prepare("SELECT id FROM sessions WHERE provider = ? AND session_id = ?")
      .get(provider, sessionId) as { id?: number } | undefined;
    if (!session?.id) return [];
    const rows = db.prepare(`
      SELECT idx, blob FROM records WHERE session_row = ? ORDER BY idx
    `).all(session.id) as Array<{ idx: number; blob: Uint8Array }>;
    return rows.flatMap((row) => {
      try {
        const record = decode(new Uint8Array(row.blob)) as DecodedRecord;
        const parts = (record.parts ?? []).map((part) => ({
          seq: part.seq ?? 0,
          at: displayTime(part.occurred_at ?? record.time?.started_at),
          kind: part.kind === "message" ? "message" as const : "action" as const,
          category: partCategory(part),
          role: part.role ?? (part.kind === "message" ? "message" : part.actor ?? "agent"),
          actor: part.actor ?? "—",
          target: part.kind === "message" ? "message" : targetText(part.target),
          title: part.title ?? "",
          input: valueText(part.content ?? part.input),
          output: valueText(part.output),
          status: typeof part.status === "string" ? part.status : part.status ? JSON.stringify(part.status) : "—",
          exitCode: part.exit_code ?? null,
        } satisfies ConversationPart));
        const status = typeof record.status === "string" ? record.status : record.status?.outcome ?? "unknown";
        const exitCode = typeof record.status === "string" ? null : record.status?.exit_code ?? null;
        return [{
          idx: row.idx,
          workRef: record.work_ref ?? `${provider}/${sessionId}/${row.idx}`,
          title: record.title || parts[0]?.title || `Record ${row.idx + 1}`,
          at: displayTime(record.time?.started_at ?? record.time?.ended_at),
          outcome: status,
          exitCode,
          parts,
        } satisfies SessionRecord];
      } catch {
        return [];
      }
    });
  } finally {
    db.close();
  }
}

export async function getSession(id: string): Promise<Session | null> {
  const sessions = await getSessions();
  const session = sessions.find((item) => item.id === id);
  if (!session) return null;
  const separator = id.indexOf("/");
  const provider = id.slice(0, separator);
  const sessionId = id.slice(separator + 1);
  session.recordEntries = getSessionRecords(provider, sessionId);
  session.turns = session.recordEntries.map((record) => ({
    role: "record",
    at: record.at,
    text: record.title,
  }));
  return session;
}

export async function searchSessions(query: string): Promise<Session[]> {
  const args = ["search", "all:agent"];
  if (query.trim()) args.push(query.trim());
  args.push("--json", "--latest", "20");
  const output = await runSivtr(args);
  const workset = parseJson<RawWorkSet>(output);
  const byId = new Map<string, Session>();
  for (const record of workset.records ?? []) {
    const provider = record.work_ref?.split("/")[0] || "agent";
    const sessionId = record.session?.id || "unknown";
    const id = `${provider}/${sessionId}`;
    const existing = byId.get(id);
    if (existing) {
      existing.turns.push(...turnsFromRecords([record]));
      continue;
    }
    byId.set(id, {
      id,
      callNumber: callNumber(sessionId),
      title: record.title || record.session?.id || "Untitled session",
      provider,
      workspace: record.session?.cwd || "—",
      project: "—",
      sourcePath: "—",
      records: 1,
      duration: durationBetween(record.time?.started_at, record.time?.ended_at),
      state: "local",
      revision: null,
      source: "search result",
      cloudGeneration: null,
      updatedAt: displayTime(record.time?.started_at),
      startedAt: record.time?.started_at ?? null,
      endedAt: record.time?.ended_at ?? null,
      starred: false,
      sizeBytes: 0,
      inputTokens: 0,
      outputTokens: 0,
      cacheReadTokens: 0,
      models: [],
      preview: partText(record.parts?.[0]).slice(0, 180) || record.title || "",
      turns: turnsFromRecords([record]),
      recordEntries: [],
    });
  }
  return [...byId.values()];
}

export async function getCapabilities(): Promise<Capability[]> {
  const capsDir = join(sivtrHome(), "caps");
  let files: string[];
  try {
    files = (await readdir(capsDir)).filter((name) => name.endsWith(".toml"));
  } catch {
    return [];
  }
  return Promise.all(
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
      };
    }),
  );
}

export async function createCapability(scope: string, recipient: string) {
  const output = await runSivtr(["share", "create", "--scope", scope, "--to", recipient, "--json"]);
  return parseJson<{ capability_id?: string }>(output);
}

export async function revokeCapability(id: string) {
  await runSivtr(["share", "revoke", id, "--json"]);
}

export async function syncNow() {
  const output = await runSivtr(["sync", "now", "--json"]);
  return parseJson<Record<string, unknown>>(output);
}
