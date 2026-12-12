import { Suspense } from "react";
import Link from "next/link";
import { Activity, ArrowUpRight, Bot, CalendarClock, Database, FileStack, FolderGit2, ShieldAlert, Star, Timer } from "lucide-react";
import { OverviewSessions } from "@/components/overview-sessions";
import { SyncPanel, SyncPanelFallback } from "@/components/sync-panel";
import { getCloudEnrichment, getLibraryStats, getSessionPage } from "@/lib/sivtr";
import { sessionTime, workspaceKey, workspaceLabel } from "@/lib/utils";

export const dynamic = "force-dynamic";

const compact = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });

function formatDuration(ms: number) {
  const hours = Math.floor(ms / 3_600_000);
  if (hours >= 48) return `${Math.floor(hours / 24)}d`;
  if (hours > 0) return `${hours}h`;
  return `${Math.max(1, Math.round(ms / 60_000))}m`;
}

function dayKey(date: Date) {
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}

export default async function HomePage() {
  const [page, stats, cloud] = await Promise.all([getSessionPage(), getLibraryStats(), getCloudEnrichment()]);
  const sessions = page.sessions;
  const workspaceCounts = new Map<string, { key: string; label: string; sessions: number; records: number }>();
  for (const session of sessions) {
    const key = workspaceKey(session.workspace);
    const current = workspaceCounts.get(key);
    if (current) {
      current.sessions += 1;
      current.records += session.records;
    } else {
      workspaceCounts.set(key, { key, label: workspaceLabel(session.workspace), sessions: 1, records: session.records });
    }
  }
  const workspaces = [...workspaceCounts.values()].sort((left, right) => right.sessions - left.sessions || left.label.localeCompare(right.label));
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

  const counts = new Map<string, number>();
  for (const session of sessions) {
    const timestamp = sessionTime(session.endedAt) || sessionTime(session.startedAt);
    if (!timestamp) continue;
    const key = dayKey(new Date(timestamp));
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const today = new Date();
  const days = Array.from({ length: 14 }, (_, index) => {
    const date = new Date(today.getFullYear(), today.getMonth(), today.getDate() - (13 - index));
    const key = dayKey(date);
    return {
      key,
      label: date.toLocaleDateString("en-GB", { month: "short", day: "2-digit" }),
      day: String(date.getDate()),
      count: counts.get(key) ?? 0,
    };
  });
  const peak = Math.max(1, ...days.map((day) => day.count));
  const recentTotal = days.reduce((sum, day) => sum + day.count, 0);
  const providerPeak = Math.max(1, ...stats.providers.map((provider) => provider.sessions));

  return (
    <div className="space-y-3">
      <section className="grid grid-cols-2 gap-px border border-rule bg-rule sm:grid-cols-4">
        {metrics.map(({ Icon, label, value }) => (
          <div key={label} className="flex min-w-0 items-center gap-2 bg-card px-3 py-2.5">
            <Icon className="h-3.5 w-3.5 shrink-0 text-muted" />
            <div className="min-w-0"><div className="truncate font-mono text-xs tabular text-ink">{value}</div><div className="truncate text-[10px] text-muted">{label}</div></div>
          </div>
        ))}
      </section>

      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center justify-between border-b border-rule px-3">
          <div className="flex items-center gap-2"><Activity className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Activity</h2></div>
          <span className="font-mono text-[10px] text-muted">{recentTotal} sessions in the last 14 days</span>
        </div>
        <div className="flex h-24 items-end gap-1 px-3 pb-1 pt-3">
          {days.map((day) => (
            <div key={day.key} className="flex h-full min-w-0 flex-1 flex-col items-center justify-end" title={`${day.label}: ${day.count} sessions`}>
              <span className="w-full rounded-sm bg-ink/70 transition-colors hover:bg-ink" style={{ height: `${Math.max(3, Math.round((day.count / peak) * 100))}%` }} />
            </div>
          ))}
        </div>
        <div className="flex gap-1 border-t border-rule px-3 py-1">
          {days.map((day, index) => (
            <span key={day.key} className="flex-1 text-center font-mono text-[10px] text-muted">{index % 2 === 0 ? day.day : ""}</span>
          ))}
        </div>
      </section>

      <div className="grid grid-cols-1 gap-3 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1fr)]">
        <Suspense fallback={<SyncPanelFallback />}>
          <SyncPanel />
        </Suspense>

        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center justify-between border-b border-rule px-3">
            <div className="flex items-center gap-2"><Bot className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Providers</h2></div>
            <span className="font-mono text-[10px] text-muted">{stats.providers.length}</span>
          </div>
          <div className="divide-y divide-rule">
            {stats.providers.slice(0, 7).map((provider) => (
              <Link key={provider.key} href={`/library?provider=${encodeURIComponent(provider.key)}`} className="grid grid-cols-[64px_minmax(0,1fr)_44px] items-center gap-2 px-3 py-2 text-[11px] hover:bg-surface focus-visible:bg-surface focus-visible:outline-none">
                <span className="truncate font-mono text-[10px]">{provider.key}</span>
                <span className="h-1.5 overflow-hidden rounded-full bg-surface"><span className="block h-full rounded-full bg-ink/70" style={{ width: `${Math.max(4, Math.round((provider.sessions / providerPeak) * 100))}%` }} /></span>
                <span className="text-right font-mono text-[10px] tabular text-muted">{compact.format(provider.sessions)}</span>
              </Link>
            ))}
          </div>
        </section>

        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center justify-between border-b border-rule px-3">
            <div className="flex items-center gap-2"><FolderGit2 className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Workspaces</h2></div>
            <Link href="/library" className="text-muted hover:text-ink" aria-label="Open library"><ArrowUpRight className="h-3.5 w-3.5" /></Link>
          </div>
          <div className="divide-y divide-rule">
            {workspaces.slice(0, 7).map((workspace) => (
              <Link key={workspace.key} href={`/library?workspace=${encodeURIComponent(workspace.key)}`} className="grid grid-cols-[minmax(0,1fr)_44px] items-center gap-2 px-3 py-2 text-[11px] hover:bg-surface focus-visible:bg-surface focus-visible:outline-none">
                <span className="truncate font-mono text-[10px]" title={workspace.key}>{workspace.label}</span>
                <span className="text-right font-mono text-[10px] tabular text-muted">{compact.format(workspace.sessions)}</span>
              </Link>
            ))}
          </div>
        </section>
      </div>

      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center justify-between border-b border-rule px-3">
          <div className="flex items-center gap-2"><Database className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Recent sessions</h2></div>
          <div className="flex items-center gap-3">
            {stats.starredSessions > 0 ? <span className="flex items-center gap-1 text-[10px] text-muted"><Star className="h-3 w-3" /><span className="font-mono tabular">{stats.starredSessions}</span> starred</span> : null}
            <Link href="/library" className="flex items-center gap-1 text-[10px] text-muted hover:text-ink">Open library <ArrowUpRight className="h-3 w-3" /></Link>
          </div>
        </div>
        <OverviewSessions sessions={sessions.slice(0, 7)} initialCloud={cloud} />
      </section>
    </div>
  );
}
