"use client";

import { useMemo, useState } from "react";
import { useSearchParams } from "next/navigation";
import { useQuery } from "@tanstack/react-query";
import { Bot, FileStack, FolderGit2, Search } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { SessionTable } from "@/components/session-table";
import { cloudStateIndex, sessionCloudState } from "@/lib/session-state";
import { fetchJson, workspaceKey, workspaceLabel } from "@/lib/utils";
import type { CloudEnrichment, CloudStatus, Session } from "@/lib/types";

const PAGE_SIZE = 50;

export function LibraryClient({
  initialSessions,
  initialCloud,
}: {
  initialSessions?: Session[];
  initialCloud?: CloudEnrichment;
}) {
  const params = useSearchParams();
  const [draft, setDraft] = useState(params.get("q") ?? "");
  const [query, setQuery] = useState(params.get("q") ?? "");
  const [workspace, setWorkspace] = useState("all");
  const [provider, setProvider] = useState("all");
  const [workspaceFilter, setWorkspaceFilter] = useState("");
  const [page, setPage] = useState(0);

  const all = useQuery<{ sessions: Session[] }>({
    queryKey: ["library-sessions"],
    queryFn: () => fetchJson<{ sessions: Session[] }>("/api/sessions"),
    initialData: initialSessions ? { sessions: initialSessions } : undefined,
    staleTime: 30_000,
  });
  const search = useQuery<{ matches: Session[] }>({
    queryKey: ["library-search", query],
    queryFn: () => fetchJson<{ matches: Session[] }>(`/api/search?q=${encodeURIComponent(query)}`),
    enabled: query.trim().length > 0,
  });
  const cloud = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    initialData: initialCloud?.available ? { cloudStatus: initialCloud.status } : undefined,
    staleTime: 60_000,
  });

  const base = useMemo(
    () => query.trim() ? search.data?.matches ?? [] : all.data?.sessions ?? [],
    [query, search.data?.matches, all.data?.sessions],
  );
  const enrichment = useMemo<CloudEnrichment | undefined>(() => {
    if (cloud.data) return { status: cloud.data.cloudStatus, available: true };
    if (cloud.isError) return { status: null, available: false };
    return initialCloud;
  }, [cloud.data, cloud.isError, initialCloud]);
  const stateIndex = useMemo(() => cloudStateIndex(enrichment), [enrichment]);
  const workspaces = useMemo(() => {
    const counts = new Map<string, { key: string; label: string; count: number }>();
    for (const session of all.data?.sessions ?? []) {
      const key = workspaceKey(session.workspace);
      const current = counts.get(key);
      if (current) current.count += 1;
      else counts.set(key, { key, label: workspaceLabel(session.workspace), count: 1 });
    }
    return [...counts.values()].sort((left, right) => right.count - left.count);
  }, [all.data?.sessions]);
  const sessions = useMemo(() => base
    .filter((session) =>
      (workspace === "all" || workspaceKey(session.workspace) === workspace) &&
      (provider === "all" || session.provider === provider),
    )
    .map((session) => ({ ...session, state: sessionCloudState(session.id, stateIndex) })), [base, workspace, provider, stateIndex]);
  const visibleWorkspaces = useMemo(() => {
    const needle = workspaceFilter.trim().toLowerCase();
    return needle
      ? workspaces.filter((item) => item.key.toLowerCase().includes(needle))
      : workspaces;
  }, [workspaces, workspaceFilter]);
  const pageCount = Math.max(1, Math.ceil(sessions.length / PAGE_SIZE));
  const currentPage = Math.min(page, pageCount - 1);
  const visibleSessions = sessions.slice(currentPage * PAGE_SIZE, (currentPage + 1) * PAGE_SIZE);

  return (
    <div className="grid grid-cols-1 border border-rule bg-card xl:grid-cols-[200px_minmax(0,1fr)]">
      <aside className="hidden min-h-0 flex-col border-r border-rule xl:flex">
        <div className="flex h-10 items-center justify-between border-b border-rule px-3"><FolderGit2 className="h-3.5 w-3.5 text-muted" /><span className="font-mono text-[10px] text-muted">{workspaces.length}</span></div>
        <div className="border-b border-rule p-2"><Input value={workspaceFilter} onChange={(event) => setWorkspaceFilter(event.target.value)} placeholder="Filter workspaces" aria-label="Filter workspaces" className="h-7 text-[11px]" /></div>
        <div className="scroll-pane flex-1 overflow-y-auto p-2">
          <button onClick={() => { setWorkspace("all"); setPage(0); }} className={`flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[11px] ${workspace === "all" ? "bg-surface text-ink" : "text-muted hover:bg-surface hover:text-ink"}`}><FileStack className="h-3.5 w-3.5" /><span className="truncate">All</span><span className="ml-auto font-mono text-[10px]">{all.data?.sessions.length ?? 0}</span></button>
          {visibleWorkspaces.map((item) => (
            <button key={item.key} title={item.label} onClick={() => { setWorkspace(item.key); setPage(0); }} className={`flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[11px] ${workspace === item.key ? "bg-surface text-ink" : "text-muted hover:bg-surface hover:text-ink"}`}><FolderGit2 className="h-3.5 w-3.5" /><span className="truncate">{item.label}</span><span className="ml-auto font-mono text-[10px]">{item.count}</span></button>
          ))}
        </div>
      </aside>

      <section className="min-w-0">
        <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
          <form className="flex w-full min-w-0 items-center gap-1 sm:w-auto sm:flex-1" onSubmit={(event) => { event.preventDefault(); setPage(0); setQuery(draft); }}>
            <div className="relative min-w-0 flex-1"><Search className="pointer-events-none absolute left-2 top-2 h-3.5 w-3.5 text-muted" /><Input value={draft} onChange={(event) => setDraft(event.target.value)} placeholder="Search titles and workspaces" aria-label="Search titles and workspaces" className="h-8 pl-8 text-xs" /></div>
            <button type="submit" className="grid h-8 w-8 place-items-center rounded-md bg-accent text-accent-ink" aria-label="Search"><Search className="h-3.5 w-3.5" /></button>
          </form>
          <select value={provider} onChange={(event) => { setProvider(event.target.value); setPage(0); }} aria-label="Provider" className="h-8 w-28 rounded-md border border-rule bg-card px-2 font-mono text-[10px]"><option value="all">ALL SOURCES</option>{[...new Set((all.data?.sessions ?? []).map((session) => session.provider))].sort().map((name) => <option key={name} value={name}>{name}</option>)}</select>
          <select value={workspace} onChange={(event) => { setWorkspace(event.target.value); setPage(0); }} aria-label="Workspace" className="h-8 w-40 rounded-md border border-rule bg-card px-2 font-mono text-[10px] xl:hidden"><option value="all">ALL WORKSPACES</option>{workspaces.map((item) => <option key={item.key} value={item.key}>{item.label}</option>)}</select>
          <span className="ml-auto flex items-center gap-1 font-mono text-[10px] text-muted"><Bot className="h-3 w-3" />{sessions.length}</span>
        </div>
        {all.isLoading || (query && search.isLoading) ? <Skeleton className="m-3 h-96" /> : all.isError || search.isError ? (
          <div className="p-6 text-xs text-muted">Could not load sessions.</div>
        ) : (
          <>
            <SessionTable sessions={visibleSessions} empty={query ? "No matching sessions" : "No sessions"} />
            {sessions.length > PAGE_SIZE ? (
              <div className="flex items-center justify-between border-t border-rule px-3 py-2">
                <span className="font-mono text-[10px] text-muted">{currentPage + 1} / {pageCount} · {sessions.length} sessions</span>
                <div className="flex gap-1">
                  <Button size="sm" variant="outline" disabled={currentPage === 0} onClick={() => setPage(currentPage - 1)}>Previous</Button>
                  <Button size="sm" variant="outline" disabled={currentPage >= pageCount - 1} onClick={() => setPage(currentPage + 1)}>Next</Button>
                </div>
              </div>
            ) : null}
          </>
        )}
      </section>
    </div>
  );
}
