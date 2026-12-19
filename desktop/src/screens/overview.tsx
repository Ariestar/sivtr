import { computed, resource, Text, View } from "nsh";
import { Tooltip } from "nsh/base";
import { loadCloudState, refreshVersion } from "../app/cloud-state";
import { navigate } from "../app/router";
import { cloudStateIndex, sessionCloudState } from "../lib/session-state";
import { getLibraryStats, getSessionPage } from "../lib/sivtr";
import type { CloudEnrichment, LibraryStats, Session } from "../lib/types";
import type { SessionPage } from "../lib/sivtr";
import { cn, sessionTime, workspaceKey, workspaceLabel } from "../lib/utils";
import { Badge, type BadgeVariant } from "../ui/badge";
import { Button } from "../ui/button";
import { EmptyState, ErrorState, Skeleton, Spinner } from "../ui/empty-state";
import { Icon, type IconName } from "../ui/icon";
import { Panel, PanelHeader, PanelLabel } from "../ui/panel";
import { PageScroll } from "../ui/scroll";
import { SessionRow } from "../ui/session-row";

type OverviewSnapshot = {
  page: SessionPage;
  stats: LibraryStats;
  cloud: CloudEnrichment;
};

type ActivityDay = {
  key: string;
  label: string;
  count: number;
};

type WorkspaceCount = {
  key: string;
  label: string;
  sessions: number;
  records: number;
};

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

function buildActivity(sessions: Session[]) {
  const counts = new Map<string, number>();
  for (const session of sessions) {
    const timestamp = sessionTime(session.endedAt) || sessionTime(session.startedAt);
    if (!timestamp) continue;
    const key = dayKey(new Date(timestamp));
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const today = new Date();
  const days: ActivityDay[] = Array.from({ length: 14 }, (_, index) => {
    const date = new Date(today.getFullYear(), today.getMonth(), today.getDate() - (13 - index));
    const key = dayKey(date);
    return {
      key,
      label: date.toLocaleDateString("en-GB", { month: "short", day: "2-digit" }),
      count: counts.get(key) ?? 0,
    };
  });
  let peakDay = days[0];
  for (const day of days) {
    if (day.count > peakDay.count) peakDay = day;
  }
  const peak = Math.max(1, ...days.map((day) => day.count));
  const total = days.reduce((sum, day) => sum + day.count, 0);
  const chartLabel = `Sessions per day over the last 14 days: ${total} total${total > 0 ? `, peak ${peakDay.count} on ${peakDay.label}` : ""}.`;
  return { days, peak, total, chartLabel };
}

function buildWorkspaces(sessions: Session[]): WorkspaceCount[] {
  const workspaceCounts = new Map<string, WorkspaceCount>();
  for (const session of sessions) {
    const key = workspaceKey(session.workspace);
    const current = workspaceCounts.get(key);
    if (current) {
      current.sessions += 1;
      current.records += session.records;
    } else {
      workspaceCounts.set(key, {
        key,
        label: workspaceLabel(session.workspace),
        sessions: 1,
        records: session.records,
      });
    }
  }
  return [...workspaceCounts.values()].sort(
    (left, right) => right.sessions - left.sessions || left.label.localeCompare(right.label),
  );
}

function errorText(error: unknown): string {
  if (error instanceof Error && error.message) return error.message;
  return String(error);
}

function OverviewLoading() {
  return (
    <View class="gap-4" testID="overview-loading">
      <Panel>
        <View class="grid grid-cols-2 gap-[1px] bg-rule sm:grid-cols-4">
          <Each of={[0, 1, 2, 3]} key={(index) => index}>
            {() => (
              <View class="gap-2 bg-card px-4 py-3">
                <Skeleton width={64} height={10} />
                <Skeleton width={80} height={24} />
              </View>
            )}
          </Each>
        </View>
      </Panel>
      <View class="items-center justify-center py-8">
        <Spinner label="Loading workspace…" />
      </View>
    </View>
  );
}

function InfoRow(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center justify-between gap-3 border-b border-rule px-4 py-2.5 last:border-b-0">
      <Text class="text-xs text-muted">{props.label}</Text>
      <Text class="min-w-0 shrink truncate text-right font-mono text-[11px] tabular-nums text-ink">
        {props.value}
      </Text>
    </View>
  );
}

function SyncPanel(props: { snapshot: OverviewSnapshot }) {
  const cloud = () => props.snapshot.cloud.status;
  const badgeLabel = () => {
    const enrichment = props.snapshot.cloud;
    if (!enrichment.available) return "Unavailable";
    const status = enrichment.status;
    if (!status) return "Offline";
    const pending = status.changed.length + status.missing.length;
    return pending > 0 ? `${pending} pending` : "Clean";
  };
  const badgeVariant = (): BadgeVariant => {
    const enrichment = props.snapshot.cloud;
    if (!enrichment.available) return "warning";
    const status = enrichment.status;
    if (!status) return "default";
    return status.changed.length + status.missing.length > 0 ? "warning" : "verified";
  };
  const remoteName = () => {
    const remote = cloud()?.remote;
    if (!remote) return "—";
    const parts = remote.split("/").filter(Boolean);
    return parts[parts.length - 1] ?? remote;
  };
  return (
    <Panel>
      <PanelHeader
        icon="Cloud"
        title="Sync"
        actions={<Badge variant={badgeVariant()} label={badgeLabel()} />}
      />
      <View>
        <InfoRow label="Remote" value={remoteName()} />
        <InfoRow label="Generation" value={String(cloud()?.generation ?? "—")} />
        <InfoRow label="Changed" value={String(cloud()?.changed.length ?? 0)} />
        <InfoRow label="Missing" value={String(cloud()?.missing.length ?? 0)} />
      </View>
      <View class="border-t border-rule p-3">
        <Button variant="outline" class="w-full" onPress={() => navigate({ name: "cloud" })}>
          <Icon name="RefreshCw" size={14} tone="ink" />
          <Text class="text-xs font-medium">Open cloud</Text>
        </Button>
      </View>
    </Panel>
  );
}

function LibraryMap(props: { snapshot: OverviewSnapshot }) {
  const providers = computed(() => props.snapshot.stats.providers.slice(0, 6));
  const providerPeak = computed(() =>
    Math.max(1, ...props.snapshot.stats.providers.map((provider) => provider.sessions))
  );
  const workspaces = computed(() => buildWorkspaces(props.snapshot.page.sessions).slice(0, 6));
  return (
    <Panel>
      <PanelHeader icon="FolderGit2" title="Library map" />
      <View>
        <View class="border-b border-rule">
          <View class="flex-row items-center justify-between gap-2 px-4 pb-1 pt-3">
            <View class="flex-row items-center gap-1.5">
              <Icon name="Bot" size={12} tone="muted" />
              <PanelLabel>Providers</PanelLabel>
            </View>
            <Text class="font-mono text-[11px] tabular-nums text-muted">
              {props.snapshot.stats.providers.length}
            </Text>
          </View>
          <If
            when={providers().length > 0}
            else={<Text class="px-4 pb-3 text-xs text-muted">No provider activity yet.</Text>}
          >
            <View>
              <Each of={providers()} key={(provider) => provider.key}>
                {(provider) => (
                  <View
                    accessibilityLabel={`Open ${provider().key} sessions in library`}
                    onPress={() => navigate({ name: "library", provider: provider().key })}
                    class="flex-row items-center gap-2.5 px-4 py-2 hover:bg-surface active:opacity-90"
                  >
                    <Text class="w-[96px] shrink-0 truncate font-mono text-[11px] text-ink">
                      {provider().key}
                    </Text>
                    <View class="h-1.5 min-w-0 flex-1 rounded-sm bg-surface">
                      <View
                        class="h-full rounded-sm bg-ink/70"
                        style={{
                          width: `${Math.max(4, Math.round((provider().sessions / providerPeak()) * 100))}%`,
                        }}
                      />
                    </View>
                    <Text class="w-[40px] shrink-0 text-right font-mono text-[11px] tabular-nums text-muted">
                      {compact.format(provider().sessions)}
                    </Text>
                  </View>
                )}
              </Each>
            </View>
          </If>
        </View>

        <View>
          <View class="flex-row items-center justify-between gap-2 px-4 pb-1 pt-3">
            <View class="flex-row items-center gap-1.5">
              <Icon name="FolderGit2" size={12} tone="muted" />
              <PanelLabel>Workspaces</PanelLabel>
            </View>
            <Text class="font-mono text-[11px] tabular-nums text-muted">
              {props.snapshot.stats.workspaces}
            </Text>
          </View>
          <If
            when={workspaces().length > 0}
            else={<Text class="px-4 pb-3 text-xs text-muted">No workspaces yet.</Text>}
          >
            <View>
              <Each of={workspaces()} key={(workspace) => workspace.key}>
                {(workspace) => (
                  <View
                    accessibilityLabel={`Open sessions in ${workspace().label}`}
                    onPress={() => navigate({ name: "library", workspace: workspace().key })}
                    class="flex-row items-center gap-2.5 px-4 py-2 hover:bg-surface active:opacity-90"
                  >
                    <Text class="min-w-0 flex-1 shrink truncate font-mono text-[11px] text-ink">
                      {workspace().label}
                    </Text>
                    <Text class="w-[40px] shrink-0 text-right font-mono text-[11px] tabular-nums text-muted">
                      {compact.format(workspace().sessions)}
                    </Text>
                  </View>
                )}
              </Each>
            </View>
          </If>
        </View>
      </View>
    </Panel>
  );
}

function OverviewContent(props: { snapshot: OverviewSnapshot }) {
  const primaryMetrics = computed(() => {
    const stats = props.snapshot.stats;
    return [
      { label: "Sessions", value: compact.format(stats.sessions) },
      { label: "Records", value: compact.format(stats.records) },
      { label: "Workspaces", value: compact.format(stats.workspaces) },
      { label: "Providers", value: compact.format(stats.providers.length) },
    ];
  });
  const secondaryMetrics = computed((): { icon: IconName; label: string; value: string }[] => {
    const stats = props.snapshot.stats;
    return [
      { icon: "CalendarClock", label: "Active days", value: compact.format(stats.activeDays) },
      { icon: "Timer", label: "Duration", value: formatDuration(stats.totalDurationMs) },
      { icon: "ShieldAlert", label: "Findings", value: compact.format(stats.secretFindings) },
      {
        icon: "Activity",
        label: "Tokens",
        value: compact.format(
          stats.usage.inputTokens + stats.usage.outputTokens + stats.usage.cacheReadTokens,
        ),
      },
    ];
  });
  const activity = computed(() => buildActivity(props.snapshot.page.sessions));
  const recentSessions = computed(() => {
    const index = cloudStateIndex(props.snapshot.cloud);
    return props.snapshot.page.sessions.slice(0, 7).map((session) => ({
      ...session,
      state: sessionCloudState(session.id, index),
    }));
  });

  return (
    <View class="gap-4">
      <Panel>
        <View
          class="grid grid-cols-2 gap-[1px] bg-rule sm:grid-cols-4"
          role="group"
          accessibilityLabel="Library totals"
        >
          <Each of={primaryMetrics()} key={(metric) => metric.label}>
            {(metric) => (
              <View class="min-w-0 bg-card px-4 py-3">
                <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.08em] text-muted">
                  {metric().label}
                </Text>
                <Text class="mt-1 truncate font-mono text-xl font-semibold leading-7 tabular-nums text-ink">
                  {metric().value}
                </Text>
              </View>
            )}
          </Each>
        </View>
        <View class="grid grid-cols-2 gap-x-6 gap-y-1.5 border-t border-rule bg-surface/50 px-4 py-2.5 sm:grid-cols-4">
          <Each of={secondaryMetrics()} key={(metric) => metric.label}>
            {(metric) => (
              <View class="min-w-0 flex-row items-center gap-2">
                <Icon name={metric().icon} size={14} tone="muted" />
                <Text class="min-w-0 flex-1 shrink truncate text-xs text-muted">{metric().label}</Text>
                <Text class="shrink-0 font-mono text-[11px] tabular-nums text-ink">
                  {metric().value}
                </Text>
              </View>
            )}
          </Each>
        </View>
      </Panel>

      <View class="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_360px]">
        <View class="min-w-0 gap-4">
          <Panel>
            <PanelHeader
              icon="Activity"
              title="Activity"
              meta={`${activity().total} sessions · last 14 days`}
            />
            <View class="px-4 pb-3 pt-4">
              <View
                class="h-24 flex-row items-end gap-1"
                role="image"
                accessibilityLabel={activity().chartLabel}
              >
                <Each of={activity().days} key={(day) => day.key}>
                  {(day) => (
                    <View
                      class="h-full min-w-0 flex-1 flex-col justify-end"
                      tooltip={
                        <Tooltip
                          placement="top"
                          class="rounded-sm border border-rule bg-card px-2 py-1 shadow-overlay"
                        >
                          <Text class="text-[11px] text-ink">
                            {`${day().label}: ${day().count} ${day().count === 1 ? "session" : "sessions"}`}
                          </Text>
                        </Tooltip>
                      }
                    >
                      <View
                        class={cn(
                          "w-full rounded-sm transition-colors",
                          day().count === 0 ? "bg-ink/15" : "bg-ink/75 hover:bg-ink",
                        )}
                        style={{
                          height: `${Math.max(3, Math.round((day().count / activity().peak) * 100))}%`,
                        }}
                      />
                    </View>
                  )}
                </Each>
              </View>
              <View
                class="mt-2 flex-row gap-1 border-t border-rule pt-1.5"
                accessibilityElementsHidden={true}
              >
                <Each of={activity().days} key={(day) => day.key}>
                  {(day, index) => (
                    <View class="min-w-0 flex-1 items-center">
                      <Text class="font-mono text-[11px] tabular-nums text-muted">
                        {index() % 2 === 0 ? day().label : ""}
                      </Text>
                    </View>
                  )}
                </Each>
              </View>
              <If when={activity().total === 0}>
                <Text class="mt-2 text-[11px] text-muted">
                  No sessions recorded in the last 14 days.
                </Text>
              </If>
            </View>
          </Panel>

          <Panel>
            <PanelHeader
              icon="Database"
              title="Recent sessions"
              actions={
                <View class="flex-row items-center gap-2">
                  <If when={props.snapshot.stats.starredSessions > 0}>
                    <View class="flex-row items-center gap-1">
                      <Icon name="Star" size={12} tone="muted" />
                      <Text class="font-mono text-[11px] tabular-nums text-muted">
                        {props.snapshot.stats.starredSessions}
                      </Text>
                      <Text class="text-[11px] text-muted">starred</Text>
                    </View>
                  </If>
                  <View
                    class="flex-row items-center gap-1 rounded-sm px-1 py-0.5 active:opacity-70"
                    accessibilityLabel="Open library"
                    onPress={() => navigate({ name: "library" })}
                  >
                    <Text class="text-xs text-muted">Open library</Text>
                    <Icon name="ArrowUpRight" size={14} tone="muted" />
                  </View>
                </View>
              }
            />
            <If
              when={recentSessions().length > 0}
              else={
                <EmptyState
                  icon="FileStack"
                  title="No recent sessions"
                  description="Captured terminal and agent sessions will appear here."
                  class="py-12"
                />
              }
            >
              <View>
                <Each of={recentSessions()} key={(session) => session.id}>
                  {(session) => (
                    <SessionRow
                      session={session()}
                      onPress={() => navigate({ name: "session", id: session().id })}
                    />
                  )}
                </Each>
              </View>
            </If>
          </Panel>
        </View>

        <View class="min-w-0 gap-4">
          <SyncPanel snapshot={props.snapshot} />
          <LibraryMap snapshot={props.snapshot} />
        </View>
      </View>
    </View>
  );
}

export function OverviewScreen() {
  const data = resource(
    () => refreshVersion() + 1,
    async () => {
      const [page, stats, cloud] = await Promise.all([
        getSessionPage({ sort: "recent" }),
        getLibraryStats(),
        loadCloudState(),
      ]);
      return { page, stats, cloud };
    },
  );

  return (
    <PageScroll testID="overview-screen">
      <View class="mx-auto w-full max-w-[1500px]">
        <If
          when={data.error()}
          else={
            <If when={data()} else={<OverviewLoading />}>
              {(snapshot) => <OverviewContent snapshot={snapshot()} />}
            </If>
          }
        >
          {(error) => (
            <ErrorState
              title="Could not load the workspace"
              message={errorText(error())}
              onRetry={data.refetch}
            />
          )}
        </If>
      </View>
    </PageScroll>
  );
}

