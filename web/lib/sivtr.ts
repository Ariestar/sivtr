import { decode } from "@msgpack/msgpack";
import { daemonRequest } from "./daemon";
import { displayTime, sessionRecordFromDecoded, type DecodedRecord } from "./conversation";
import type { Capability, CloudEnrichment, CloudStatus, LibraryStats, Session, SessionRecord } from "./types";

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
  parent_session_id?: string | null;
  relation?: string | null;
  library_state?: string | null;
};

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

type RawCloudStatus = {
  generation?: number;
  local_sessions?: number;
  remote_sessions?: number;
  missing?: string[];
  changed?: string[];
  device_id?: string;
  created_at?: string;
  remote?: string | null;
  logical_bytes?: number;
  stored_bytes?: number;
  unique_chunks?: number;
};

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
  const raw = await daemonRequest<RawCloudStatus | null>({
    WebCloudStatus: { remote: null, key_file: null },
  });
  if (!raw) return null;
  return {
    generation: raw.generation ?? 0,
    localSessions: raw.local_sessions ?? 0,
    remoteSessions: raw.remote_sessions ?? 0,
    missing: raw.missing ?? [],
    changed: raw.changed ?? [],
    remote: raw.remote ?? null,
    deviceId: raw.device_id ?? null,
    createdAt: raw.created_at ?? null,
    logicalBytes: raw.logical_bytes ?? 0,
    storedBytes: raw.stored_bytes ?? 0,
    uniqueChunks: raw.unique_chunks ?? 0,
  };
}

export async function getCloudEnrichment(): Promise<CloudEnrichment> {
  try {
    return { status: await getCloudStatus(), available: true };
  } catch {
    return { status: null, available: false };
  }
}

export async function offloadSession(provider: string, sessionId: string) {
  return daemonRequest<Record<string, unknown>>({
    WebSessionOffload: { provider, session_id: sessionId },
  });
}

export async function restoreSession(provider: string, sessionId: string) {
  return daemonRequest<Record<string, unknown>>({
    WebSessionRestore: { provider, session_id: sessionId },
  });
}

export async function getLibraryStats(): Promise<LibraryStats> {
  return daemonRequest<LibraryStats>("WebStats");
}

function libraryStateFromRow(value: string | null | undefined): Session["libraryState"] {
  if (value === "archived" || value === "trashed") return value;
  return "active";
}

type SessionRow = RawSession & { provider: string; session_id: string };

function parseSessionRow(
  value: unknown,
  expected?: { provider: string; sessionId: string },
): SessionRow {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("sivtr daemon returned an invalid session payload");
  }
  const row = value as RawSession;
  if (typeof row.provider !== "string" || !row.provider.trim()) {
    throw new Error("sivtr daemon returned a session without provider");
  }
  if (typeof row.session_id !== "string" || !row.session_id.trim()) {
    throw new Error("sivtr daemon returned a session without session_id");
  }
  if (
    expected
    && (row.provider !== expected.provider || row.session_id !== expected.sessionId)
  ) {
    throw new Error(
      `sivtr daemon returned session ${row.provider}/${row.session_id} instead of ${expected.provider}/${expected.sessionId}`,
    );
  }
  return row as SessionRow;
}

function sessionFromRow(row: SessionRow): Session {
  const provider = row.provider;
  const sessionId = row.session_id;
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
    libraryState: libraryStateFromRow(row.library_state),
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
    parentSessionId: row.parent_session_id ?? null,
    relation: row.relation ?? null,
    turns: [],
    recordEntries: [],
  };
}

export type SessionFacet = {
  key: string;
  sessions: number;
  records: number;
};

export const SESSION_STATE_FILTERS = ["active", "archived", "trashed", "all"] as const;
export type SessionStateFilter = (typeof SESSION_STATE_FILTERS)[number];

export function isSessionStateFilter(value: unknown): value is SessionStateFilter {
  return typeof value === "string" && (SESSION_STATE_FILTERS as readonly string[]).includes(value);
}

export type SessionQuery = {
  query?: string;
  workspace?: string;
  provider?: string;
  state?: SessionStateFilter;
  sort?: "recent" | "title" | "records" | "tokens";
  offset?: number;
  limit?: number;
};

export type SessionPage = {
  sessions: Session[];
  total: number;
  workspaces: SessionFacet[];
  providers: SessionFacet[];
};

export async function getSessionPage(
  query: SessionQuery = {},
  request: typeof daemonRequest = daemonRequest,
): Promise<SessionPage> {
  const page = await request<{
    total: number;
    rows: RawSession[];
    workspaces: SessionFacet[];
    providers: SessionFacet[];
  }>({
    WebSessions: {
      query: query.query?.trim() || null,
      workspace: query.workspace && query.workspace !== "all" ? query.workspace : null,
      provider: query.provider && query.provider !== "all" ? query.provider : null,
      state: query.state ?? null,
      sort: query.sort ?? "recent",
      offset: query.offset ?? 0,
      limit: query.limit ?? 0,
    },
  });
  return {
    sessions: page.rows.map((row) => sessionFromRow(parseSessionRow(row))),
    total: page.total,
    workspaces: page.workspaces,
    providers: page.providers,
  };
}

function decodeSessionRecord(
  provider: string,
  sessionId: string,
  idx: number,
  blob: Uint8Array,
): SessionRecord {
  try {
    return sessionRecordFromDecoded(provider, sessionId, idx, decode(new Uint8Array(blob)) as DecodedRecord);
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

export type SessionAttachment = {
  media_type: string;
  name: string | null;
  at: string | null;
  data: string;
};

export async function getSessionAttachments(
  provider: string,
  sessionId: string,
): Promise<SessionAttachment[]> {
  try {
    return await daemonRequest<SessionAttachment[]>({
      WebSessionAttachments: { provider, session_id: sessionId },
    });
  } catch {
    // An older daemon without this request must not break the session page.
    return [];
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
  const separator = id.indexOf("/");
  if (separator <= 0 || separator === id.length - 1) return null;
  const provider = id.slice(0, separator);
  const sessionId = id.slice(separator + 1);
  const row = await daemonRequest<RawSession | null>({
    WebSession: { provider, session_id: sessionId },
  });
  if (row === null) return null;
  return sessionFromRow(parseSessionRow(row, { provider, sessionId }));
}

export async function searchSessions(query: string): Promise<Session[]> {
  const needle = query.trim();
  if (!needle) return [];
  return (await getSessionPage({ query: needle, limit: 100 })).sessions;
}

export async function getCapabilities(): Promise<Capability[]> {
  return daemonRequest<Capability[]>("WebCapabilities");
}

export async function createCapability(scope: string, recipient: string, expiresAt?: string, includeAttachments = true) {
  return daemonRequest<{ capability_id?: string; expires_at?: string | null }>({
    WebCapabilityCreate: { scope, recipient, id: null, expires_at: expiresAt ?? null, include_attachments: includeAttachments },
  });
}

export async function createHostedShare(scope: string, expiresAt?: string, includeAttachments = true) {
  return daemonRequest<{ capability_id?: string; url?: string; expires_at?: string | null }>({
    WebHostedShareCreate: { scope, id: null, expires_at: expiresAt ?? null, include_attachments: includeAttachments },
  });
}

export async function revokeCapability(id: string) {
  await daemonRequest({ WebCapabilityRevoke: { id, remote: null } });
}

export async function getCloudCatalog(query?: string, limit = 50) {
  return daemonRequest<Record<string, unknown>[]>({
    WebCloudCatalog: { query: query ?? null, limit },
  });
}

export async function syncNow() {
  return daemonRequest<Record<string, unknown>>({
    WebCloudSync: { remote: null, key_file: null, prune: false },
  });
}

export async function storageStatus() {
  return daemonRequest<Record<string, unknown>>("WebStorage");
}

export async function storageAction(action: "vacuum" | "prune-cache") {
  const result = await daemonRequest<Record<string, unknown>>({
    WebStorageAction: {
      action,
      dry_run: false,
      include_bm25: action === "prune-cache",
      apply: action === "prune-cache",
    },
  });
  return JSON.stringify(result);
}

export async function credentialStatus(profile = "default") {
  return daemonRequest<{ profile: string; configured: boolean }>({
    WebCredentialsStatus: { profile },
  });
}

export async function saveCloudCredentials(profile: string, accessKeyId: string, secretAccessKey: string, sessionToken?: string) {
  return daemonRequest<{ profile: string; configured: boolean }>({
    WebCredentialsSet: {
      profile,
      access_key_id: accessKeyId,
      secret_access_key: secretAccessKey,
      session_token: sessionToken?.trim() || null,
    },
  });
}

export async function deleteCloudCredentials(profile = "default") {
  return daemonRequest<{ profile: string; configured: boolean }>({
    WebCredentialsDelete: { profile },
  });
}
