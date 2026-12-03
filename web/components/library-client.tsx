"use client";

import { useMemo, useState } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import { useQuery } from "@tanstack/react-query";
import { Bot, ChevronLeft, ChevronRight, FileStack, FolderGit2, Search, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { SessionTable } from "@/components/session-table";
import { cloudStateIndex, sessionCloudState } from "@/lib/session-state";
import { durationLabel, fetchJson, sessionTime, workspaceKey, workspaceLabel } from "@/lib/utils";
import type { CloudEnrichment, CloudStatus, Session } from "@/lib/types";

const SESSION_PAGE_SIZE = 50;
const WORKSPACE_PAGE_SIZE = 20;

type SortKey = "recent" | "title" | "records" | "tokens";

const SORTS: { value: SortKey; label: string }[] = [
  { value: "recent", label: "Recent" },
  { value: "title", label: "Title" },
  { value: "records", label: "Records" },
  { value: "tokens", label: "Tokens" },
];

function tokenTotal(session: Session) {
  return session.inputTokens + session.outputTokens + session.cacheReadTokens;
}

export function LibraryClient({
  initialSessions,
  initialCloud,
}: {
  initialSessions?: Session[];
  initialCloud?: CloudEnrichment;
}) {
  const params = useSearchParams();
  const router = useRouter();
  const [draft, setDraft] = useState(params.get("q") ?? "");
  const [query, setQuery] = useState(params.get("q") ?? "");
  const [workspace, setWorkspace] = useState(params.get("workspace") ? workspaceKey(params.get("workspace") as string) : "all");
  const [provider, setProvider] = useState(params.get("provider") ?? "all");
  const [workspaceFilter, setWorkspaceFilter] = useState("");
  const [workspacePage, setWorkspacePage] = useState(0);
  const [sort, setSort] = useState<SortKey>("recent");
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
    return [...counts.values()].sort((left, right) => right.count - left.count || left.label.localeCompare(right.label));
  }, [all.data?.sessions]);
  const providers = useMemo(
    () => [...new Set((all.data?.sessions ?? []).map((session) => session.provider))].sort(),
    [all.data?.sessions],
  );
  const sessions = useMemo(() => {
    const filtered = base
      .filter((session) =>
        (workspace === "all" || workspaceKey(session.workspace) === workspace) &&
        (provider === "all" || session.provider === provider),
      )
      .map((session) => ({ ...session, state: sessionCloudState(session.id, stateIndex) }));
    return filtered.sort((left, right) => {
      if (sort === "title") return left.title.localeCompare(right.title);
      if (sort === "records") return right.records - left.records;
      if (sort === "tokens") return tokenTotal(right) - tokenTotal(left);
      const leftTime = sessionTime(left.endedAt) || sessionTime(left.startedAt);
      const rightTime = sessionTime(right.endedAt) || sessionTime(right.startedAt);
      return rightTime - leftTime;
    });
  }, [base, workspace, provider, sort, stateIndex]);
  const filteredWorkspaces = useMemo(() => {
    const needle = workspaceFilter.trim().toLowerCase();
    return needle
      ? workspaces.filter((item) => item.key.toLowerCase().includes(needle) || item.label.toLowerCase().includes(needle))
      : workspaces;
  }, [workspaces, workspaceFilter]);
  const workspacePageCount = Math.max(1, Math.ceil(filteredWorkspaces.length / WORKSPACE_PAGE_SIZE));
  const currentWorkspacePage = Math.min(workspacePage, workspacePageCount - 1);
  const visibleWorkspaces = filteredWorkspaces.slice(
    currentWorkspacePage * WORKSPACE_PAGE_SIZE,
    (currentWorkspacePage + 1) * WORKSPACE_PAGE_SIZE,
  );
  const pageCount = Math.max(1, Math.ceil(sessions.length / SESSION_PAGE_SIZE));
  const currentPage = Math.min(page, pageCount - 1);
  const visibleSessions = sessions.slice(currentPage * SESSION_PAGE_SIZE, (currentPage + 1) * SESSION_PAGE_SIZE);
  const selectedWorkspace = workspaces.find((item) => item.key === workspace);

  function updateQuery(next: Record<string, string | null>) {
    const search = new URLSearchParams(params.toString());
    for (const [key, value] of Object.entries(next)) {
      if (!value || value === "all") search.delete(key);
      else search.set(key, value);
    }
    const queryString = search.toString();
    router.replace(queryString ? `/library?${queryString}` : "/library", { scroll: false });
  }

  const activeFilters = [
    workspace !== "all" ? { key: "workspace", label: selectedWorkspace?.label ?? workspace, clear: () => { setWorkspace("all"); setPage(0); updateQuery({ workspace: null }); } } : null,
    provider !== "all" ? { key: "provider", label: provider, clear: () => { setProvider("all"); setPage(0); updateQuery({ provider: null }); } } : null,
    query.trim() ? { key: "query", label: `“${query.trim()}”`, clear: () => { setDraft(""); setQuery(""); setPage(0); updateQuery({ q: null }); } } : null,
  ].filter((item): item is { key: string; label: string; clear: () => void } => item !== null);
  const cloudReady = sessions.filter((session) => session.state === "synced").length;

  function chooseWorkspace(key: string) {
    setWorkspace(key);
    setPage(0);
    updateQuery({ workspace: key === "all" ? null : key });
  }

  return (
    <div className="grid grid-cols-1 border border-rule bg-card xl:h-[calc(100vh-5rem)] xl:grid-cols-[224px_minmax(0,1fr)]">
      <aside className="hidden min-h-0 flex-col border-r border-rule xl:flex">
        <div className="flex h-10 items-center justify-between border-b border-rule px-3">
          <div className="flex items-center gap-2"><FolderGit2 className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Workspaces</h2></div>
          <span className="font-mono text-[10px] text-muted">{filteredWorkspaces.length === workspaces.length ? workspaces.length : `${filteredWorkspaces.length}/${workspaces.length}`}</span>
        </div>
        <div className="border-b border-rule p-2"><Input name="workspaceFilter" value={workspaceFilter} onChange={(event) => { setWorkspaceFilter(event.target.value); setWorkspacePage(0); }} placeholder="Filter workspaces" aria-label="Filter workspaces" className="h-7 text-[11px]" /></div>
        <div className="scroll-pane min-h-0 flex-1 overflow-y-auto p-2">
          <button onClick={() => chooseWorkspace("all")} className={`flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[11px] ${workspace === "all" ? "bg-surface text-ink" : "text-muted hover:bg-surface hover:text-ink"}`}><FileStack className="h-3.5 w-3.5" /><span className="truncate">All sessions</span><span className="ml-auto font-mono text-[10px]">{all.data?.sessions.length ?? 0}</span></button>
          {visibleWorkspaces.map((item) => (
            <button key={item.key} title={item.label} onClick={() => chooseWorkspace(item.key)} className={`flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[11px] ${workspace === item.key ? "bg-surface text-ink" : "text-muted hover:bg-surface hover:text-ink"}`}><FolderGit2 className="h-3.5 w-3.5 shrink-0" /><span className="truncate">{item.label}</span><span className="ml-auto font-mono text-[10px]">{item.count}</span></button>
          ))}
          {visibleWorkspaces.length === 0 ? <p className="px-2 py-4 text-[11px] text-muted">No workspace matches.</p> : null}
        </div>
        {workspacePageCount > 1 ? (
          <div className="flex items-center justify-between border-t border-rule px-2 py-1.5">
            <Button size="icon" variant="ghost" className="h-6 w-6" aria-label="Previous workspace page" disabled={currentWorkspacePage === 0} onClick={() => setWorkspacePage(currentWorkspacePage - 1)}><ChevronLeft className="h-3.5 w-3.5" /></Button>
            <span className="font-mono text-[10px] text-muted">{currentWorkspacePage + 1} / {workspacePageCount}</span>
            <Button size="icon" variant="ghost" className="h-6 w-6" aria-label="Next workspace page" disabled={currentWorkspacePage >= workspacePageCount - 1} onClick={() => setWorkspacePage(currentWorkspacePage + 1)}><ChevronRight className="h-3.5 w-3.5" /></Button>
          </div>
        ) : null}
      </aside>

      <section className="flex min-h-0 min-w-0 flex-col">
        <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
          <form className="flex w-full min-w-0 items-center gap-1 sm:w-auto sm:flex-1" onSubmit={(event) => { event.preventDefault(); setPage(0); setQuery(draft); updateQuery({ q: draft.trim() || null }); }}>
            <div className="relative min-w-0 flex-1"><Search className="pointer-events-none absolute left-2 top-2 h-3.5 w-3.5 text-muted" /><Input name="q" value={draft} onChange={(event) => setDraft(event.target.value)} placeholder="Search titles and workspaces" aria-label="Search titles and workspaces" className="h-8 pl-8 text-xs" /></div>
            <button type="submit" className="grid h-8 w-8 place-items-center rounded-md bg-accent text-accent-ink" aria-label="Search"><Search className="h-3.5 w-3.5" /></button>
          </form>
          <select name="provider" value={provider} onChange={(event) => { const value = event.target.value; setProvider(value); setPage(0); updateQuery({ provider: value === "all" ? null : value }); }} aria-label="Provider" className="h-8 w-28 rounded-md border border-rule bg-paper px-2 text-[10px]"><option value="all">All sources</option>{providers.map((name) => <option key={name} value={name}>{name}</option>)}</select>
          <select name="workspace" value={workspace} onChange={(event) => { chooseWorkspace(event.target.value); }} aria-label="Workspace" className="h-8 w-40 rounded-md border border-rule bg-paper px-2 text-[10px] xl:hidden"><option value="all">All workspaces</option>{workspaces.map((item) => <option key={item.key} value={item.key}>{item.label}</option>)}</select>
          <select name="sort" value={sort} onChange={(event) => { setSort(event.target.value as SortKey); setPage(0); }} aria-label="Sort sessions" className="h-8 w-24 rounded-md border border-rule bg-paper px-2 text-[10px]">{SORTS.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}</select>
        </div>

        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-rule px-3 py-1.5 text-[10px] text-muted">
          <span><span className="font-mono tabular text-ink">{sessions.length}</span> sessions</span>
          <span><span className="font-mono tabular text-ink">{workspaces.length}</span> workspaces</span>
          <span><span className="font-mono tabular text-ink">{providers.length}</span> sources</span>
          <span className="inline-flex items-center gap-1"><Bot className="h-3 w-3" /><span className="font-mono tabular text-ink">{cloudReady}</span> in cloud</span>
          {activeFilters.length > 0 ? (
            <span className="flex flex-wrap items-center gap-1">
              {activeFilters.map((filter) => (
                <button key={filter.key} onClick={filter.clear} className="inline-flex items-center gap-1 rounded-sm border border-rule px-1.5 py-0.5 text-[10px] text-muted hover:text-ink">
                  {filter.label}<X className="h-2.5 w-2.5" />
                </button>
              ))}
            </span>
          ) : null}
        </div>

        {all.isLoading || (query && search.isLoading) ? <Skeleton className="m-3 h-96" /> : all.isError || search.isError ? (
          <div className="p-6 text-xs text-muted">Could not load sessions.</div>
        ) : (
          <>
            <div className="scroll-pane min-h-0 flex-1 overflow-y-auto">
              <SessionTable sessions={visibleSessions} empty={query ? "No matching sessions" : "No sessions"} />
              {sessions.length === 0 && activeFilters.length > 0 ? (
                <div className="flex items-center justify-between border-t border-rule px-3 py-2 text-[11px] text-muted">
                  <span>No sessions match these filters.</span>
                  <Button size="sm" variant="outline" onClick={() => { setWorkspace("all"); setProvider("all"); setDraft(""); setQuery(""); setPage(0); updateQuery({ workspace: null, provider: null, q: null }); }}>Clear filters</Button>
                </div>
              ) : null}
            </div>
            {sessions.length > SESSION_PAGE_SIZE ? (
              <div className="flex items-center justify-between border-t border-rule px-3 py-2">
                <span className="font-mono text-[10px] text-muted">{currentPage + 1} / {pageCount} ({sessions.length} sessions, {SESSION_PAGE_SIZE} per page)</span>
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
