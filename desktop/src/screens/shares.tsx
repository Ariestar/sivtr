import { computed, resource, signal, Text, View } from "nsh";
import { refreshVersion } from "../app/cloud-state";
import { navigate } from "../app/router";
import { tooltipBubble } from "../console/controls";
import {
  canRevokeShare,
  shareCounts,
  shareMobileMeta,
  shareModeText,
  shareRecipient,
  shareRowActionLabel,
  shareRowActionTitle,
  shareStatusVariant,
} from "../console/shares-model";
import type { Capability } from "../lib/types";
import { cn, fetchJson, formatBytes } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { EmptyState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { PageScroll } from "../ui/scroll";
import { toast } from "../ui/toast";

const ROW_COLUMNS =
  "md:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.3fr)_88px_100px_32px]";
const HEADER_LABEL = "text-[11px] font-medium text-muted";

function CountStat(props: { label: string; value: string }) {
  return (
    <Text class="text-[12px] text-muted">
      <Text class="font-mono text-[11px] tabular-nums text-ink">{props.value}</Text>
      {" "}
      {props.label}
    </Text>
  );
}

export function SharesScreen() {
  const shares = resource(
    () => `shares:${refreshVersion()}`,
    async () => fetchJson<{ capabilities: Capability[] }>("/api/shares"),
  );
  const capabilities = computed(() => shares()?.capabilities ?? []);
  const counts = computed(() => shareCounts(capabilities()));
  const revokePending = signal<string | null>(null);

  async function revokeShare(capability: Capability) {
    if (!canRevokeShare(capability) || revokePending() !== null) return;
    revokePending.set(capability.id);
    try {
      await fetchJson<{ revoked: string }>("/api/shares", {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ id: capability.id }),
      });
      toast.success("Revoked");
      shares.refetch();
    } catch (error) {
      toast.error(error instanceof Error && error.message ? error.message : "Revoke failed");
    } finally {
      revokePending.set(null);
    }
  }

  const firstLoading = () => shares.loading() && shares() === undefined;
  const initialError = () => shares.error() !== undefined && shares() === undefined;
  const showEmpty = () =>
    !firstLoading() && !initialError() && capabilities().length === 0;
  const showList = () =>
    !firstLoading() && !initialError() && capabilities().length > 0;

  return (
    <PageScroll testID="shares-screen" contentClass="grow">
      <View class="mx-auto w-full max-w-[1200px]">
        <View class="shrink-0 gap-1 border-b border-rule px-4 py-3">
          <View class="flex-row flex-wrap items-center gap-2">
            <Text class="text-[13px] font-semibold text-ink">Shares</Text>
            <If when={capabilities().length > 0}>
              <Text class="text-[12px] tabular-nums text-muted">
                {`${capabilities().length} ${capabilities().length === 1 ? "share" : "shares"}`}
              </Text>
            </If>
          </View>
          <Text class="max-w-3xl text-[12px] leading-5 text-muted">
            {"Scoped read-only share links and device transfers for sessions in this workspace. Revoking a share ends access immediately; peer shares are managed with "}
            <Text class="font-mono text-[11px] text-ink">sivtr share grants</Text>
            {"."}
          </Text>
        </View>

        <View class="flex-row flex-wrap items-center gap-x-4 gap-y-1 border-b border-rule bg-surface/50 px-4 py-2">
          <CountStat label="active" value={String(counts().active)} />
          <CountStat label="expiring" value={String(counts().expiring)} />
          <CountStat label="expired" value={String(counts().expired)} />
          <CountStat label="outgoing" value={String(counts().outgoing)} />
          <CountStat label="incoming" value={String(counts().incoming)} />
          <If when={counts().totalBytes > 0}>
            <CountStat label="shared" value={formatBytes(counts().totalBytes)} />
          </If>
        </View>

        <If when={firstLoading()}>
          <View>
            <Each of={[0, 1, 2]} key={(index) => index}>
              {(index) => (
                <View class="flex-row items-center gap-3 border-b border-rule/70 px-4 py-3 last:border-b-0">
                  <View class="min-w-0 flex-1 gap-1.5">
                    <Skeleton width={168} height={12} />
                    <Skeleton width={240} height={10} />
                  </View>
                  <Skeleton width={64} height={16} />
                </View>
              )}
            </Each>
          </View>
        </If>

        <If when={initialError()}>
          <EmptyState
            icon="Share2"
            title="Could not load shares"
            description="The share list could not be read from the local daemon."
            class="py-14"
            action={
              <Button size="sm" variant="outline" onPress={shares.refetch}>
                <Icon name="RefreshCw" size={13} tone="ink" />
                <Text class="text-[13px] font-medium">Retry</Text>
              </Button>
            }
          />
        </If>

        <If when={showEmpty()}>
          <EmptyState
            icon="Share2"
            title="No shares yet"
            description="Open a session and choose Create share to send a read-only link or grant a registered device access."
            class="py-14"
            action={
              <Button
                size="sm"
                variant="primary"
                onPress={() => navigate({ name: "library" })}
              >
                <Text class="text-[13px] font-medium">Browse library</Text>
              </Button>
            }
          />
        </If>

        <If when={showList()}>
          <View role="list" accessibilityLabel="Shares">
            <View
              class={cn(
                "hidden items-center gap-3 border-b border-rule bg-surface/50 px-4 py-2 md:grid",
                ROW_COLUMNS,
              )}
            >
              <Text class={HEADER_LABEL}>ID</Text>
              <Text class={HEADER_LABEL}>Scope</Text>
              <Text class={HEADER_LABEL}>Recipient</Text>
              <Text class={HEADER_LABEL}>Mode</Text>
              <Text class={HEADER_LABEL}>Status</Text>
              <Text class={HEADER_LABEL}>Expires</Text>
              <View />
            </View>
            <Each of={capabilities()} key={(capability) => capability.id}>
              {(capability) => (
                <View
                  testID={`share-row-${capability().id}`}
                  class={cn(
                    "grid grid-cols-[minmax(0,1fr)_32px] items-start gap-2 border-b border-rule/70 px-4 py-3 last:border-b-0 hover:bg-surface md:items-center md:gap-3",
                    ROW_COLUMNS,
                  )}
                >
                  <View class="min-w-0 gap-0.5">
                    <Text
                      class="truncate font-mono text-[11px] text-ink"
                      tooltip={tooltipBubble(capability().id)}
                    >
                      {capability().id}
                    </Text>
                    <View class="mt-1 min-w-0 flex-row items-center gap-1.5 md:hidden">
                      <Badge
                        variant={shareStatusVariant(capability().status)}
                        label={capability().status}
                      />
                      <Text class="min-w-0 shrink truncate text-[12px] text-muted">
                        {shareMobileMeta(capability())}
                      </Text>
                    </View>
                  </View>
                  <Text
                    class="hidden min-w-0 truncate font-mono text-[11px] text-muted md:block"
                    tooltip={
                      capability().scope
                        ? tooltipBubble(capability().scope ?? "")
                        : undefined
                    }
                  >
                    {capability().scope ?? "—"}
                  </Text>
                  <Text
                    class="hidden min-w-0 truncate text-[12px] text-ink md:block"
                    tooltip={
                      capability().target ?? capability().name
                        ? tooltipBubble(
                            capability().target ?? capability().name ?? "",
                          )
                        : undefined
                    }
                  >
                    {shareRecipient(capability())}
                  </Text>
                  <Text class="hidden min-w-0 truncate text-[12px] text-muted md:block">
                    {shareModeText(capability())}
                  </Text>
                  <View class="hidden md:flex">
                    <Badge
                      variant={shareStatusVariant(capability().status)}
                      label={capability().status}
                    />
                  </View>
                  <Text
                    class="hidden whitespace-nowrap font-mono text-[11px] tabular-nums text-muted md:block"
                    tooltip={
                      capability().expires_at
                        ? tooltipBubble(capability().expires_at ?? "")
                        : undefined
                    }
                  >
                    {capability().expires_at ?? "—"}
                  </Text>
                  <View tooltip={tooltipBubble(shareRowActionTitle(capability()))}>
                    <Button
                      size="icon"
                      variant="ghost"
                      class="h-7 w-7"
                      accessibilityLabel={shareRowActionLabel(capability())}
                      disabled={!canRevokeShare(capability()) || revokePending() !== null}
                      onPress={() => {
                        void revokeShare(capability());
                      }}
                    >
                      <Icon name="Trash2" size={14} tone="muted" />
                    </Button>
                  </View>
                </View>
              )}
            </Each>
          </View>
        </If>
      </View>
    </PageScroll>
  );
}
