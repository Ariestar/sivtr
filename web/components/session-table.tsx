import Link from "next/link";
import { ArrowUpRight, FileStack, Star } from "lucide-react";
import { StatusStamp } from "@/components/status-stamp";
import { Button } from "@/components/ui/button";
import { durationLabel, tokenLabel, workspaceLabel } from "@/lib/utils";
import type { Session } from "@/lib/types";

export function SessionTable({
  sessions,
  limit,
  empty,
  onRestore,
  restoringId,
}: {
  sessions: Session[];
  limit?: number;
  empty?: string;
  onRestore?: (session: Session) => void;
  restoringId?: string | null;
}) {
  const rows = limit ? sessions.slice(0, limit) : sessions;
  if (rows.length === 0) {
    return <div className="flex h-36 items-center justify-center gap-2 text-xs text-muted"><FileStack className="h-4 w-4" />{empty ?? ""}</div>;
  }
  return (
    <div className="overflow-clip">
      <div className="sticky top-0 z-10 hidden grid-cols-[92px_minmax(0,1fr)_minmax(120px,.6fr)_68px_44px_56px_60px_56px_76px_18px] gap-2 border-b border-rule bg-card px-3 py-2 text-[10px] text-muted lg:grid">
        <span>ID</span><span>Session</span><span>Workspace</span><span>Source</span><span>Records</span><span>Duration</span><span>Tokens</span><span title="BOTH: local and cloud. BOTH*: local changes pending. LOCAL: local only. N/A: cloud state unknown">Cloud</span><span>Updated</span><span />
      </div>
      {rows.map((session) => {
        const archivedOrTrashed =
          session.libraryState === "archived" || session.libraryState === "trashed";
        const restorable = Boolean(onRestore) && archivedOrTrashed;
        return (
          <div key={session.id} className="console-row flex items-center border-b border-rule/70 last:border-b-0 hover:bg-surface focus-within:bg-surface">
            <Link
              href={`/sessions/${encodeURIComponent(session.id)}`}
              className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-start gap-2 px-3 py-2.5 focus-visible:bg-surface focus-visible:outline-none lg:grid-cols-[92px_minmax(0,1fr)_minmax(120px,.6fr)_68px_44px_56px_60px_56px_76px_18px] lg:items-center lg:gap-2"
            >
              <span className="hidden font-mono text-[10px] text-muted lg:block">{session.callNumber}</span>
              <span className="min-w-0">
                <span className="flex items-start gap-1.5">
                  {session.starred ? <Star className="mt-0.5 h-3 w-3 shrink-0 text-ink" aria-hidden="true" /> : null}
                  <span className="clamp-2 block text-xs font-medium text-ink">{session.title}</span>
                  {archivedOrTrashed ? (
                    <span className="shrink-0 rounded-sm border border-rule px-1 py-0.5 font-mono text-[9px] uppercase text-muted">{session.libraryState}</span>
                  ) : null}
                  {session.starred ? <span className="sr-only">Starred</span> : null}
                </span>
                <span className="mt-0.5 block truncate font-mono text-[10px] text-muted lg:hidden">
                  {session.callNumber}, {session.provider}, {session.records} {session.records === 1 ? "record" : "records"}{session.duration !== "—" ? `, ${durationLabel(session.duration)}` : ""}
                </span>
              </span>
              <span className="hidden truncate font-mono text-[10px] text-muted lg:block" title={session.workspace}>{workspaceLabel(session.workspace)}</span>
              <span className="hidden font-mono text-[10px] text-muted lg:block">{session.provider}</span>
              <span className="hidden font-mono text-[10px] tabular text-muted lg:block">{session.records}</span>
              <span className="hidden font-mono text-[10px] tabular text-muted lg:block">{durationLabel(session.duration)}</span>
              <span className="hidden font-mono text-[10px] tabular text-muted lg:block" title={session.inputTokens + session.outputTokens + session.cacheReadTokens > 0 ? `${session.inputTokens} input, ${session.outputTokens} output, ${session.cacheReadTokens} cache read` : "No token usage recorded"}>{tokenLabel(session.inputTokens + session.outputTokens + session.cacheReadTokens)}</span>
              <span className="justify-self-end lg:justify-self-start"><StatusStamp state={session.state} /></span>
              <span className="hidden font-mono text-[10px] text-muted lg:block">{session.updatedAt}</span>
              <ArrowUpRight className="hidden h-3.5 w-3.5 justify-self-end text-muted lg:block" />
            </Link>
            {restorable ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="mr-3 shrink-0"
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
