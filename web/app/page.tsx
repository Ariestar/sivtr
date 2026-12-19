import { Suspense } from "react";
import Link from "next/link";
import { Activity, ArrowUpRight, Bot, CalendarClock, Database, FolderGit2, ShieldAlert, Star, Timer } from "lucide-react";
import { OverviewSessions } from "@/components/overview-sessions";
import { SyncPanel, SyncPanelFallback } from "@/components/sync-panel";
import { Panel, PanelHeader, PanelLabel } from "@/components/ui/panel";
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
  const primaryMetrics = [
    { label: "Sessions", value: compact.format(stats.sessions) },
    { label: "Records", value: compact.format(stats.records) },
    { label: "Workspaces", value: compact.format(stats.workspaces) },
    { label: "Providers", value: compact.format(stats.providers.length) },
  ];
  const secondaryMetrics = [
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
      count: counts.get(key) ?? 0,
    };
  });
  const peakDay = days.reduce((best, day) => (day.count > best.count ? day : best), days[0]);
  const peak = Math.max(1, ...days.map((day) => day.count));
  const recentTotal = days.reduce((sum, day) => sum + day.count, 0);
  const providerPeak = Math.max(1, ...stats.providers.map((provider) => provider.sessions));
  const chartLabel = `Sessions per day over the last 14 days: ${recentTotal} total${recentTotal > 0 ? `, peak ${peakDay.count} on ${peakDay.label}` : ""}.`;

  return (
    <div className="space-y-4">
      <Panel>
        <div className="grid grid-cols-2 gap-px bg-rule sm:grid-cols-4" role="group" aria-label="Library totals">
          {primaryMetrics.map((metric) => (
            <div key={metric.label} className="min-w-0 bg-card px-4 py-3">
              <div className="font-mono text-[10px] uppercase leading-4 tracking-[0.08em] text-muted">{metric.label}</div>
              <div className="mt-1 truncate font-mono text-xl font-semibold leading-7 tabular text-ink">{metric.value}</div>
            </div>
          ))}
        </div>
        <div className="grid grid-cols-2 gap-x-6 gap-y-1.5 border-t border-rule bg-surface/50 px-4 py-2.5 sm:grid-cols-4">
          {secondaryMetrics.map(({ Icon, label, value }) => (
            <div key={label} className="flex min-w-0 items-center gap-2">
              <Icon className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
              <span className="truncate text-xs text-muted">{label}</span>
              <span className="ml-auto shrink-0 font-mono text-[11px] tabular text-ink">{value}</span>
            </div>
          ))}
        </div>
      </Panel>

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_360px]">
        <div className="min-w-0 space-y-4">
          <Panel>
            <PanelHeader
              icon={Activity}
              title="Activity"
              meta={`${recentTotal} sessions · last 14 days`}
            />
            <div className="px-4 pb-3 pt-4">
              <div className="flex h-24 items-end gap-1" role="img" aria-label={chartLabel}>
                {days.map((day) => (
                  <div
                    key={day.key}
                    className="flex h-full min-w-0 flex-1 items-end"
                    title={`${day.label}: ${day.count} ${day.count === 1 ? "session" : "sessions"}`}
                  >
                    <span
                      className={`block w-full rounded-sm transition-colors ${day.count === 0 ? "bg-ink/15" : "bg-ink/75 hover:bg-ink"}`}
                      style={{ height: `${Math.max(3, Math.round((day.count / peak) * 100))}%` }}
                    />
                  </div>
                ))}
              </div>
              <div className="mt-2 flex gap-1 border-t border-rule pt-1.5" aria-hidden="true">
                {days.map((day, index) => (
                  <span key={day.key} className="min-w-0 flex-1 whitespace-nowrap text-center font-mono text-[11px] tabular text-muted">
                    {index % 2 === 0 ? day.label : ""}
                  </span>
                ))}
              </div>
              {recentTotal === 0 ? (
                <p className="mt-2 text-[11px] text-muted">No sessions recorded in the last 14 days.</p>
              ) : null}
            </div>
          </Panel>

          <Panel>
            <PanelHeader
              icon={Database}
              title="Recent sessions"
              actions={
                <>
                  {stats.starredSessions > 0 ? (
                    <span className="hidden items-center gap-1 text-[11px] text-muted sm:inline-flex">
                      <Star className="h-3 w-3" aria-hidden="true" />
                      <span className="font-mono tabular">{stats.starredSessions}</span> starred
                    </span>
                  ) : null}
                  <Link href="/library" className="inline-flex items-center gap-1 text-xs text-muted hover:text-ink">
                    Open library <ArrowUpRight className="h-3.5 w-3.5" aria-hidden="true" />
                  </Link>
                </>
              }
            />
            <OverviewSessions sessions={sessions.slice(0, 7)} initialCloud={cloud} />
          </Panel>
        </div>

        <aside className="min-w-0 space-y-4" aria-label="Sync and library map">
          <Suspense fallback={<SyncPanelFallback />}>
            <SyncPanel />
          </Suspense>

          <Panel>
            <PanelHeader icon={FolderGit2} title="Library map" />
            <div className="divide-y divide-rule">
              <div>
                <div className="flex items-center justify-between gap-2 px-4 pb-1 pt-3">
                  <PanelLabel>
                    <span className="inline-flex items-center gap-1.5"><Bot className="h-3 w-3" aria-hidden="true" />Providers</span>
                  </PanelLabel>
                  <span className="font-mono text-[11px] tabular text-muted">{stats.providers.length}</span>
                </div>
                {stats.providers.length === 0 ? (
                  <p className="px-4 pb-3 text-xs text-muted">No provider activity yet.</p>
                ) : (
                  <div>
                    {stats.providers.slice(0, 6).map((provider) => (
                      <Link
                        key={provider.key}
                        href={`/library?provider=${encodeURIComponent(provider.key)}`}
                        className="grid grid-cols-[minmax(0,96px)_minmax(0,1fr)_40px] items-center gap-2.5 px-4 py-2 text-xs hover:bg-surface focus-visible:bg-surface focus-visible:outline-none"
                      >
                        <span className="truncate font-mono text-[11px] text-ink" title={provider.key}>{provider.key}</span>
                        <span className="h-1.5 overflow-hidden rounded-sm bg-surface">
                          <span className="block h-full rounded-sm bg-ink/70" style={{ width: `${Math.max(4, Math.round((provider.sessions / providerPeak) * 100))}%` }} />
                        </span>
                        <span className="text-right font-mono text-[11px] tabular text-muted">{compact.format(provider.sessions)}</span>
                      </Link>
                    ))}
                  </div>
                )}
              </div>
              <div>
                <div className="flex items-center justify-between gap-2 px-4 pb-1 pt-3">
                  <PanelLabel>
                    <span className="inline-flex items-center gap-1.5"><FolderGit2 className="h-3 w-3" aria-hidden="true" />Workspaces</span>
                  </PanelLabel>
                  <span className="font-mono text-[11px] tabular text-muted">{stats.workspaces}</span>
                </div>
                {workspaces.length === 0 ? (
                  <p className="px-4 pb-3 text-xs text-muted">No workspaces yet.</p>
                ) : (
                  <div>
                    {workspaces.slice(0, 6).map((workspace) => (
                      <Link
                        key={workspace.key}
                        href={`/library?workspace=${encodeURIComponent(workspace.key)}`}
                        className="grid grid-cols-[minmax(0,1fr)_40px] items-center gap-2.5 px-4 py-2 text-xs hover:bg-surface focus-visible:bg-surface focus-visible:outline-none"
                      >
                        <span className="truncate font-mono text-[11px] text-ink" title={workspace.key}>{workspace.label}</span>
                        <span className="text-right font-mono text-[11px] tabular text-muted">{compact.format(workspace.sessions)}</span>
                      </Link>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </Panel>
        </aside>
      </div>
    </div>
  );
}
