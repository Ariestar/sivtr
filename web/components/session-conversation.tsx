"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { ConversationView } from "@/components/conversation-view";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { fetchJson } from "@/lib/utils";
import type { SessionRecord } from "@/lib/types";

const PAGE_SIZE = 20;

export function SessionConversation({ id }: { id: string }) {
  const [records, setRecords] = useState<SessionRecord[]>([]);
  const [total, setTotal] = useState(0);
  const [offset, setOffset] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const requestRef = useRef(0);

  const load = useCallback(async (nextOffset: number, append: boolean) => {
    const requestId = ++requestRef.current;
    setLoading(true);
    setError(null);
    try {
      const page = await fetchJson<{ total: number; records: SessionRecord[] }>(
        `/api/session/records?id=${encodeURIComponent(id)}&offset=${nextOffset}&limit=${PAGE_SIZE}`,
      );
      if (requestId !== requestRef.current) return;
      setTotal(page.total);
      setRecords((current) => append ? [...current, ...page.records] : page.records);
      setOffset(nextOffset + page.records.length);
    } catch (cause) {
      if (requestId !== requestRef.current) return;
      setError(cause instanceof Error ? cause.message : "Could not load records");
    } finally {
      if (requestId === requestRef.current) setLoading(false);
    }
  }, [id]);

  useEffect(() => {
    requestRef.current += 1;
    setRecords([]);
    setTotal(0);
    setOffset(0);
    setError(null);
    void load(0, false);
  }, [id, load]);

  if (loading && records.length === 0) {
    return <div className="space-y-2"><Skeleton className="h-16 w-full" /><Skeleton className="h-16 w-full" /></div>;
  }

  if (error && records.length === 0) {
    return (
      <div className="flex items-center justify-between gap-3 rounded-sm bg-surface px-3 py-2 text-xs text-muted">
        <span>{error}</span>
        <Button size="sm" variant="outline" onClick={() => void load(offset, false)}>Retry</Button>
      </div>
    );
  }

  return (
    <div>
      {error ? (
        <div className="mb-2 flex items-center justify-between gap-3 rounded-sm bg-surface px-3 py-2 text-xs text-muted">
          <span>{error}</span>
          <Button size="sm" variant="outline" onClick={() => void load(offset, true)}>Retry</Button>
        </div>
      ) : null}
      <div className="session-conversation">
        <ConversationView records={records} />
      </div>
      <div className="mt-3 flex items-center justify-between gap-3 border-t border-rule pt-3">
        <span className="font-mono text-[11px] tabular text-muted">{records.length} / {total} records</span>
        {records.length < total ? (
          <Button size="sm" variant="outline" disabled={loading} onClick={() => void load(offset, true)}>
            {loading ? "Loading…" : "Load more"}
          </Button>
        ) : null}
      </div>
    </div>
  );
}
