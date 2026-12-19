"use client";

import Link from "next/link";
import { useQuery } from "@tanstack/react-query";
import { Clapperboard, Database, LibraryBig, RefreshCw, ShieldCheck } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Panel, PanelBody, PanelHeader } from "@/components/ui/panel";
import { Skeleton } from "@/components/ui/skeleton";
import { fetchJson } from "@/lib/utils";
import type { SessionPage } from "@/lib/sivtr";

const WORKFLOW = [
  {
    step: "01",
    title: "Choose a session",
    description: "Pick a recent session below or browse the library to capture its local history.",
  },
  {
    step: "02",
    title: "Edit, branch, or compose",
    description: "Keep, exclude, reorder, mask fields, compare branches, or place sessions side by side.",
  },
  {
    step: "03",
    title: "Save or distribute",
    description: "Save a named version locally, prepare a frozen cloud upload, or build a fixed share snapshot.",
  },
];

export function StudioLanding() {
  const recent = useQuery<SessionPage>({
    queryKey: ["studio-recent-sessions"],
    queryFn: () => fetchJson<SessionPage>("/api/sessions?sort=recent&limit=12"),
    staleTime: 30_000,
  });
  const sessions = recent.data?.sessions ?? [];

  return (
    <div className="space-y-4">
      <Panel>
        <PanelHeader icon={Clapperboard} title="Session Studio" meta="local workspace" />
        <PanelBody className="space-y-4 p-4">
          <p className="max-w-2xl text-[13px] leading-5 text-muted">
            Turn any captured session into a local working draft. Shape it for Branch, Cloud, or Share without changing
            the original capture — editing stays local, and no provider is launched.
          </p>
          <ol className="grid grid-cols-1 divide-y divide-rule border-y border-rule sm:grid-cols-3 sm:divide-x sm:divide-y-0">
            {WORKFLOW.map((entry) => (
              <li key={entry.step} className="min-w-0 px-3 py-3 first:pl-0 last:pr-0">
                <div className="font-mono text-[11px] tabular text-muted">{entry.step}</div>
                <div className="mt-0.5 text-[13px] font-medium text-ink">{entry.title}</div>
                <p className="mt-0.5 text-[11px] leading-5 text-muted">{entry.description}</p>
              </li>
            ))}
          </ol>
          <p className="flex items-center gap-1.5 text-[11px] leading-5 text-muted">
            <ShieldCheck className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            Local editing only · captured sources stay unchanged · no provider launch or automatic upload.
          </p>
        </PanelBody>
      </Panel>

      <Panel>
        <PanelHeader
          icon={Database}
          title="Recent sessions"
          meta={recent.data ? `${recent.data.total} total` : undefined}
          actions={
            <Button asChild variant="outline" size="sm">
              <Link href="/library">Browse library</Link>
            </Button>
          }
        />
        {recent.isLoading ? (
          <div className="divide-y divide-rule" aria-label="Loading recent sessions">
            {[0, 1, 2, 3].map((row) => (
              <div key={row} className="flex items-center gap-4 px-4 py-3">
                <div className="min-w-0 flex-1 space-y-1.5">
                  <Skeleton className="h-3.5 w-1/2" />
                  <Skeleton className="h-2.5 w-1/3" />
                </div>
                <Skeleton className="h-7 w-28" />
              </div>
            ))}
          </div>
        ) : recent.isError ? (
          <div role="alert" className="flex flex-wrap items-center gap-3 px-4 py-6">
            <p className="min-w-0 flex-1 text-xs text-danger">
              {recent.error instanceof Error && recent.error.message
                ? recent.error.message
                : "Could not load recent sessions."}
            </p>
            <Button size="sm" variant="outline" onClick={() => void recent.refetch()}>
              <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" /> Retry
            </Button>
          </div>
        ) : sessions.length === 0 ? (
          <EmptyState
            icon={LibraryBig}
            title="No sessions yet"
            description="Capture terminal or agent sessions, then return here to open one in Studio."
            action={
              <Button asChild variant="outline" size="sm">
                <Link href="/library">Browse library</Link>
              </Button>
            }
          />
        ) : (
          <ul className="divide-y divide-rule">
            {sessions.map((session) => (
              <li key={session.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3 hover:bg-surface/60">
                <div className="min-w-0 flex-1">
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="truncate text-[13px] font-medium text-ink" title={session.title || session.id}>
                      {session.title || session.id}
                    </span>
                    <Badge>{session.provider}</Badge>
                  </div>
                  <div className="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-[11px] text-muted">
                    <span className="truncate" title={session.id}>{session.id}</span>
                    <span aria-hidden="true">·</span>
                    <span className="tabular">{session.records} records</span>
                    {session.updatedAt ? (
                      <>
                        <span aria-hidden="true">·</span>
                        <span className="tabular">{session.updatedAt.slice(0, 10)}</span>
                      </>
                    ) : null}
                  </div>
                </div>
                <Button asChild variant="outline" size="sm">
                  <Link
                    href={`/studio?source=${encodeURIComponent(session.id)}`}
                    title={`Open ${session.title || session.id} in Studio`}
                  >
                    Open in Studio
                  </Link>
                </Button>
              </li>
            ))}
          </ul>
        )}
      </Panel>
    </div>
  );
}
