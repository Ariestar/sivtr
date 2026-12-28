import { effect, signal, Text, untracked, View } from "nsh";
import { errorTextOr } from "../console/common";
import { getAgentCatalog, type AgentCatalogEntry } from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Modal } from "../ui/dialog";
import { Icon } from "../ui/icon";
import { ScrollArea } from "../ui/scroll";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):\s*/, "");
}

function statusLabel(status: string): string {
  switch (status) {
    case "ready":
      return "Ready";
    case "sign_in":
      return "Sign in first";
    case "needs_adapter":
      return "Needs ACP adapter";
    case "not_installed":
      return "Not installed";
    default:
      return status;
  }
}

function statusVariant(status: string): "verified" | "warning" | "default" {
  if (status === "ready") return "verified";
  if (status === "sign_in" || status === "needs_adapter") return "warning";
  return "default";
}

function sourceLabel(source: string | null | undefined): string {
  switch (source) {
    case "native":
      return "Native ACP";
    case "adapter":
      return "ACP adapter";
    case "bunx":
      return "via bunx";
    case "npx":
      return "via npx";
    default:
      return "";
  }
}

function authLabel(auth: string): string {
  switch (auth) {
    case "signed_in":
      return "Signed in";
    case "signed_out":
      return "Signed out";
    default:
      return "";
  }
}

export type AgentConnectModalProps = {
  open: boolean;
  currentProvider: string;
  currentCommand: string;
  onClose: () => void;
  onConnect: (agent: AgentCatalogEntry) => void | Promise<void>;
  onAdvanced: () => void;
};

/**
 * T3-style provider onboarding: discover real local coding agents, show
 * non-interactive sign-in/adaptor state, and connect one in a single choice.
 */
export function AgentConnectModal(props: AgentConnectModalProps) {
  const agents = signal<AgentCatalogEntry[]>([]);
  const loading = signal(false);
  const busyId = signal("");
  const error = signal("");
  const reload = signal(0);
  let epoch = 0;

  effect(() => {
    if (!props.open) return;
    // `reload` is only read so Refresh triggers a new discovery request.
    reload();
    const current = ++epoch;
    untracked(() => {
      loading.set(true);
      error.set("");
    });
    void (async () => {
      try {
        const catalog = await getAgentCatalog();
        if (current !== epoch) return;
        untracked(() => {
          agents.set(Array.isArray(catalog.agents) ? catalog.agents : []);
          loading.set(false);
        });
      } catch (caught) {
        if (current !== epoch) return;
        untracked(() => {
          error.set(shortError(caught, "Could not inspect installed agents"));
          loading.set(false);
        });
      }
    })();
    return () => {
      epoch += 1;
    };
  });

  async function connect(agent: AgentCatalogEntry) {
    if (busyId() || agent.command.length === 0) return;
    busyId.set(agent.id);
    error.set("");
    try {
      await props.onConnect(agent);
    } catch (caught) {
      error.set(shortError(caught, `Could not connect ${agent.name}`));
    } finally {
      busyId.set("");
    }
  }

  return (
    <Modal
      open={props.open}
      title="Connect an agent"
      description="Pick a coding agent installed on this computer. sivtr uses your existing CLI sign-in and never stores credentials."
      onOpenChange={(open) => { if (!open) props.onClose(); }}
      footer={
        <View class="flex-row flex-wrap items-center gap-2">
          <Button
            variant="ghost"
            size="sm"
            testID="agent-catalog-refresh"
            disabled={loading()}
            busy={loading()}
            onPress={() => reload.update((value) => value + 1)}
          >
            <Icon name="RefreshCw" size={11} tone="ink" />
            <Text class="text-[12px] font-medium">Refresh</Text>
          </Button>
          <Button
            variant="ghost"
            size="sm"
            testID="agent-connect-advanced"
            onPress={props.onAdvanced}
          >
            <Icon name="Settings2" size={11} tone="ink" />
            <Text class="text-[12px] font-medium">Custom ACP command</Text>
          </Button>
          <View class="flex-1" />
          <Button variant="outline" size="sm" testID="agent-connect-close" onPress={props.onClose}>
            <Text class="text-[12px] font-medium">Close</Text>
          </Button>
        </View>
      }
    >
      <View testID="agent-connect-modal" class="gap-2">
        <If when={error().length > 0}>
          <Text
            testID="agent-connect-error"
            class="rounded-md border border-danger/30 bg-danger/10 px-2.5 py-1.5 text-[11px] leading-4 text-danger"
          >
            {error()}
          </Text>
        </If>
        <If when={loading() && agents().length === 0}>
          <View class="gap-1.5 py-3">
            <Text class="text-[12px] text-muted">Checking installed agents…</Text>
          </View>
        </If>
        <If when={!loading() && agents().length === 0 && error().length === 0}>
          <Text class="text-[12px] leading-5 text-muted">
            No supported local agents were discovered. Use Custom ACP command if your agent is installed elsewhere.
          </Text>
        </If>
        <ScrollArea class="max-h-[360px]" contentClass="gap-2 pr-1">
          <View class="gap-2">
            <Each of={agents()} key={(agent) => agent.id}>
              {(agent) => {
                const connected = () =>
                  props.currentProvider === agent().provider &&
                  props.currentCommand.trim().length > 0;
                const usable = () => agent().command.length > 0;
                const note = () => authLabel(agent().auth);
                return (
                  <View
                    testID={`agent-card-${agent().id}`}
                    class={cn(
                      "gap-2 rounded-lg border bg-card px-3 py-2.5",
                      connected() ? "border-verified/40" : "border-rule",
                    )}
                  >
                    <View class="min-w-0 flex-row items-start gap-2">
                      <View class="mt-0.5 h-7 w-7 shrink-0 flex-row items-center justify-center rounded-md border border-rule bg-surface">
                        <Icon name="Bot" size={14} tone="ink" />
                      </View>
                      <View class="min-w-0 flex-1 gap-0.5">
                        <View class="flex-row flex-wrap items-center gap-1.5">
                          <Text class="text-[13px] font-semibold text-ink">{agent().name}</Text>
                          <Badge variant={statusVariant(agent().status)} label={statusLabel(agent().status)} />
                          <If when={note().length > 0}>
                            <Badge
                              variant={agent().auth === "signed_in" ? "verified" : "default"}
                              label={note()}
                            />
                          </If>
                          <If when={connected()}>
                            <Badge variant="verified" label="Selected" />
                          </If>
                        </View>
                        <Text class="text-[11px] leading-4 text-muted">{agent().description}</Text>
                        <View class="flex-row flex-wrap items-center gap-1.5">
                          <If when={sourceLabel(agent().source).length > 0}>
                            <Text class="font-mono text-[10px] text-muted">
                              {sourceLabel(agent().source)}
                            </Text>
                          </If>
                          <If when={usable()}>
                            <Text
                              testID={`agent-command-${agent().id}`}
                              class="min-w-0 flex-1 truncate font-mono text-[10px] text-muted"
                            >
                              {agent().command.join(" ")}
                            </Text>
                          </If>
                        </View>
                        <If when={(agent().hint ?? "").length > 0}>
                          <Text
                            testID={`agent-hint-${agent().id}`}
                            class="text-[10px] leading-4 text-warn"
                          >
                            {agent().hint}
                          </Text>
                        </If>
                      </View>
                    </View>
                    <View class="flex-row flex-wrap items-center gap-2">
                      <Button
                        variant={connected() ? "outline" : "primary"}
                        size="sm"
                        testID={`connect-agent-${agent().id}`}
                        disabled={!usable() || busyId().length > 0}
                        busy={busyId() === agent().id}
                        onPress={() => {
                          void connect(agent());
                        }}
                      >
                        <Icon
                          name={agent().status === "sign_in" ? "KeyRound" : "Play"}
                          size={11}
                          tone={connected() || !usable() ? "ink" : "accent-ink"}
                        />
                        <Text class="text-[12px] font-medium">
                          {connected()
                            ? "Reconnect"
                            : agent().status === "sign_in"
                              ? "Use anyway"
                              : "Connect"}
                        </Text>
                      </Button>
                      <If when={agent().status === "sign_in"}>
                        <Text class="text-[10px] leading-4 text-muted">
                          Your CLI will still ask for sign-in if required.
                        </Text>
                      </If>
                    </View>
                  </View>
                );
              }}
            </Each>
          </View>
        </ScrollArea>
        <Text class="text-[10px] leading-4 text-muted">
          Connecting saves a local execution profile only; it carries no API keys, tokens, or execution consent.
        </Text>
      </View>
    </Modal>
  );
}
