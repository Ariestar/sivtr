import type { InputRef } from "nsh";
import { computed, effect, signal, Text, untracked, View } from "nsh";
import { focusMode, refreshDesk } from "../app/attention-state";
import { selectedTurns } from "../app/selection-state";
import {
  emptyRoomDraft,
  requestThreadRefresh,
  roomDrafts,
  startThreadStream,
  updateRoomDraft,
  type RoomComposerMode,
  type RoomDraft,
} from "../app/thread-state";
import { errorTextOr } from "../console/common";
import { CheckRow } from "../console/controls";
import { shortHash, splitCommandLine } from "../console/thread-model";
import {
  threadCall,
  type Run,
  type TerminalStartResult,
  type ThreadContinuePlan,
  type ThreadContinueStartResult,
} from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

function controlChars(value: string): boolean {
  return /[\u0000-\u001f\u007f]/.test(value);
}

export type RoomComposerProps = {
  threadId: string;
  viewingVersion?: string;
  versionId: string;
  headVersion: string;
  versionTurnIds: string[];
  activeRun: Run | null;
  canResume: boolean;
  focusRequest: number;
};

/**
 * Persistent Thread Room composer. Drafts are retained per Thread in
 * app/thread-state; independent stream jobs stay keyed by jobId and never
 * steal focus or toast when they finish in the background.
 */
export function RoomComposer(props: RoomComposerProps) {
  const draft = computed<RoomDraft>(() => {
    const stored = roomDrafts()[props.threadId];
    const base: RoomDraft = {
      ...emptyRoomDraft(),
      node: props.activeRun?.node_id || "local",
      cwd: props.activeRun?.cwd ?? "",
      provider: props.activeRun?.provider ?? "",
    };
    return { ...base, ...(stored ?? {}) };
  });

  function patch(next: Partial<RoomDraft>) {
    const threadId = props.threadId;
    const executionChanged = ["node", "mode", "command", "provider", "cwd", "participant", "terminalCommand"].some(key => key in next);
    updateRoomDraft(threadId, { ...draft(), ...next, ...(executionChanged ? { consent: false } : {}) });
    if (executionChanged || 'fresh' in next) planResult.set(null);
  }

  function setMode(mode: RoomComposerMode) {
    if (draft().mode !== mode) patch({ mode });
  }

  const sameThreadSelection = computed(() =>
    selectedTurns().filter((item) => item.threadId === props.threadId),
  );

  const seedTurnIds = computed<string[]>(() => {
    const threadId = props.threadId;
    const versionId = props.versionId;
    if (!threadId || !versionId) return [];
    const allowed = new Set(props.versionTurnIds);
    if (allowed.size === 0) return [];
    const seen = new Set<string>();
    const result: string[] = [];
    for (const item of selectedTurns()) {
      if (item.threadId !== threadId || item.versionId !== versionId) continue;
      if (!allowed.has(item.turnId) || seen.has(item.turnId)) continue;
      seen.add(item.turnId);
      result.push(item.turnId);
    }
    return result;
  });

  const planBusy = signal(false);
  const streamBusy = signal(false);
  const terminalBusy = signal(false);
  const error = signal("");
  const planResult = signal<ThreadContinuePlan | null>(null);

  let promptInput: InputRef | undefined;
  let handledFocusRequest = untracked(() => props.focusRequest);

  effect(() => {
    const request = props.focusRequest;
    if (request <= 0 || request === handledFocusRequest) return;
    handledFocusRequest = request;
    const threadId = untracked(() => props.threadId);
    queueMicrotask(() => {
      if (untracked(() => draft().mode) !== "agent") {
        updateRoomDraft(threadId, { mode: "agent" });
      }
      setTimeout(() => {
        promptInput?.focus();
      }, 0);
    });
  });

  function continueFields(): Record<string, unknown> | null {
    const current = draft();
    if (!current.consent) {
      error.set("Execution requires explicit consent");
      return null;
    }
    const command = splitCommandLine(current.command);
    if (command.length === 0) {
      error.set("Enter the ACP agent command (argv)");
      return null;
    }
    const cwd = current.cwd.trim();
    if (!cwd) {
      error.set("Enter an absolute cwd");
      return null;
    }
    const participant = current.participant.trim() || "main";
    if (participant.length > 128 || controlChars(participant)) {
      error.set("Participant must be 1–128 characters without control characters");
      return null;
    }
    const seeds = seedTurnIds();
    if (sameThreadSelection().length !== seeds.length) {
      error.set("Selected turns must belong to the version being sent. Review the selection first.");
      return null;
    }
    const fresh =
      sameThreadSelection().length > 0 || seeds.length > 0 ? true : current.fresh;
    const provider = current.provider.trim() || props.activeRun?.provider || undefined;
    return {
      thread: props.threadId,
      version: props.viewingVersion ?? undefined,
      node: current.node.trim() || "local",
      cwd,
      command,
      consent: true,
      provider,
      participant,
      fresh,
      turns: seeds.length > 0 ? seeds : undefined,
    };
  }

  async function planContinue() {
    if (planBusy()) return;
    error.set("");
    const base = continueFields();
    if (!base) return;
    planBusy.set(true);
    try {
      const result = await threadCall<ThreadContinuePlan>({
        op: "thread_continue_plan",
        ...base,
        prompt: draft().prompt.trim() || undefined,
      });
      planResult.set(result);
    } catch (caught) {
      error.set(shortError(caught, "Continue planning failed"));
    } finally {
      planBusy.set(false);
    }
  }

  async function startContinue() {
    if (streamBusy()) return;
    error.set("");
    const base = continueFields();
    if (!base) return;
    const owner = props.threadId;
    const prompt = draft().prompt.trim();
    if (!prompt) {
      error.set("Enter a prompt to continue this Thread");
      return;
    }
    streamBusy.set(true);
    try {
      const result = await threadCall<ThreadContinueStartResult>({
        op: "thread_continue_stream_start",
        ...base,
        prompt,
      });
      const jobId = result.job_id;
      if (!jobId) throw new Error("stream start returned no job id");
      const mode = String(result.mode ?? result.plan?.mode ?? "");
      const participant =
        typeof result.participant === "string" && result.participant
          ? result.participant
          : typeof base.participant === "string"
            ? base.participant
            : "main";
      startThreadStream(owner, jobId, mode, { participant });
      if (roomDrafts()[owner]?.prompt.trim() === prompt) updateRoomDraft(owner, { prompt: "", consent: false });
      planResult.set(null);
      requestThreadRefresh();
      void refreshDesk();
    } catch (caught) {
      error.set(shortError(caught, "Could not start live ACP session"));
    } finally {
      streamBusy.set(false);
    }
  }

  async function startTerminal() {
    if (terminalBusy()) return;
    error.set("");
    const current = draft();
    if (!current.consent) {
      error.set("Execution requires explicit consent");
      return;
    }
    const command = splitCommandLine(current.terminalCommand);
    if (command.length === 0) {
      error.set("Enter a terminal command");
      return;
    }
    const cwd = current.cwd.trim();
    if (!cwd) {
      error.set("Enter an absolute cwd");
      return;
    }
    const owner = props.threadId;
    terminalBusy.set(true);
    try {
      const result = await threadCall<TerminalStartResult>({
        op: "terminal_start",
        thread: props.threadId,
        cwd,
        command,
        consent: true,
      });
      if (!result.id) throw new Error("terminal start returned no id");
      if (roomDrafts()[owner]?.terminalCommand === current.terminalCommand) updateRoomDraft(owner, { terminalCommand: "", consent: false });
      requestThreadRefresh();
      void refreshDesk();
    } catch (caught) {
      error.set(shortError(caught, "Could not start terminal"));
    } finally {
      terminalBusy.set(false);
    }
  }

  const freshForced = () =>
    sameThreadSelection().length > 0 || seedTurnIds().length > 0;
  const freshChecked = () => freshForced() || draft().fresh;
  const activeRun = () => props.activeRun;
  const configure = signal(false);
  const details = () => !focusMode() || configure();
  const planMode = () => planResult()?.plan?.mode ?? planResult()?.mode ?? "";
  const planSession = () => planResult()?.plan?.session_id ?? "";

  return (
    <View
      testID="room-composer"
      class="shrink-0 flex-col gap-2 border-t border-rule bg-card px-4 py-3"
    >
      <View class="flex-row flex-wrap items-center gap-2">
        <View class="flex-row rounded-md border border-rule bg-surface p-0.5">
          <View
            testID="room-mode-agent"
            role="button"
            accessibilityLabel="Agent continuation"
            accessibilityState={{ selected: draft().mode === "agent" }}
            onPress={() => setMode("agent")}
            class={cn(
              "h-6 flex-row items-center gap-1 rounded-sm px-2 active:opacity-80",
              draft().mode === "agent" ? "bg-card text-ink" : "text-muted",
            )}
          >
            <Icon name="Bot" size={11} tone={draft().mode === "agent" ? "ink" : "muted"} />
            <Text class="text-[11px] font-medium">Agent</Text>
          </View>
          <View
            testID="room-mode-terminal"
            role="button"
            accessibilityLabel="Terminal session"
            accessibilityState={{ selected: draft().mode === "terminal" }}
            onPress={() => setMode("terminal")}
            class={cn(
              "h-6 flex-row items-center gap-1 rounded-sm px-2 active:opacity-80",
              draft().mode === "terminal" ? "bg-card text-ink" : "text-muted",
            )}
          >
            <Icon
              name="Terminal"
              size={11}
              tone={draft().mode === "terminal" ? "ink" : "muted"}
            />
            <Text class="text-[11px] font-medium">Terminal</Text>
          </View>
        </View>
        <Text class="text-[12px] font-semibold text-ink">
          {draft().mode === "agent"
            ? props.canResume
              ? "Resume agent session"
              : "Start new session from Version"
            : "Terminal session"}
        </Text>
        <If when={sameThreadSelection().length > 0}>
          <Badge
            variant="warning"
            label={`${seedTurnIds().length > 0 ? seedTurnIds().length : sameThreadSelection().length} selected Turn(s) · fresh`}
          />
        </If>
        <View class="flex-1" />
        <Text class="font-mono text-[10px] text-muted">
          Version {shortHash(props.versionId || props.headVersion, 8)}
        </Text>
      </View>

      <If when={draft().mode === "agent"}>
        <If when={focusMode()}>
          <Button variant="ghost" size="sm" testID="focus-run-settings" onPress={() => configure.set(!configure())}>
            <Text class="text-[12px] text-muted">{configure() ? "Hide settings" : "Execution settings"}</Text>
          </Button>
        </If>
        <If when={details()}>
        <View
          testID="run-banner"
          class={cn(
            "gap-1 rounded-md border px-2.5 py-1.5",
            activeRun()?.status === "running"
              ? "border-verified/30 bg-verified/10"
              : "border-rule bg-surface",
          )}
        >
          <If
            when={activeRun() !== null && activeRun() !== undefined}
            else={
              <View class="gap-0.5">
                <View class="flex-row flex-wrap items-center gap-2">
                  <Icon name="Bot" size={12} tone="muted" />
                  <Text class="text-[11px] font-semibold text-ink">No agent Run yet</Text>
                  <Text class="text-[10px] text-muted">
                    Continuing starts a new agent session seeded from explicit Turns.
                  </Text>
                </View>
              </View>
            }
          >
            <View class="flex-row flex-wrap items-center gap-2">
              <Icon
                name={activeRun()?.status === "running" ? "LoaderCircle" : "Bot"}
                size={12}
                tone={activeRun()?.status === "running" ? "verified" : "muted"}
                class={activeRun()?.status === "running" ? "animate-spin" : undefined}
              />
              <Text class="text-[11px] font-semibold text-ink">Agent Run</Text>
              <Badge
                variant={
                  activeRun()?.status === "failed"
                    ? "danger"
                    : activeRun()?.status === "cancelled"
                      ? "warning"
                      : activeRun()?.status === "running"
                        ? "verified"
                        : "default"
                }
                label={activeRun()?.status ?? "idle"}
              />
              <Text class="font-mono text-[10px] text-ink">
                {activeRun()?.provider} · session {activeRun()?.session_id ?? "starting"}
              </Text>
            </View>
            <Text class="font-mono text-[10px] text-muted">
              node {activeRun()?.node_id} · cwd {activeRun()?.cwd} · base{" "}
              {shortHash(activeRun()?.base_version, 10)} · last{" "}
              {shortHash(activeRun()?.last_version, 10)}
            </Text>
          </If>
        </View>

        </If>
        <TextInput
          ref={(node) => {
            promptInput = node;
          }}
          testID="continue-prompt"
          accessibilityLabel="Continue prompt"
          multiline
          class="min-h-[60px]"
          placeholder="Ask the agent to continue this Thread…"
          value={draft().prompt}
          onChange={(value) => patch({ prompt: value })}
        />

        <If when={details()}>
        <View class="grid grid-cols-2 gap-2 md:grid-cols-4">
          <View class="gap-0.5">
            <Text class="text-[10px] text-muted">Participant</Text>
            <TextInput
              testID="room-participant"
              accessibilityLabel="Participant"
              placeholder="main"
              value={draft().participant}
              onChange={(value) => patch({ participant: value })}
            />
          </View>
          <View class="gap-0.5">
            <Text class="text-[10px] text-muted">Node target</Text>
            <TextInput
              testID="continue-node"
              accessibilityLabel="Node target"
              placeholder="local"
              value={draft().node}
              onChange={(value) => patch({ node: value })}
            />
          </View>
          <View class="gap-0.5">
            <Text class="text-[10px] text-muted">Provider</Text>
            <TextInput
              testID="continue-provider"
              accessibilityLabel="Continue provider"
              placeholder="codex"
              value={draft().provider}
              onChange={(value) => patch({ provider: value })}
            />
          </View>
          <View class="gap-0.5">
            <Text class="text-[10px] text-muted">Absolute cwd</Text>
            <TextInput
              testID="continue-cwd"
              accessibilityLabel="Absolute cwd"
              placeholder="/absolute/path"
              value={draft().cwd}
              onChange={(value) => patch({ cwd: value })}
            />
          </View>
        </View>

        <View class="gap-0.5">
          <Text class="text-[10px] text-muted">ACP agent command (argv)</Text>
          <TextInput
            testID="continue-command"
            accessibilityLabel="ACP agent command"
            placeholder="codex-acp --stdio"
            value={draft().command}
            onChange={(value) => patch({ command: value })}
          />
        </View>

        </If>
        <View class="flex-row flex-wrap items-center gap-3">
          <CheckRow
            testID="room-fresh"
            checked={freshChecked()}
            disabled={freshForced()}
            onChange={(checked) => patch({ fresh: checked })}
            label="Fresh session"
            text="Fresh session (no resume)"
          />
          <CheckRow
            testID="continue-consent"
            checked={draft().consent}
            onChange={(checked) => patch({ consent: checked })}
            label="I consent to execution on this node target"
          />
          <View class="flex-1" />
          <Button
            variant="outline"
            size="sm"
            testID="continue-plan"
            disabled={planBusy()}
            busy={planBusy()}
            onPress={() => {
              void planContinue();
            }}
          >
            <Text class="text-[12px] font-medium">Plan only</Text>
          </Button>
          <Button
            variant="primary"
            size="sm"
            testID="continue-stream-start"
            disabled={streamBusy()}
            busy={streamBusy()}
            onPress={() => {
              void startContinue();
            }}
          >
            <Icon name="Play" size={12} tone="accent-ink" />
            <Text class="text-[12px] font-medium">Send</Text>
          </Button>
        </View>

        <If when={sameThreadSelection().length > 0}>
          <Text testID="room-seed-info" class="text-[10px] leading-4 text-warn">
            Independent reference: {sameThreadSelection().length} selected Turn(s) from
            this Thread — fresh: true is sent
            {seedTurnIds().length > 0
              ? ` with ${seedTurnIds().length} Turn(s) as the replay seed`
              : " so the existing session is not resumed"}
            .
          </Text>
        </If>
      </If>

      <If when={draft().mode === "terminal"}>
        <View class="grid grid-cols-1 gap-2 md:grid-cols-2">
          <View class="gap-0.5">
            <Text class="text-[10px] text-muted">Absolute cwd</Text>
            <TextInput
              testID="continue-cwd"
              accessibilityLabel="Terminal cwd"
              placeholder="/absolute/path"
              value={draft().cwd}
              onChange={(value) => patch({ cwd: value })}
            />
          </View>
          <View class="gap-0.5">
            <Text class="text-[10px] text-muted">Terminal command (argv)</Text>
            <TextInput
              testID="room-terminal-command"
              accessibilityLabel="Terminal command"
              placeholder="git status"
              value={draft().terminalCommand}
              onChange={(value) => patch({ terminalCommand: value })}
            />
          </View>
        </View>
        <View class="flex-row flex-wrap items-center gap-3">
          <CheckRow
            testID="continue-consent"
            checked={draft().consent}
            onChange={(checked) => patch({ consent: checked })}
            label="I consent to running this terminal command on this node target"
          />
          <View class="flex-1" />
          <Button
            variant="primary"
            size="sm"
            testID="room-terminal-start"
            disabled={terminalBusy()}
            busy={terminalBusy()}
            onPress={() => {
              void startTerminal();
            }}
          >
            <Icon name="Terminal" size={12} tone="accent-ink" />
            <Text class="text-[12px] font-medium">Start terminal</Text>
          </Button>
        </View>
        <Text class="text-[10px] leading-4 text-muted">
          Terminal sessions start as a root activity owned by this Thread; output,
          input and stop controls are available from Inspect on that activity.
        </Text>
      </If>

      <If when={error().length > 0}>
        <Text
          testID="room-composer-error"
          class="rounded-md border border-danger/30 bg-danger/10 px-2.5 py-1.5 text-[11px] leading-4 text-danger"
        >
          {error()}
        </Text>
      </If>

      <If when={planResult() !== null}>
        <View
          testID="continue-plan-result"
          class="gap-1 rounded-md border border-verified/30 bg-verified/10 px-2.5 py-1.5"
        >
          <Text class="text-[11px] font-semibold text-ink">
            Plan: {planMode()} ({planResult()?.plan?.reason || planResult()?.reason || "ready"})
          </Text>
          <Text class="font-mono text-[10px] text-muted">
            provider {planResult()?.plan?.provider}
            {planMode() === "resume"
              ? ` · resume session ${planSession()}`
              : planMode() === "resume_with_delta"
                ? ` · resume session ${planSession()} with ${planResult()?.plan?.delta_turn_ids.length ?? 0} delta Turn(s)`
                : " · new agent session (replay seed from selected Turns)"}
            {` · participant ${planResult()?.plan?.participant ?? planResult()?.participant ?? "main"}`}
          </Text>
          <If when={(planResult()?.plan?.seed_turn_ids.length ?? 0) > 0}>
            <Text class="font-mono text-[10px] text-muted">
              seed {planResult()?.plan?.seed_turn_ids.length} Turn(s) ·{" "}
              {(planResult()?.plan?.seed_turn_ids ?? []).map((turn) => shortHash(turn, 8)).join(" · ")}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}
