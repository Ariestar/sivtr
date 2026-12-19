import type { JSX } from "nsh";
import { computed, resource, signal, Text, View } from "nsh";
import { loadCloudState, refreshVersion } from "../app/cloud-state";
import { navigate } from "../app/router";
import { copyText } from "../console/clipboard";
import {
  CLOUD_SETUP_COMMAND,
  cloudBadge,
  cloudDerived,
  cloudOnlyCopy,
  cloudSyncToast,
  type CloudBadgeKind,
  type CloudSyncResult,
} from "../console/cloud-model";
import { compactNumber, dateLabel, remoteKind, type BadgeTone } from "../console/common";
import { tooltipBubble } from "../console/controls";
import type { SessionPage } from "../lib/sivtr";
import { invalidateCloudStatus } from "../lib/sivtr";
import type { CloudStatus } from "../lib/types";
import { fetchJson, formatBytes } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button, IconButton } from "../ui/button";
import { Skeleton } from "../ui/empty-state";
import { Icon, type IconName, type IconTone } from "../ui/icon";
import { PageScroll, ScrollArea } from "../ui/scroll";
import { toast } from "../ui/toast";

function badgeIcon(kind: CloudBadgeKind): { icon: IconName; tone: IconTone; spin: boolean } {
  switch (kind) {
    case "checking":
      return { icon: "RefreshCw", tone: "muted", spin: true };
    case "unavailable":
      return { icon: "CloudOff", tone: "danger", spin: false };
    case "disconnected":
      return { icon: "CloudOff", tone: "muted", spin: false };
    case "syncing":
      return { icon: "RefreshCw", tone: "muted", spin: true };
    case "pending":
      return { icon: "TriangleAlert", tone: "warn", spin: false };
    case "connected":
      return { icon: "Check", tone: "verified", spin: false };
  }
}

function CloudStatusBadge(props: {
  state: { kind: CloudBadgeKind; label: string; variant: BadgeTone };
}) {
  const meta = () => badgeIcon(props.state.kind);
  return (
    <Badge variant={props.state.variant}>
      <View class="flex-row items-center gap-1">
        <Icon
          name={meta().icon}
          size={12}
          tone={meta().tone}
          class={meta().spin ? "animate-spin" : undefined}
        />
        <Text class="text-[11px] font-medium leading-4">{props.state.label}</Text>
      </View>
    </Badge>
  );
}

function QueueStat(props: {
  tone: "neutral" | "warn" | "danger";
  icon: IconName;
  count: number;
  label: string;
}) {
  const iconTone = (): IconTone => {
    if (props.count <= 0) return "muted";
    if (props.tone === "danger") return "danger";
    if (props.tone === "warn") return "warn";
    return "muted";
  };
  return (
    <View accessibilityLabel={`${props.label}: ${props.count}`} class="flex-row items-center gap-1">
      <Icon name={props.icon} size={12} tone={iconTone()} />
      <Text class="text-[12px] tabular-nums text-muted">
        <Text class="font-mono text-[11px] tabular-nums text-ink">{String(props.count)}</Text>
        {" "}
        {props.label}
      </Text>
    </View>
  );
}

function SectionHeader(props: { icon: IconName; title: string; children?: JSX.Element }) {
  return (
    <View class="flex-row flex-wrap items-center justify-between gap-2 border-b border-rule px-4 py-2.5">
      <View class="flex-row items-center gap-2">
        <Icon name={props.icon} size={14} tone="muted" />
        <Text class="text-[13px] font-semibold text-ink">{props.title}</Text>
      </View>
      {props.children}
    </View>
  );
}

function ConnectionRow(props: { label: string; children?: JSX.Element }) {
  return (
    <View class="grid grid-cols-[88px_minmax(0,1fr)] items-start gap-3 border-b border-rule/70 px-4 py-2.5 last:border-b-0">
      <Text class="text-[12px] leading-5 text-muted">{props.label}</Text>
      <View class="min-w-0">{props.children}</View>
    </View>
  );
}

function LoadingSections() {
  return (
    <View>
      <View class="grid grid-cols-1 md:grid-cols-2">
        <View class="gap-3 border-b border-rule px-4 py-4 md:border-b-0 md:border-r">
          <Skeleton width={128} height={14} />
          <Skeleton width={96} height={22} />
          <Skeleton class="h-3 w-full" />
          <Skeleton class="h-3 w-2/3" />
        </View>
        <View class="gap-3 border-b border-rule px-4 py-4 md:border-b-0">
          <Skeleton width={112} height={14} />
          <Skeleton width={96} height={22} />
          <Skeleton class="h-3 w-full" />
          <Skeleton class="h-3 w-2/3" />
        </View>
      </View>
      <View class="grid grid-cols-1 xl:grid-cols-[minmax(0,1fr)_360px]">
        <View class="border-b border-rule xl:border-b-0 xl:border-r">
          <View class="border-b border-rule px-4 py-2.5">
            <Skeleton width={72} height={14} />
          </View>
          <Each of={[0, 1, 2, 3]} key={(index) => index}>
            {(index) => (
              <View class="border-b border-rule/70 px-4 py-3 last:border-b-0">
                <Skeleton class="h-3 w-full" />
              </View>
            )}
          </Each>
        </View>
        <View>
          <View class="border-b border-rule px-4 py-2.5">
            <Skeleton width={88} height={14} />
          </View>
          <Each of={[0, 1, 2, 3, 4]} key={(index) => index}>
            {(index) => (
              <View class="grid grid-cols-[88px_minmax(0,1fr)] gap-3 border-b border-rule/70 px-4 py-2.5 last:border-b-0">
                <Skeleton width={56} height={10} />
                <Skeleton width={128} height={12} />
              </View>
            )}
          </Each>
        </View>
      </View>
    </View>
  );
}

export function CloudScreen() {
  const cloudQuery = resource(
    () => `cloud:${refreshVersion()}`,
    async () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
  );
  const localQuery = resource(
    () => `cloud-sessions:${refreshVersion()}`,
    async () => fetchJson<SessionPage>("/api/sessions"),
  );
  const syncing = signal(false);

  const cloud = computed(() => cloudQuery()?.cloudStatus ?? null);
  const sessions = computed(() => localQuery()?.sessions ?? []);
  const derived = computed(() => cloudDerived(cloud(), sessions()));
  const cloudFirstLoading = () => cloudQuery.loading() && cloudQuery() === undefined;
  const cloudError = () => cloudQuery.error() !== undefined;
  const localFirstLoading = () => localQuery.loading() && localQuery() === undefined;
  const localError = () => localQuery.error() !== undefined;
  const badge = computed(() =>
    cloudBadge({
      loading: cloudFirstLoading(),
      error: cloudError(),
      connected: Boolean(cloud()),
      pending: derived().issuesPending,
      syncing: syncing(),
    }),
  );
  const busy = () => syncing() || cloudQuery.loading();
  const showError = () => cloudError() && !cloudFirstLoading();
  const showDisconnected = () => !cloudFirstLoading() && !cloudError() && !cloud();
  const showConnected = () => !cloudFirstLoading() && !cloudError() && Boolean(cloud());
  const showLoadingPanels = () => cloudFirstLoading() || (cloudError() && cloudQuery.loading());
  const headerDescription = () => {
    if (cloudFirstLoading()) return "Checking cloud status…";
    const current = cloud();
    if (!current) return "Sessions stay in the local archive on this device.";
    return `${remoteKind(current.remote)} · generation #${current.generation}`;
  };

  async function runSync() {
    if (syncing()) return;
    syncing.set(true);
    try {
      const result = await fetchJson<CloudSyncResult>("/api/sync", { method: "POST" });
      toast.success(cloudSyncToast(result));
      await loadCloudState();
      refreshVersion.update((version) => version + 1);
    } catch (error) {
      toast.error(error instanceof Error && error.message ? error.message : "Sync failed");
    } finally {
      syncing.set(false);
    }
  }

  async function copyRemote() {
    const remote = cloud()?.remote;
    if (!remote) return;
    await copyText(remote, "Remote path copied");
  }

  async function copySetup() {
    await copyText(CLOUD_SETUP_COMMAND, "Command copied");
  }

  function retryCloud() {
    invalidateCloudStatus();
    cloudQuery.refetch();
  }

  return (
    <PageScroll testID="cloud-screen" contentClass="grow">
      <View class="mx-auto w-full max-w-[1200px]">
        <View class="flex-row flex-wrap items-center justify-between gap-3 border-b border-rule px-4 py-3.5">
          <View class="min-w-0 flex-1 gap-0.5">
            <View class="flex-row flex-wrap items-center gap-2">
              <Text class="text-[13px] font-semibold text-ink">Cloud library</Text>
              <CloudStatusBadge state={badge()} />
            </View>
            <Text class="text-[12px] leading-5 text-muted">{headerDescription()}</Text>
          </View>
          <If when={showConnected()}>
            <Button
              variant="primary"
              size="sm"
              disabled={busy()}
              onPress={() => {
                void runSync();
              }}
              testID="cloud-sync"
            >
              <Icon
                name="RefreshCw"
                size={13}
                tone="accent-ink"
                class={busy() ? "animate-spin" : undefined}
              />
              <Text class="text-[13px] font-medium">
                {syncing() ? "Syncing…" : "Sync now"}
              </Text>
            </Button>
          </If>
        </View>

        <If when={showError()}>
          <View class="flex-row flex-wrap items-center justify-between gap-3 border-b border-rule px-4 py-3">
            <View role="alert" class="flex-row items-center gap-2">
              <Icon name="TriangleAlert" size={15} tone="danger" />
              <Text class="text-[12px] text-danger">
                Cloud status unavailable. Local sessions remain available.
              </Text>
            </View>
            <Button
              size="sm"
              variant="outline"
              disabled={cloudQuery.loading()}
              onPress={retryCloud}
            >
              <Icon
                name="RefreshCw"
                size={13}
                tone="ink"
                class={cloudQuery.loading() ? "animate-spin" : undefined}
              />
              <Text class="text-[13px] font-medium">Retry</Text>
            </Button>
          </View>
        </If>

        <If when={showDisconnected()}>
          <View>
            <View class="gap-3 border-b border-rule px-4 py-5">
              <View class="max-w-2xl gap-1.5">
                <Text class="text-[13px] font-semibold text-ink">
                  This device is local-only
                </Text>
                <Text class="text-[13px] leading-5 text-muted">
                  Sessions stay in the local archive on this device. Initialize an encrypted remote to sync and restore them across devices, or connect an existing remote from the CLI.
                </Text>
              </View>
              <View class="min-w-0 max-w-xl flex-row items-center gap-1.5">
                <View
                  testID="cloud-setup-command"
                  class="min-w-0 flex-1 rounded-md border border-rule bg-surface px-2.5 py-1.5"
                  tooltip={tooltipBubble(CLOUD_SETUP_COMMAND)}
                >
                  <Text class="truncate font-mono text-[11px] text-ink">
                    {CLOUD_SETUP_COMMAND}
                  </Text>
                </View>
                <IconButton
                  icon="Copy"
                  label="Copy command"
                  variant="outline"
                  class="h-8 w-8 shrink-0"
                  onPress={() => {
                    void copySetup();
                  }}
                />
              </View>
            </View>
            <View class="flex-row items-center gap-2 px-4 py-3">
              <Button
                size="sm"
                variant="outline"
                disabled={cloudQuery.loading()}
                onPress={retryCloud}
              >
                <Icon
                  name="RefreshCw"
                  size={13}
                  tone="ink"
                  class={cloudQuery.loading() ? "animate-spin" : undefined}
                />
                <Text class="text-[13px] font-medium">Retry</Text>
              </Button>
            </View>
          </View>
        </If>

        <If when={showConnected() ? cloud() : null}>
          {(current) => (
            <View>
              <View class="grid grid-cols-1 border-b border-rule md:grid-cols-2">
                <View class="min-w-0 gap-2.5 border-b border-rule px-4 py-4 md:border-b-0 md:border-r">
                  <View class="flex-row items-center gap-2">
                    <Icon name="Cloud" size={14} tone="muted" />
                    <Text class="text-[13px] font-semibold text-ink">Remote library</Text>
                    <Text class="ml-auto min-w-0 shrink truncate text-[12px] text-muted">
                      {remoteKind(current().remote)}
                    </Text>
                  </View>
                  <View class="flex-row items-baseline justify-between gap-3">
                    <Text class="text-[12px] text-muted">Sessions in remote</Text>
                    <Text class="font-mono text-[15px] font-semibold leading-6 tabular-nums text-ink">
                      {compactNumber.format(current().remoteSessions)}
                    </Text>
                  </View>
                  <View class="flex-row items-center justify-between gap-3 border-t border-rule/70 pt-2">
                    <Text class="text-[12px] text-muted">Generation</Text>
                    <Text class="font-mono text-[11px] tabular-nums text-ink">
                      {`#${current().generation}`}
                    </Text>
                  </View>
                </View>
                <View class="min-w-0 gap-2.5 px-4 py-4">
                  <View class="flex-row items-center gap-2">
                    <Icon name="HardDrive" size={14} tone="muted" />
                    <Text class="text-[13px] font-semibold text-ink">This device</Text>
                    <Text class="ml-auto text-[12px] text-muted">local archive</Text>
                    <If when={localError()}>
                      <Badge variant="danger" label="Unavailable" />
                    </If>
                  </View>
                  <View class="flex-row items-baseline justify-between gap-3">
                    <Text class="text-[12px] text-muted">Local sessions</Text>
                    <View class="flex-row items-baseline gap-2">
                      <If
                        when={localFirstLoading()}
                        else={
                          <Text class="font-mono text-[15px] font-semibold leading-6 tabular-nums text-ink">
                            {localError()
                              ? "—"
                              : compactNumber.format(derived().summary.sessions)}
                          </Text>
                        }
                      >
                        <Skeleton width={64} height={22} />
                      </If>
                      <If
                        when={localFirstLoading()}
                        else={
                          <Text class="font-mono text-[11px] tabular-nums text-muted">
                            {localError() ? "—" : formatBytes(derived().summary.bytes)}
                          </Text>
                        }
                      >
                        <Skeleton width={48} height={12} />
                      </If>
                    </View>
                  </View>
                  <View class="border-t border-rule/70 pt-2.5">
                    <View class="flex-row items-center justify-between gap-3">
                      <Text class="text-[12px] text-muted">In cloud</Text>
                      <Text class="font-mono text-[11px] tabular-nums text-ink">
                        {`${derived().localInCloud} / ${current().localSessions}`}
                      </Text>
                    </View>
                    <View class="mt-1.5 h-1.5 overflow-hidden rounded-sm bg-surface">
                      <View
                        class="h-full rounded-sm bg-ink/70"
                        style={{ width: `${derived().coverage}%` }}
                      />
                    </View>
                  </View>
                </View>
              </View>

              <View class="grid grid-cols-1 xl:grid-cols-[minmax(0,1fr)_360px]">
                <View class="min-w-0 border-b border-rule xl:border-b-0 xl:border-r">
                  <SectionHeader icon="ArrowLeftRight" title="Queue">
                    <View class="flex-row flex-wrap items-center gap-x-3 gap-y-1">
                      <QueueStat
                        tone="warn"
                        icon="TriangleAlert"
                        count={current().changed.length}
                        label="changed"
                      />
                      <QueueStat
                        tone="danger"
                        icon="CloudOff"
                        count={current().missing.length}
                        label="missing"
                      />
                      <QueueStat
                        tone="neutral"
                        icon="CloudDownload"
                        count={derived().cloudOnly}
                        label="cloud only"
                      />
                    </View>
                  </SectionHeader>
                  <If
                    when={derived().issues.length === 0 && derived().cloudOnly === 0}
                    else={
                      <ScrollArea class="max-h-[340px]" contentClass="grow">
                        <View>
                          <If when={derived().cloudOnly > 0}>
                            <View class="flex-row items-start gap-2.5 border-b border-rule/70 px-4 py-3 last:border-b-0">
                              <Icon name="CloudDownload" size={14} tone="muted" class="mt-0.5" />
                              <View class="min-w-0 flex-1">
                                <Text class="text-[13px] font-medium text-ink">Cloud only</Text>
                                <Text class="mt-0.5 text-[12px] leading-5 text-muted">
                                  {cloudOnlyCopy(derived().cloudOnly)}
                                </Text>
                              </View>
                              <Text class="font-mono text-[11px] tabular-nums text-muted">
                                {derived().cloudOnly}
                              </Text>
                            </View>
                          </If>
                          <Each of={derived().issues} key={(issue) => `${issue.kind}-${issue.id}`}>
                            {(issue) => (
                              <View class="flex-row items-start gap-2.5 border-b border-rule/70 px-4 py-3 last:border-b-0">
                                <If
                                  when={issue().kind === "changed"}
                                  else={<Icon name="CloudOff" size={14} tone="danger" class="mt-0.5" />}
                                >
                                  <Icon name="TriangleAlert" size={14} tone="warn" class="mt-0.5" />
                                </If>
                                <View class="min-w-0 flex-1">
                                  <If
                                    when={issue().session}
                                    else={
                                      <Text
                                        class="truncate text-[13px] font-medium text-ink"
                                        tooltip={tooltipBubble(issue().id)}
                                      >
                                        {issue().id}
                                      </Text>
                                    }
                                  >
                                    {(issueSession) => (
                                      <View
                                        role="link"
                                        accessibilityLabel={`Open ${issueSession().title}`}
                                        onPress={() =>
                                          navigate({ name: "session", id: issueSession().id })
                                        }
                                        class="active:opacity-70"
                                      >
                                        <Text class="truncate text-[13px] font-medium text-ink underline">
                                          {issueSession().title}
                                        </Text>
                                      </View>
                                    )}
                                  </If>
                                  <Text class="mt-0.5 truncate font-mono text-[11px] text-muted">
                                    {issue().session
                                      ? `${issue().session?.callNumber ?? ""}, ${issue().session?.provider ?? ""}`
                                      : issue().id}
                                  </Text>
                                </View>
                                <Badge
                                  variant={issue().kind === "changed" ? "warning" : "danger"}
                                  label={issue().kind}
                                />
                              </View>
                            )}
                          </Each>
                        </View>
                      </ScrollArea>
                    }
                  >
                    <View role="status" class="flex-1 items-center justify-center gap-1.5 px-6 py-10">
                      <Icon name="CheckCircle2" size={18} tone="muted" />
                      <Text class="mt-1 text-[13px] font-medium text-ink">No pending changes</Text>
                      <Text class="text-[12px] text-muted">
                        {`Local and cloud match at generation ${cloud()?.generation ?? 0}.`}
                      </Text>
                    </View>
                  </If>
                </View>

                <View class="min-w-0">
                  <SectionHeader icon="LockKeyhole" title="Connection" />
                  <ConnectionRow label="Remote">
                    <View class="min-w-0 flex-row items-start justify-between gap-2">
                      <Text
                        class="min-w-0 flex-1 shrink font-mono text-[11px] leading-5 text-ink"
                        tooltip={cloud()?.remote ? tooltipBubble(cloud()?.remote ?? "") : undefined}
                      >
                        {cloud()?.remote ?? "—"}
                      </Text>
                      <IconButton
                        icon="Copy"
                        label="Copy remote path"
                        variant="ghost"
                        class="h-7 w-7 shrink-0"
                        iconSize={14}
                        onPress={() => {
                          void copyRemote();
                        }}
                      />
                    </View>
                  </ConnectionRow>
                  <ConnectionRow label="Generation">
                    <Text class="font-mono text-[11px] leading-5 text-ink">
                      {`#${cloud()?.generation ?? 0}`}
                    </Text>
                  </ConnectionRow>
                  <ConnectionRow label="Device">
                    <Text class="font-mono text-[11px] leading-5 text-ink">
                      {cloud()?.deviceId ?? "—"}
                    </Text>
                  </ConnectionRow>
                  <ConnectionRow label="Created">
                    <Text class="font-mono text-[11px] leading-5 text-ink">
                      {dateLabel(cloud()?.createdAt)}
                    </Text>
                  </ConnectionRow>
                  <ConnectionRow label="Cipher">
                    <Text class="font-mono text-[11px] leading-5 text-ink">AES-256-GCM</Text>
                  </ConnectionRow>
                  <ConnectionRow label="Coverage">
                    <Text class="font-mono text-[11px] leading-5 text-ink">
                      {`${derived().localInCloud} / ${cloud()?.localSessions ?? 0} (${derived().coverage}%)`}
                    </Text>
                  </ConnectionRow>
                  <ConnectionRow label="Content">
                    <Text class="font-mono text-[11px] leading-5 text-ink">
                      {formatBytes(cloud()?.logicalBytes ?? 0)}
                    </Text>
                  </ConnectionRow>
                  <ConnectionRow label="Chunks">
                    <Text class="font-mono text-[11px] leading-5 text-ink">
                      {`${formatBytes(cloud()?.storedBytes ?? 0)} in ${cloud()?.uniqueChunks ?? 0} chunks`}
                    </Text>
                  </ConnectionRow>
                </View>
              </View>
            </View>
          )}
        </If>

        <If when={showLoadingPanels()}>
          <LoadingSections />
        </If>
      </View>
    </PageScroll>
  );
}
