import type { ReactNode } from "react";
import Link from "next/link";
import { ArrowUpRight, FileStack, Star } from "lucide-react";
import { StatusStamp } from "@/components/status-stamp";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { durationLabel, tokenLabel, workspaceLabel } from "@/lib/utils";
import type { Session } from "@/lib/types";

function updatedLabel(value: string) {
  const match = /^\d{4}-(.+)$/.exec(value);
  return match ? match[1] : value;
}

const fullColumns =
  "lg:grid-cols-[88px_minmax(0,1fr)_minmax(84px,.5fr)_64px_48px_56px_48px_60px_86px_14px]";
const headerLabel = "font-mono text-[10px] uppercase tracking-[0.04em] text-muted";
const cellMeta = "font-mono text-[11px] tabular text-muted";
const compactColumns = "sm:grid-cols-[88px_minmax(0,1fr)_auto_14px]";

function LibraryStateChip({ state }: { state: Session["libraryState"] }) {
  return (
    <span className="inline-flex shrink-0 items-center rounded-sm border border-rule bg-surface px-1.5 py-0.5 font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-muted">
      {state}
    </span>
  );
}

export function SessionTable({
  sessions,
  limit,
  compact = false,
  emptyTitle,
  emptyDescription,
  emptyAction,
  onRestore,
  restoringId,
}: {
  sessions: Session[];
  limit?: number;
  compact?: boolean;
  emptyTitle?: string;
  emptyDescription?: string;
  emptyAction?: ReactNode;
  onRestore?: (session: Session) => void;
  restoringId?: string | null;
}) {
  const rows = limit ? sessions.slice(0, limit) : sessions;
  if (rows.length === 0) {
    return (
      <EmptyState
        icon={FileStack}
        title={emptyTitle ?? "No sessions"}
        description={emptyDescription}
        action={emptyAction}
        className="py-12"
      />
    );
  }

  if (compact) {
    return (
      <div className="overflow-clip">
        <div className={`sticky top-0 z-10 hidden items-center gap-3 border-b border-rule bg-card px-4 py-2 sm:grid ${compactColumns}`}>
          <span className={headerLabel}>ID</span>
          <span className={headerLabel}>Session</span>
          <span className={headerLabel}>Cloud</span>
          <span />
        </div>
        {rows.map((session) => {
          const archivedOrTrashed = session.libraryState === "archived" || session.libraryState === "trashed";
          return (
            <div key={session.id} className="console-row border-b border-rule/70 last:border-b-0 hover:bg-surface focus-within:bg-surface">
              <Link
                href={`/sessions/${encodeURIComponent(session.id)}`}
                className={`grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-start gap-2 px-4 py-2.5 focus-visible:bg-surface focus-visible:outline-none sm:items-center sm:gap-3 ${compactColumns}`}
              >
                <span className="hidden whitespace-nowrap font-mono text-[11px] tabular text-muted sm:block">{session.callNumber}</span>
                <span className="min-w-0">
                  <span className="flex items-start gap-1.5">
                    {session.starred ? <Star className="mt-0.5 h-3 w-3 shrink-0 text-ink" aria-hidden="true" /> : null}
                    <span className="clamp-2 block text-[13px] font-medium leading-5 text-ink">{session.title}</span>
                    {archivedOrTrashed ? <LibraryStateChip state={session.libraryState} /> : null}
                    {session.starred ? <span className="sr-only">Starred</span> : null}
                  </span>
                  <span className="mt-0.5 block truncate font-mono text-[11px] text-muted">
                    <span className="sm:hidden">{session.callNumber} · </span>
                    {session.provider} · {workspaceLabel(session.workspace)} · {session.records} {session.records === 1 ? "record" : "records"}
                  </span>
                </span>
                <span className="justify-self-end sm:justify-self-start"><StatusStamp state={session.state} /></span>
                <ArrowUpRight className="hidden h-3.5 w-3.5 justify-self-end text-muted sm:block" aria-hidden="true" />
              </Link>
            </div>
          );
        })}
      </div>
    );
  }

  return (
    <div className="overflow-clip">
      <div className={`sticky top-0 z-10 hidden items-center gap-x-2 border-b border-rule bg-card px-4 py-2 lg:grid ${fullColumns}`}>
        <span className={headerLabel}>ID</span>
        <span className={headerLabel}>Session</span>
        <span className={headerLabel}>Workspace</span>
        <span className={headerLabel}>Source</span>
        <span className={headerLabel}>Records</span>
        <span className={headerLabel}>Duration</span>
        <span className={headerLabel}>Tokens</span>
        <span className={headerLabel} title="BOTH: local and cloud. BOTH*: local changes pending. LOCAL: local only. N/A: cloud state unknown">Cloud</span>
        <span className={headerLabel}>Updated</span>
        <span />
      </div>
      {rows.map((session) => {
        const archivedOrTrashed =
          session.libraryState === "archived" || session.libraryState === "trashed";
        const restorable = Boolean(onRestore) && archivedOrTrashed;
        const totalTokens = session.inputTokens + session.outputTokens + session.cacheReadTokens;
        return (
          <div key={session.id} className="console-row flex items-center border-b border-rule/70 last:border-b-0 hover:bg-surface focus-within:bg-surface">
            <Link
              href={`/sessions/${encodeURIComponent(session.id)}`}
              className={`grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-start gap-2 px-4 py-2.5 focus-visible:bg-surface focus-visible:outline-none lg:items-center lg:gap-x-2 ${fullColumns}`}
            >
              <span className="hidden whitespace-nowrap font-mono text-[11px] tabular text-muted lg:block">{session.callNumber}</span>
              <span className="min-w-0">
                <span className="flex items-start gap-1.5">
                  {session.starred ? <Star className="mt-0.5 h-3 w-3 shrink-0 text-ink" aria-hidden="true" /> : null}
                  <span className="clamp-2 block text-[13px] font-medium leading-5 text-ink">{session.title}</span>
                  {archivedOrTrashed ? <LibraryStateChip state={session.libraryState} /> : null}
                  {session.starred ? <span className="sr-only">Starred</span> : null}
                </span>
                <span className="mt-1 block truncate font-mono text-[11px] text-muted lg:hidden">
                  {session.callNumber}, {session.provider}, {session.records} {session.records === 1 ? "record" : "records"}{session.duration !== "—" ? `, ${durationLabel(session.duration)}` : ""}
                </span>
              </span>
              <span className="hidden truncate font-mono text-[11px] text-muted lg:block" title={session.workspace}>{workspaceLabel(session.workspace)}</span>
              <span className="hidden truncate font-mono text-[11px] text-muted lg:block" title={session.provider}>{session.provider}</span>
              <span className={`hidden lg:block ${cellMeta}`}>{session.records}</span>
              <span className={`hidden lg:block ${cellMeta}`}>{durationLabel(session.duration)}</span>
              <span
                className={`hidden lg:block ${cellMeta} ${totalTokens > 0 ? "text-ink" : ""}`}
                title={totalTokens > 0 ? `${session.inputTokens} input, ${session.outputTokens} output, ${session.cacheReadTokens} cache read` : "No token usage recorded"}
              >
                {tokenLabel(totalTokens)}
              </span>
              <span className="justify-self-end lg:justify-self-start"><StatusStamp state={session.state} /></span>
              <span className={`hidden whitespace-nowrap lg:block ${cellMeta}`} title={session.updatedAt}>{updatedLabel(session.updatedAt)}</span>
              <ArrowUpRight className="hidden h-3.5 w-3.5 justify-self-end text-muted lg:block" aria-hidden="true" />
            </Link>
            {restorable ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="mr-4 shrink-0"
                disabled={restoringId === session.id}
                aria-label={`Restore ${session.title}`}
                onClick={() => onRestore?.(session)}
              >
                {restoringId === session.id ? "Restoring…" : "Restore"}
              </Button>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}
