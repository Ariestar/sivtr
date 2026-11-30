import Link from "next/link";
import { Activity, ArrowUpRight, Bot, CalendarClock, Cloud, Database, FileStack, FolderGit2, RefreshCw, ShieldAlert, Timer } from "lucide-react";
import { SessionTable } from "@/components/session-table";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { sessionCloudState } from "@/lib/session-state";
import { getCloudEnrichment, getLibraryStats, getSessions } from "@/lib/sivtr";

export const dynamic = "force-dynamic";

const compact = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });

function formatDuration(ms: number) {
  const hours = Math.floor(ms / 3_600_000);
  if (hours >= 48) return `${Math.floor(hours / 24)}d`;
  if (hours > 0) return `${hours}h`;
  return `${Math.max(1, Math.round(ms / 60_000))}m`;
}

export default async function HomePage() {
  const [rows, stats, enrichment] = await Promise.all([getSessions(), getLibraryStats(), getCloudEnrichment()]);
  const sessions = rows.map((session) => ({ ...session, state: sessionCloudState(session.id, enrichment) }));
  const cloud = enrichment.status;
  const cloudBadge = !enrichment.available
    ? { variant: "warning" as const, label: "UNAVAILABLE" }
    : !cloud
      ? { variant: "default" as const, label: "OFFLINE" }
      : cloud.changed.length + cloud.missing.length > 0
        ? { variant: "warning" as const, label: `${cloud.changed.length + cloud.missing.length} ISSUES` }
        : { variant: "verified" as const, label: "CLEAN" };
  const workspaces = Object.entries(
    sessions.reduce<Record<string, { sessions: number; records: number }>>((acc, session) => {
      const key = session.workspace || "—";
      acc[key] ??= { sessions: 0, records: 0 };
      acc[key].sessions += 1;
      acc[key].records += session.records;
      return acc;
    }, {}),
  ).sort(([, left], [, right]) => right.sessions - left.sessions);
  const metrics = [
    { Icon: FileStack, label: "Sessions", value: compact.format(stats.sessions) },
    { Icon: Activity, label: "Records", value: compact.format(stats.records) },
    { Icon: FolderGit2, label: "Workspaces", value: compact.format(stats.workspaces) },
    { Icon: Bot, label: "Providers", value: compact.format(stats.providers.length) },
    { Icon: CalendarClock, label: "Active days", value: compact.format(stats.activeDays) },
    { Icon: Timer, label: "Duration", value: formatDuration(stats.totalDurationMs) },
    { Icon: ShieldAlert, label: "Findings", value: compact.format(stats.secretFindings) },
    { Icon: Activity, label: "Tokens", value: compact.format(stats.usage.inputTokens + stats.usage.outputTokens + stats.usage.cacheReadTokens) },
  ];
  return (
    <div className="space-y-3">
      <section className="grid grid-cols-2 border border-rule bg-card sm:grid-cols-4">
        {metrics.map(({ Icon, label, value }, index) => (
          <div key={label} className={`flex min-w-0 items-center gap-2 px-3 py-2.5 ${index > 0 ? "border-l border-rule" : ""}`}>
            <Icon className="h-3.5 w-3.5 shrink-0 text-muted" />
            <div className="min-w-0"><div className="truncate font-mono text-xs tabular text-ink">{value}</div><div className="truncate font-mono text-[9px] text-muted">{label}</div></div>
          </div>
        ))}
      </section>

      <div className="grid grid-cols-1 gap-3 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1fr)]">
        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center justify-between border-b border-rule px-3">
            <div className="flex items-center gap-2"><Cloud className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Sync</h2></div>
            <Badge variant={cloudBadge.variant}>{cloudBadge.label}</Badge>
          </div>
          <div className="divide-y divide-rule">
            <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Remote</span><span className="truncate font-mono">{cloud?.remote?.split("/").filter(Boolean).slice(-1)[0] ?? "—"}</span></div>
            <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Generation</span><span className="font-mono">{cloud?.generation ?? "—"}</span></div>
            <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Changed</span><span className="font-mono">{cloud?.changed.length ?? 0}</span></div>
            <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Missing</span><span className="font-mono">{cloud?.missing.length ?? 0}</span></div>
          </div>
          <div className="p-2"><Button asChild variant="outline" className="w-full"><Link href="/cloud"><RefreshCw className="h-3.5 w-3.5" /> Open cloud</Link></Button></div>
        </section>

        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center justify-between border-b border-rule px-3">
            <div className="flex items-center gap-2"><Bot className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Providers</h2></div>
            <span className="font-mono text-[10px] text-muted">{stats.providers.length}</span>
          </div>
          <div className="divide-y divide-rule">
            {stats.providers.slice(0, 7).map((provider) => (
              <div key={provider.key} className="grid grid-cols-[minmax(0,1fr)_56px_56px] items-center gap-2 px-3 py-2 text-[11px]">
                <span className="truncate font-mono">{provider.key}</span><span className="text-right font-mono tabular">{compact.format(provider.sessions)}</span><span className="text-right font-mono text-[10px] text-muted">{compact.format(provider.records)}</span>
              </div>
            ))}
          </div>
        </section>

        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center justify-between border-b border-rule px-3">
            <div className="flex items-center gap-2"><FolderGit2 className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Workspaces</h2></div>
            <Link href="/library" className="text-muted hover:text-ink" aria-label="Open library"><ArrowUpRight className="h-3.5 w-3.5" /></Link>
          </div>
          <div className="divide-y divide-rule">
            {workspaces.slice(0, 7).map(([workspace, value]) => (
              <div key={workspace} className="grid grid-cols-[minmax(0,1fr)_56px] items-center gap-2 px-3 py-2 text-[11px]">
                <span className="truncate font-mono">{workspace.split(/[\\/]/).filter(Boolean).slice(-1)[0] || "—"}</span><span className="text-right font-mono tabular">{compact.format(value.sessions)}</span>
              </div>
            ))}
          </div>
        </section>
      </div>

      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center justify-between border-b border-rule px-3">
          <div className="flex items-center gap-2"><Database className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Recent sessions</h2></div>
          <Link href="/library" className="flex items-center gap-1 font-mono text-[10px] text-muted hover:text-ink">Open library <ArrowUpRight className="h-3 w-3" /></Link>
        </div>
        <SessionTable sessions={sessions.slice(0, 7)} />
      </section>

    </div>
  );
}
