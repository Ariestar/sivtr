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
  shareStatusDotClass,
  shareStatusVariant,
} from "../console/shares-model";
import type { Capability } from "../lib/types";
import { cn, fetchJson, formatBytes } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { EmptyState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { Panel, PanelHeader } from "../ui/panel";
import { PageScroll } from "../ui/scroll";
import { toast } from "../ui/toast";

const ROW_COLUMNS =
  "md:grid-cols-[20px_minmax(0,1.1fr)_minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.1fr)_84px_96px_32px]";
const HEADER_LABEL = "font-mono text-[10px] uppercase tracking-[0.04em] text-muted";

function CountStat(props: { label: string; value: string }) {
  return (
    <Text class="text-xs text-muted">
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

  return (
    <PageScroll testID="shares-screen">
      <View class="mx-auto w-full max-w-[1500px] gap-4">
        <Panel>
          <PanelHeader
            icon="Share2"
            title="Shares"
            meta={capabilities().length > 0 ? String(capabilities().length) : undefined}
          />
          <Text class="border-b border-rule px-4 py-3 text-xs leading-5 text-muted">
            {"Scoped read-only share links and device transfers for sessions in this workspace. Revoking a share ends access immediately; peer shares are managed with "}
            <Text class="font-mono text-[11px] text-ink">sivtr share grants</Text>
            {"."}
          </Text>
          <View class="flex-row flex-wrap items-center gap-x-5 gap-y-1.5 border-b border-rule bg-surface/50 px-4 py-2.5">
            <CountStat label="active" value={String(counts().active)} />
            <CountStat label="expiring" value={String(counts().expiring)} />
            <CountStat label="expired" value={String(counts().expired)} />
            <CountStat label="outgoing" value={String(counts().outgoing)} />
            <CountStat label="incoming" value={String(counts().incoming)} />
            <If when={counts().totalBytes > 0}>
              <CountStat label="shared" value={formatBytes(counts().totalBytes)} />
            </If>
          </View>

          <If
            when={firstLoading()}
            else={
              <If
                when={initialError()}
                else={
                  <If
                    when={capabilities().length === 0}
                    else={
                      <View>
                        <View
                          class={cn(
                            "hidden items-center gap-3 border-b border-rule bg-card px-4 py-2 md:grid",
                            ROW_COLUMNS,
                          )}
                        >
                          <View />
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
                                "grid grid-cols-[20px_minmax(0,1fr)_32px] items-start gap-2 border-b border-rule/70 px-4 py-3 last:border-b-0 hover:bg-surface md:items-center md:gap-3",
                                ROW_COLUMNS,
                              )}
                            >
                              <View
                                class={cn(
                                  "mt-1 h-2 w-2 shrink-0 rounded-sm md:mt-0",
                                  shareStatusDotClass(capability().status),
                                )}
                              />
                              <View class="min-w-0">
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
                                  <Text class="min-w-0 shrink truncate font-mono text-[11px] text-muted">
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
                                class="hidden min-w-0 truncate text-xs text-ink md:block"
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
                              <Text class="hidden min-w-0 truncate text-[11px] text-muted md:block">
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
                                  variant="outline"
                                  class="h-7 w-7"
                                  accessibilityLabel={shareRowActionLabel(capability())}
                                  disabled={!canRevokeShare(capability()) || revokePending() !== null}
                                  onPress={() => {
                                    void revokeShare(capability());
                                  }}
                                >
                                  <Icon name="Trash2" size={14} tone="ink" />
                                </Button>
                              </View>
                            </View>
                          )}
                        </Each>
                      </View>
                    }
                  >
                    <EmptyState
                      icon="Share2"
                      title="No shares yet"
                      description="Open a session and choose Create share to send a read-only link or grant a registered device access."
                      action={
                        <Button
                          size="sm"
                          variant="primary"
                          onPress={() => navigate({ name: "library" })}
                        >
                          <Text class="text-xs font-medium">Browse library</Text>
                        </Button>
                      }
                    />
                  </If>
                }
              >
                <EmptyState
                  icon="Share2"
                  title="Could not load shares"
                  description="The share list could not be read from the local daemon."
                  action={
                    <Button size="sm" variant="outline" onPress={shares.refetch}>
                      <Icon name="RefreshCw" size={14} tone="ink" />
                      <Text class="text-xs font-medium">Retry</Text>
                    </Button>
                  }
                />
              </If>
            }
          >
            <View class="p-4">
              <Skeleton class="h-64 w-full" />
            </View>
          </If>
        </Panel>
      </View>
    </PageScroll>
  );
}
