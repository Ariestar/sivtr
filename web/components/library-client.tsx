"use client";

import { useMemo, useState } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Bot, ChevronLeft, ChevronRight, FileStack, FolderGit2, Search, X } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { Select } from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { SessionTable } from "@/components/session-table";
import { cloudStateIndex, sessionCloudState } from "@/lib/session-state";
import { restoreLibrarySessions } from "@/lib/studio";
import { fetchJson, workspaceKey, workspaceLabel } from "@/lib/utils";
import type { CloudEnrichment, CloudStatus, Session } from "@/lib/types";
import type { SessionPage, SessionStateFilter } from "@/lib/sivtr";

const SESSION_PAGE_SIZE = 50;
const WORKSPACE_PAGE_SIZE = 20;

type SortKey = "recent" | "title" | "records" | "tokens";

const SORTS: { value: SortKey; label: string }[] = [
  { value: "recent", label: "Recent" },
  { value: "title", label: "Title" },
  { value: "records", label: "Records" },
  { value: "tokens", label: "Tokens" },
];

const STATES: { value: SessionStateFilter; label: string }[] = [
  { value: "active", label: "Active" },
  { value: "archived", label: "Archived" },
  { value: "trashed", label: "Trashed" },
  { value: "all", label: "All states" },
];

function stateFromParam(value: string | null): SessionStateFilter {
  return value === "archived" || value === "trashed" || value === "all" ? value : "active";
}

export function LibraryClient() {
  const params = useSearchParams();
  const router = useRouter();
  const queryClient = useQueryClient();
  const [draft, setDraft] = useState(params.get("q") ?? "");
  const [query, setQuery] = useState(params.get("q") ?? "");
  const [workspace, setWorkspace] = useState(params.get("workspace") ? workspaceKey(params.get("workspace") as string) : "all");
  const [provider, setProvider] = useState(params.get("provider") ?? "all");
  const [state, setState] = useState<SessionStateFilter>(stateFromParam(params.get("state")));
  const [workspaceFilter, setWorkspaceFilter] = useState("");
  const [workspacePage, setWorkspacePage] = useState(0);
  const [sort, setSort] = useState<SortKey>("recent");
  const [page, setPage] = useState(0);

  const pageQuery = useQuery<SessionPage>({
    queryKey: ["library-sessions", query, workspace, provider, state, sort, page],
    queryFn: () => {
      const search = new URLSearchParams();
      if (query.trim()) search.set("q", query.trim());
      if (workspace !== "all") search.set("workspace", workspace);
      if (provider !== "all") search.set("provider", provider);
      if (state !== "active") search.set("state", state);
      search.set("sort", sort);
      search.set("offset", String(page * SESSION_PAGE_SIZE));
      search.set("limit", String(SESSION_PAGE_SIZE));
      return fetchJson<SessionPage>(`/api/sessions?${search.toString()}`);
    },
    staleTime: 30_000,
  });
  const restore = useMutation({
    mutationFn: (session: Session) => restoreLibrarySessions([session.id]),
    onSuccess: (_result, session) => {
      toast.success(`Restored ${session.title}`);
      queryClient.invalidateQueries({ queryKey: ["library-sessions"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Restore failed"),
  });
  const cloud = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    staleTime: 60_000,
  });

  const enrichment = useMemo<CloudEnrichment | undefined>(() => {
    if (cloud.data) return { status: cloud.data.cloudStatus, available: true };
    if (cloud.isError) return { status: null, available: false };
    return undefined;
  }, [cloud.data, cloud.isError]);
  const stateIndex = useMemo(() => cloudStateIndex(enrichment), [enrichment]);
  const workspaces = useMemo(
    () =>
      (pageQuery.data?.workspaces ?? []).map((facet) => ({
        key: facet.key,
        label: workspaceLabel(facet.key),
        count: facet.sessions,
      })),
    [pageQuery.data?.workspaces],
  );
  const providers = useMemo(
    () => (pageQuery.data?.providers ?? []).map((facet) => facet.key),
    [pageQuery.data?.providers],
  );
  const sessions = useMemo(
    () => (pageQuery.data?.sessions ?? []).map((session) => ({ ...session, state: sessionCloudState(session.id, stateIndex) })),
    [pageQuery.data?.sessions, stateIndex],
  );
  const total = pageQuery.data?.total ?? 0;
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
  const pageCount = Math.max(1, Math.ceil(total / SESSION_PAGE_SIZE));
  const currentPage = Math.min(page, pageCount - 1);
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
    state !== "active" ? { key: "state", label: STATES.find((item) => item.value === state)?.label ?? state, clear: () => { setState("active"); setPage(0); updateQuery({ state: null }); } } : null,
    query.trim() ? { key: "query", label: `“${query.trim()}”`, clear: () => { setDraft(""); setQuery(""); setPage(0); updateQuery({ q: null }); } } : null,
  ].filter((item): item is { key: string; label: string; clear: () => void } => item !== null);
  const cloudReady = sessions.filter((session) => session.state === "synced").length;

  function chooseWorkspace(key: string) {
    setWorkspace(key);
    setPage(0);
    updateQuery({ workspace: key === "all" ? null : key });
  }

  function clearAllFilters() {
    setWorkspace("all");
    setProvider("all");
    setState("active");
    setDraft("");
    setQuery("");
    setPage(0);
    updateQuery({ workspace: null, provider: null, state: null, q: null });
  }

  return (
    <Panel className="grid grid-cols-1 xl:h-[calc(100vh-5rem)] xl:grid-cols-[240px_minmax(0,1fr)]">
      <aside className="hidden min-h-0 min-w-0 flex-col border-r border-rule xl:flex">
        <PanelHeader
          icon={FolderGit2}
          title="Workspaces"
          meta={filteredWorkspaces.length === workspaces.length ? workspaces.length : `${filteredWorkspaces.length}/${workspaces.length}`}
        />
        <div className="border-b border-rule p-2">
          <Input
            name="workspaceFilter"
            value={workspaceFilter}
            onChange={(event) => { setWorkspaceFilter(event.target.value); setWorkspacePage(0); }}
            placeholder="Filter workspaces"
            aria-label="Filter workspaces"
            className="h-7 text-xs"
          />
        </div>
        <div className="scroll-pane min-h-0 flex-1 overflow-y-auto p-2">
          <div className="space-y-0.5">
            <button
              type="button"
              onClick={() => chooseWorkspace("all")}
              className={`flex h-8 w-full items-center gap-2 rounded-md px-2 text-left text-xs transition-colors ${workspace === "all" ? "bg-surface text-ink shadow-[inset_2px_0_0_0_rgb(var(--accent))]" : "text-muted hover:bg-surface hover:text-ink"}`}
            >
              <FileStack className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <span className="truncate">All sessions</span>
              <span className="ml-auto shrink-0 font-mono text-[11px] tabular">{total}</span>
            </button>
            {visibleWorkspaces.map((item) => (
              <button
                key={item.key}
                type="button"
                title={item.label}
                onClick={() => chooseWorkspace(item.key)}
                className={`flex h-8 w-full items-center gap-2 rounded-md px-2 text-left text-xs transition-colors ${workspace === item.key ? "bg-surface text-ink shadow-[inset_2px_0_0_0_rgb(var(--accent))]" : "text-muted hover:bg-surface hover:text-ink"}`}
              >
                <FolderGit2 className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                <span className="truncate">{item.label}</span>
                <span className="ml-auto shrink-0 font-mono text-[11px] tabular">{item.count}</span>
              </button>
            ))}
          </div>
          {visibleWorkspaces.length === 0 ? <p className="px-2 py-4 text-xs text-muted">No workspace matches.</p> : null}
        </div>
        {workspacePageCount > 1 ? (
          <div className="flex items-center justify-between border-t border-rule px-2 py-1.5">
            <Button size="icon" variant="ghost" className="h-7 w-7" aria-label="Previous workspace page" title="Previous workspace page" disabled={currentWorkspacePage === 0} onClick={() => setWorkspacePage(currentWorkspacePage - 1)}><ChevronLeft className="h-3.5 w-3.5" /></Button>
            <span className="font-mono text-[11px] tabular text-muted">{currentWorkspacePage + 1} / {workspacePageCount}</span>
            <Button size="icon" variant="ghost" className="h-7 w-7" aria-label="Next workspace page" title="Next workspace page" disabled={currentWorkspacePage >= workspacePageCount - 1} onClick={() => setWorkspacePage(currentWorkspacePage + 1)}><ChevronRight className="h-3.5 w-3.5" /></Button>
          </div>
        ) : null}
      </aside>

      <div className="flex min-h-0 min-w-0 flex-col">
        <div className="border-b border-rule">
          <div className="flex flex-wrap items-center gap-2 px-4 py-2.5">
            <form
              className="flex min-w-[200px] flex-1 items-center gap-1.5"
              onSubmit={(event) => { event.preventDefault(); setPage(0); setQuery(draft); updateQuery({ q: draft.trim() || null }); }}
            >
              <div className="relative min-w-0 flex-1">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted" aria-hidden="true" />
                <Input name="q" value={draft} onChange={(event) => setDraft(event.target.value)} placeholder="Search titles and workspaces" aria-label="Search titles and workspaces" className="pl-8" />
              </div>
              <Button type="submit" variant="primary" size="icon" aria-label="Search" title="Search">
                <Search className="h-3.5 w-3.5" aria-hidden="true" />
              </Button>
            </form>
            <Select
              name="provider"
              value={provider}
              onChange={(event) => { const value = event.target.value; setProvider(value); setPage(0); updateQuery({ provider: value === "all" ? null : value }); }}
              aria-label="Provider"
              className="w-32"
            >
              <option value="all">All sources</option>
              {providers.map((name) => <option key={name} value={name}>{name}</option>)}
            </Select>
            <Select
              name="state"
              value={state}
              onChange={(event) => { const value = stateFromParam(event.target.value); setState(value); setPage(0); updateQuery({ state: value === "active" ? null : value }); }}
              aria-label="Library state"
              className="w-32"
            >
              {STATES.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
            </Select>
            <Select
              name="workspace"
              value={workspace}
              onChange={(event) => { chooseWorkspace(event.target.value); }}
              aria-label="Workspace"
              className="w-40 xl:hidden"
            >
              <option value="all">All workspaces</option>
              {workspaces.map((item) => <option key={item.key} value={item.key}>{item.label}</option>)}
            </Select>
            <Select
              name="sort"
              value={sort}
              onChange={(event) => { setSort(event.target.value as SortKey); setPage(0); }}
              aria-label="Sort sessions"
              className="w-28"
            >
              {SORTS.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
            </Select>
          </div>

          <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 border-t border-rule bg-surface/50 px-4 py-2 text-xs text-muted">
            <span><span className="font-mono text-[11px] tabular text-ink">{total}</span> sessions</span>
            <span><span className="font-mono text-[11px] tabular text-ink">{workspaces.length}</span> workspaces</span>
            <span><span className="font-mono text-[11px] tabular text-ink">{providers.length}</span> sources</span>
            <span className="inline-flex items-center gap-1"><Bot className="h-3.5 w-3.5" aria-hidden="true" /><span className="font-mono text-[11px] tabular text-ink">{cloudReady}</span> in cloud</span>
            {activeFilters.length > 0 ? (
              <span className="flex flex-wrap items-center gap-1.5">
                {activeFilters.map((filter) => (
                  <button
                    key={filter.key}
                    type="button"
                    onClick={filter.clear}
                    aria-label={`Remove filter ${filter.label}`}
                    className="inline-flex h-6 items-center gap-1 rounded-sm border border-rule bg-card px-1.5 font-mono text-[10px] uppercase tracking-[0.06em] text-muted hover:border-ink/30 hover:text-ink"
                  >
                    {filter.label}
                    <X className="h-3 w-3" aria-hidden="true" />
                  </button>
                ))}
              </span>
            ) : null}
          </div>
        </div>

        {pageQuery.isLoading ? (
          <div className="p-4"><Skeleton className="h-96 w-full" /></div>
        ) : pageQuery.isError ? (
          <EmptyState
            icon={FileStack}
            title="Could not load sessions"
            description="The session list could not be read from the local archive."
            action={<Button size="sm" variant="outline" onClick={() => void pageQuery.refetch()}>Retry</Button>}
          />
        ) : (
          <>
            <div className="scroll-pane min-h-0 flex-1 overflow-y-auto">
              <SessionTable
                sessions={sessions}
                emptyTitle={query ? "No matching sessions" : state === "active" ? "No sessions" : `No ${state} sessions`}
                emptyDescription={activeFilters.length > 0 ? "No sessions match the current filters." : "Captured terminal and agent sessions will appear here."}
                emptyAction={activeFilters.length > 0 ? <Button size="sm" variant="outline" onClick={clearAllFilters}>Clear filters</Button> : undefined}
                onRestore={(session) => restore.mutate(session)}
                restoringId={restore.isPending ? restore.variables?.id ?? null : null}
              />
            </div>
            {total > SESSION_PAGE_SIZE ? (
              <div className="flex items-center justify-between gap-3 border-t border-rule px-4 py-2.5">
                <span className="font-mono text-[11px] tabular text-muted">{currentPage + 1} / {pageCount} ({total} sessions, {SESSION_PAGE_SIZE} per page)</span>
                <div className="flex gap-1.5">
                  <Button size="sm" variant="outline" disabled={currentPage === 0} onClick={() => setPage(currentPage - 1)}>Previous</Button>
                  <Button size="sm" variant="outline" disabled={currentPage >= pageCount - 1} onClick={() => setPage(currentPage + 1)}>Next</Button>
                </div>
              </div>
            ) : null}
          </>
        )}
      </div>
    </Panel>
  );
}
