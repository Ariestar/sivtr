import Link from "next/link";
import { ArrowUpRight, FileStack } from "lucide-react";
import { StatusStamp } from "@/components/status-stamp";
import { tokenLabel, workspaceLabel } from "@/lib/utils";
import type { Session } from "@/lib/types";

export function SessionTable({ sessions, limit, empty }: { sessions: Session[]; limit?: number; empty?: string }) {
  const rows = limit ? sessions.slice(0, limit) : sessions;
  if (rows.length === 0) {
    return <div className="flex h-36 items-center justify-center gap-2 text-xs text-muted"><FileStack className="h-4 w-4" />{empty ?? ""}</div>;
  }
  return (
    <div className="overflow-hidden">
      <div className="hidden grid-cols-[92px_minmax(0,1fr)_minmax(120px,.6fr)_68px_54px_64px_76px_54px_18px] gap-2 border-b border-rule px-3 py-2 font-mono text-[10px] uppercase tracking-[0.07em] text-muted lg:grid">
        <span>ID</span><span>Session</span><span>Workspace</span><span>Source</span><span>N</span><span>Tokens</span><span title="BOTH: local and cloud · BOTH*: local changes pending · LOCAL: local only · N/A: cloud state unknown">Cloud</span><span>Updated</span><span />
      </div>
      {rows.map((session) => (
        <Link
          key={session.id}
          href={`/sessions/${encodeURIComponent(session.id)}`}
          className="console-row grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2 border-b border-rule/70 px-3 py-2.5 last:border-b-0 hover:bg-surface focus-visible:bg-surface focus-visible:outline-none lg:grid-cols-[92px_minmax(0,1fr)_minmax(120px,.6fr)_68px_54px_64px_76px_54px_18px] lg:items-center lg:gap-2"
        >
          <span className="hidden font-mono text-[10px] text-muted lg:block">{session.callNumber}</span>
          <span className="min-w-0">
            <span className="clamp-2 block text-xs font-medium text-ink">{session.title}</span>
            <span className="mt-0.5 block truncate font-mono text-[10px] text-muted lg:hidden">
              {session.callNumber} · {session.provider} · {session.records} {session.records === 1 ? "record" : "records"}
            </span>
          </span>
          <span className="hidden truncate font-mono text-[10px] text-muted lg:block" title={session.workspace}>{workspaceLabel(session.workspace)}</span>
          <span className="hidden font-mono text-[10px] text-muted lg:block">{session.provider}</span>
          <span className="hidden font-mono text-[10px] tabular text-muted lg:block">{session.records}</span>
          <span className="hidden font-mono text-[10px] tabular text-muted lg:block" title={session.inputTokens + session.outputTokens + session.cacheReadTokens > 0 ? `${session.inputTokens} input · ${session.outputTokens} output · ${session.cacheReadTokens} cache read` : "No token usage recorded"}>{tokenLabel(session.inputTokens + session.outputTokens + session.cacheReadTokens)}</span>
          <span className="justify-self-end lg:justify-self-start"><StatusStamp state={session.state} /></span>
          <span className="hidden font-mono text-[10px] text-muted lg:block">{session.updatedAt}</span>
          <ArrowUpRight className="hidden h-3.5 w-3.5 justify-self-end text-muted lg:block" />
        </Link>
      ))}
    </div>
  );
}
