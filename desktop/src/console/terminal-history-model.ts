/** Pure model for the native Terminal history screen. */
import { selectionKey, type SelectedTurn } from "../app/selection-state";
import { turnReferenceAddress } from "../app/thread-state";

export const TERMINAL_HISTORY_PAGE_SIZE = 20;
export const TERMINAL_HISTORY_MAX_PAGE_SIZE = 200;

const MAX_PART = 256;
const CONTROL = /[\u0000-\u001f\u007f]/;

export type TerminalHistoryProvenance = {
  sourceKind: "terminal";
  provider: string;
  sourceId: string;
  captureSource: string;
  startedAt: string;
  endedAt: string;
};

export type TerminalHistoryHit = {
  key: string;
  reference: string;
  threadId: string;
  threadTitle: string;
  versionId: string;
  turnId: string;
  position: number;
  command: string;
  snippet: string;
  provenance: TerminalHistoryProvenance;
};

export type TerminalHistoryPage = {
  query: string;
  total: number;
  offset: number;
  limit: number;
  hits: TerminalHistoryHit[];
  hasMore: boolean;
};

export type TerminalHistorySearchRequest = {
  op: "thread_search";
  query?: string;
  source_kind: "terminal";
  offset: number;
  limit: number;
};

function integer(value: unknown, fallback: number, min: number, max: number): number {
  const parsed = typeof value === "number" ? value : Number.NaN;
  if (!Number.isFinite(parsed)) return fallback;
  return Math.min(Math.max(Math.trunc(parsed), min), max);
}

function recordValue(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function textValue(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function compact(value: string, limit: number): string {
  const collapsed = value.replace(/\s+/g, " ").trim();
  if (collapsed.length <= limit) return collapsed;
  return `${collapsed.slice(0, limit - 1)}…`;
}

function display(value: unknown, limit: number): string {
  const text = textValue(value).replace(CONTROL, " ");
  return text ? compact(text, limit) : "";
}

function partValue(value: unknown): string {
  const text = textValue(value);
  if (!text || text.length > MAX_PART || CONTROL.test(text)) return "";
  return text;
}

function parseProvenance(raw: Record<string, unknown> | null): TerminalHistoryProvenance | null {
  const source = raw ?? {};
  const kind = textValue(source.source_kind);
  if (kind && kind !== "terminal") return null;
  return {
    sourceKind: "terminal",
    provider: display(source.provider, 64),
    sourceId: display(source.source_id, 120),
    captureSource: display(source.capture_source, 160),
    startedAt: textValue(source.started_at),
    endedAt: textValue(source.ended_at),
  };
}

/** Request captured PTY history only; `source_kind` is never caller-controlled. */
export function terminalHistorySearchRequest(input: {
  query?: string;
  offset?: number;
  limit?: number;
}): TerminalHistorySearchRequest {
  const query = (input.query ?? "").trim().slice(0, 512);
  const request: TerminalHistorySearchRequest = {
    op: "thread_search",
    source_kind: "terminal",
    offset: integer(input.offset ?? 0, 0, 0, 1_000_000),
    limit: integer(
      input.limit ?? TERMINAL_HISTORY_PAGE_SIZE,
      TERMINAL_HISTORY_PAGE_SIZE,
      1,
      TERMINAL_HISTORY_MAX_PAGE_SIZE,
    ),
  };
  if (query) request.query = query;
  return request;
}

/**
 * Parse a `thread_search` response into pinned terminal Turn hits. Hits
 * without a real Thread, Version and Turn id are dropped instead of inventing
 * an identity, and duplicate Turn identities are collapsed.
 */
export function parseTerminalHistoryResponse(raw: unknown): TerminalHistoryPage {
  const source = recordValue(raw);
  const rawHits = source && Array.isArray(source.hits) ? source.hits : [];
  const hits: TerminalHistoryHit[] = [];
  const seen = new Set<string>();
  for (const candidate of rawHits) {
    const object = recordValue(candidate);
    if (!object) continue;
    const threadId = partValue(object.thread_id);
    const versionId = partValue(object.version_id);
    const turnId = partValue(object.turn_id);
    if (!threadId || !versionId || !turnId) continue;
    const reference = turnReferenceAddress({ threadId, versionId, turnId });
    if (!reference) continue;
    const provenance = parseProvenance(recordValue(object.provenance));
    if (!provenance) continue;
    const key = selectionKey(threadId, versionId, turnId);
    if (seen.has(key)) continue;
    seen.add(key);
    const threadTitle = display(object.thread_title, 160) || threadId;
    const rawSnippet = display(object.snippet, 260);
    const command = display(object.title, 200) || rawSnippet || threadTitle;
    const snippet = rawSnippet === command ? "" : rawSnippet;
    hits.push({
      key,
      reference,
      threadId,
      threadTitle,
      versionId,
      turnId,
      position: integer(object.position, 0, 0, 1_000_000),
      command,
      snippet: snippet === command ? "" : snippet,
      provenance,
    });
  }
  const offset = integer(source?.offset, 0, 0, 1_000_000);
  const limit = integer(
    source?.limit,
    TERMINAL_HISTORY_PAGE_SIZE,
    1,
    TERMINAL_HISTORY_MAX_PAGE_SIZE,
  );
  const serverTotal = integer(source?.total, hits.length, 0, 1_000_000_000);
  return {
    query: display(source?.query, 512),
    total: Math.max(serverTotal, offset + hits.length),
    offset,
    limit,
    hits,
    hasMore: serverTotal > offset + hits.length,
  };
}

/** Map one hit to the shared cross-Thread Turn selection identity. */
export function terminalHistorySelection(hit: TerminalHistoryHit): SelectedTurn {
  return {
    key: hit.key,
    threadId: hit.threadId,
    threadTitle: hit.threadTitle,
    versionId: hit.versionId,
    turnId: hit.turnId,
    number: hit.position > 0 ? hit.position : undefined,
    preview: hit.command || hit.snippet || `Turn ${hit.turnId}`,
  };
}

export function terminalHistorySourceLabel(hit: TerminalHistoryHit): string {
  const parts: string[] = [];
  const provider = hit.provenance.provider;
  if (provider && provider !== "terminal") parts.push(provider);
  if (hit.provenance.sourceId) parts.push(hit.provenance.sourceId);
  if (parts.length === 0 && hit.provenance.captureSource) parts.push(hit.provenance.captureSource);
  return parts.join(" · ");
}

export function terminalHistoryCapturedAt(hit: TerminalHistoryHit): string {
  return hit.provenance.startedAt || hit.provenance.endedAt;
}
