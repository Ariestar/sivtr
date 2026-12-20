import type { ThreadShowResult, ThreadVersionsResult } from "../lib/thread";

const MAX_SHOW_ENTRIES = 64;

const showCache = new Map<string, ThreadShowResult>();
const versionsCache = new Map<string, ThreadVersionsResult>();

function showKey(threadId: string, version: string | undefined, page: number): string {
  return `${threadId}\u001f${version ?? "head"}\u001f${page}`;
}

function remember<T>(cache: Map<string, T>, key: string, value: T): void {
  if (cache.has(key)) cache.delete(key);
  cache.set(key, value);
  while (cache.size > MAX_SHOW_ENTRIES) {
    const oldest = cache.keys().next().value;
    if (oldest === undefined) break;
    cache.delete(oldest);
  }
}

export function cachedThreadShow(
  threadId: string,
  version: string | undefined,
  page: number,
): ThreadShowResult | undefined {
  return showCache.get(showKey(threadId, version, page));
}

export function cacheThreadShow(
  threadId: string,
  version: string | undefined,
  page: number,
  value: ThreadShowResult,
): void {
  remember(showCache, showKey(threadId, version, page), value);
}

export function cachedThreadVersions(threadId: string): ThreadVersionsResult | undefined {
  return versionsCache.get(threadId);
}

export function cacheThreadVersions(threadId: string, value: ThreadVersionsResult): void {
  remember(versionsCache, threadId, value);
}
