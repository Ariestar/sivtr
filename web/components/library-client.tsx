"use client";

import { useState } from "react";
import { useSearchParams } from "next/navigation";
import { useQuery } from "@tanstack/react-query";
import { Bot, FileStack, FolderGit2, Search } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { SessionTable } from "@/components/session-table";
import type { Session } from "@/lib/types";

export function LibraryClient() {
  const params = useSearchParams();
  const [draft, setDraft] = useState(params.get("q") ?? "");
  const [query, setQuery] = useState(params.get("q") ?? "");
  const [workspace, setWorkspace] = useState("all");
  const [provider, setProvider] = useState("all");

  const all = useQuery<{ sessions: Session[] }>({
    queryKey: ["library-sessions"],
    queryFn: async () => (await fetch("/api/sessions")).json(),
  });
  const search = useQuery<{ matches: Session[] }>({
    queryKey: ["library-search", query],
    queryFn: async () => (await fetch(`/api/search?q=${encodeURIComponent(query)}`)).json(),
    enabled: query.trim().length > 0,
  });

  const base = query.trim() ? search.data?.matches ?? [] : all.data?.sessions ?? [];
  const workspaces = [...new Map(
    (all.data?.sessions ?? []).map((session) => [
      session.workspace,
      { key: session.workspace, count: (all.data?.sessions ?? []).filter((item) => item.workspace === session.workspace).length },
    ]),
  ).values()].sort((left, right) => right.count - left.count);
  const sessions = base.filter((session) =>
    (workspace === "all" || session.workspace === workspace) &&
    (provider === "all" || session.provider === provider),
  );

  return (
    <div className="grid grid-cols-1 border border-rule bg-card xl:grid-cols-[200px_minmax(0,1fr)]">
      <aside className="hidden min-h-0 flex-col border-r border-rule xl:flex">
        <div className="flex h-10 items-center justify-between border-b border-rule px-3"><FolderGit2 className="h-3.5 w-3.5 text-muted" /><span className="font-mono text-[9px] text-muted">{workspaces.length}</span></div>
        <div className="scroll-pane flex-1 overflow-y-auto p-2">
          <button onClick={() => setWorkspace("all")} className={`flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[11px] ${workspace === "all" ? "bg-surface text-ink" : "text-muted hover:bg-surface hover:text-ink"}`}><FileStack className="h-3.5 w-3.5" /><span className="truncate">All</span><span className="ml-auto font-mono text-[10px]">{all.data?.sessions.length ?? 0}</span></button>
          {workspaces.map((item) => (
            <button key={item.key} onClick={() => setWorkspace(item.key)} className={`flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[11px] ${workspace === item.key ? "bg-surface text-ink" : "text-muted hover:bg-surface hover:text-ink"}`}><FolderGit2 className="h-3.5 w-3.5" /><span className="truncate">{item.key.split(/[\\/]/).filter(Boolean).slice(-1)[0] || item.key}</span><span className="ml-auto font-mono text-[10px]">{item.count}</span></button>
          ))}
        </div>
      </aside>

      <section className="min-w-0">
        <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
          <form className="flex min-w-0 flex-1 items-center gap-1" onSubmit={(event) => { event.preventDefault(); setQuery(draft); }}>
            <div className="relative min-w-0 flex-1"><Search className="pointer-events-none absolute left-2 top-2 h-3.5 w-3.5 text-muted" /><Input value={draft} onChange={(event) => setDraft(event.target.value)} placeholder="Search all sessions" className="h-8 pl-8 text-xs" /></div>
            <button type="submit" className="grid h-8 w-8 place-items-center rounded-md bg-accent text-accent-ink" aria-label="Search"><Search className="h-3.5 w-3.5" /></button>
          </form>
          <select value={provider} onChange={(event) => setProvider(event.target.value)} aria-label="Provider" className="h-8 w-24 rounded-md border border-rule bg-card px-2 font-mono text-[10px]"><option value="all">ALL SOURCES</option>{[...new Set((all.data?.sessions ?? []).map((session) => session.provider))].sort().map((name) => <option key={name} value={name}>{name}</option>)}</select>
          <select value={workspace} onChange={(event) => setWorkspace(event.target.value)} aria-label="Workspace" className="h-8 w-28 rounded-md border border-rule bg-card px-2 font-mono text-[10px] xl:hidden"><option value="all">ALL WORKSPACES</option>{workspaces.map((item) => <option key={item.key} value={item.key}>{item.key.split(/[\\/]/).filter(Boolean).slice(-1)[0] || item.key}</option>)}</select>
          <span className="ml-auto flex items-center gap-1 font-mono text-[10px] text-muted"><Bot className="h-3 w-3" />{sessions.length}</span>
        </div>
        {all.isLoading || (query && search.isLoading) ? <Skeleton className="m-3 h-96" /> : all.isError || search.isError ? (
          <div className="p-6 text-xs text-muted">Could not load sessions.</div>
        ) : (
          <SessionTable sessions={sessions} empty={query ? "No matching sessions" : "No sessions"} />
        )}
      </section>
    </div>
  );
}
