import type { InputRef } from "nsh";
import { computed, effect, signal, Text, untracked, View, windowSize } from "nsh";
import { focusMode, refreshDesk } from "../app/attention-state";
import { isReferenceHandoff, selectedTurns } from "../app/selection-state";
import {
  cancelThreadStream,
  continueRequestFields,
  deleteExecutionProfile,
  draftPatchFromProfile,
  emptyRoomDraft,
  ensureExecutionProfilesLoaded,
  executionProfiles,
  joinCommandLine,
  readMcpServers,
  requestThreadRefresh,
  roomDrafts,
  saveExecutionProfile,
  startThreadStream,
  streamJobs,
  turnReferenceAddress,
  updateRoomDraft,
  type ExecutionProfile,
  type McpServerDraft,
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
import type { AgentCatalogEntry } from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";
import { toast } from "../ui/toast";
import { AgentConnectModal } from "./agent-connect";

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
  /** Local working directory recorded for this Thread, used as the default cwd. */
  workspacePath?: string;
};

type ReferencePreviewState = {
  signature: string;
  references: string[];
  text: string;
  digest: string;
  confirmed: boolean;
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
      cwd: props.activeRun?.cwd || props.workspacePath || "",
      provider: props.activeRun?.provider || "",
    };
    const merged: RoomDraft = { ...base, ...(stored ?? {}) };
    if (!merged.cwd.trim() && props.workspacePath?.trim()) merged.cwd = props.workspacePath;
    return merged;
  });

  const planBusy = signal(false);
  const streamBusy = signal(false);
  const terminalBusy = signal(false);
  const stopping = signal(false);
  const error = signal("");
  const planResult = signal<ThreadContinuePlan | null>(null);
  const agentModal = signal(false);
  const settingsOpen = signal(false);
  const configure = signal(false);
  const selectedProfileId = signal("");
  const profileName = signal("");
  const profileBusy = signal(false);
  const previewBusy = signal(false);
  const previewState = signal<ReferencePreviewState | null>(null);
  let previewEpoch = 0;
  let previewSignatureSeen = "";

  const runningJob = computed(() => {
    const jobs = Object.values(streamJobs())
      .filter((job) => job.threadId === props.threadId && job.status === "running")
      .sort((left, right) => left.seq - right.seq);
    return jobs[jobs.length - 1];
  });

  void ensureExecutionProfilesLoaded();

  function patch(next: Partial<RoomDraft>) {
    const threadId = props.threadId;
    const executionChanged = [
      "node",
      "mode",
      "command",
      "provider",
      "cwd",
      "participant",
      "terminalCommand",
      "mcpServers",
    ].some((key) => key in next);
    if (["provider", "command", "mcpServers"].some((key) => key in next)) {
      selectedProfileId.set("");
    }
    updateRoomDraft(threadId, {
      ...draft(),
      ...next,
      ...(executionChanged ? { consent: false } : {}),
    });
    if (executionChanged || "fresh" in next) planResult.set(null);
  }

  function setMode(mode: RoomComposerMode) {
    if (draft().mode !== mode) patch({ mode });
  }

  const sameThreadSelection = computed(() =>
    selectedTurns().filter((item) => item.threadId === props.threadId),
  );

  // Terminal-history handoffs stay pinned references even in the source Thread.
  const referenceIntent = computed(() => isReferenceHandoff(props.threadId, selectedTurns()));

  const seedTurnIds = computed<string[]>(() => {
    const threadId = props.threadId;
    const versionId = props.versionId;
    if (!threadId || !versionId || referenceIntent()) return [];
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

  const referenceTargets = computed(() => {
    const selected = selectedTurns();
    if (referenceIntent()) return selected;
    const threadId = props.threadId;
    return selected.some((item) => item.threadId !== threadId) ? selected : [];
  });

  const referenceAddresses = computed<string[] | null>(() => {
    const targets = referenceTargets();
    if (targets.length === 0) return [];
    const addresses: string[] = [];
    const seen = new Set<string>();
    for (const item of targets) {
      const address = turnReferenceAddress(item);
      if (!address) return null;
      if (seen.has(address)) continue;
      seen.add(address);
      addresses.push(address);
    }
    return addresses;
  });

  const referenceSignature = computed(() => {
    const addresses = referenceAddresses();
    if (addresses === null) {
      return `invalid\n${props.threadId}\n${props.viewingVersion ?? ""}\n${props.versionId}\n${props.headVersion}`;
    }
    if (addresses.length === 0) return "";
    return [
      props.threadId,
      props.viewingVersion ?? "",
      props.versionId,
      props.headVersion,
      ...addresses,
    ].join("\n");
  });

  const visiblePreview = computed<ReferencePreviewState | null>(() => {
    const current = previewState();
    const addresses = referenceAddresses();
    if (!current || !addresses || current.signature !== referenceSignature()) {
      return null;
    }
    if (
      current.references.length !== addresses.length ||
      current.references.some((reference, index) => reference !== addresses[index])
    ) {
      return null;
    }
    return current;
  });

  const configExpanded = computed(() => (focusMode() ? configure() : settingsOpen()));
  const details = () => configExpanded();
  const profileLabel = (profile: ExecutionProfile) =>
    profile.provider ? `${profile.name} · ${profile.provider}` : profile.name;
  const configSummary = computed(() => {
    const current = draft();
    const provider = current.provider.trim() || props.activeRun?.provider || "Agent";
    const profile = executionProfiles().find((item) => item.id === selectedProfileId());
    const connected = current.command.trim().length > 0;
    const mcpCount = readMcpServers(current.mcpServers).servers.length;
    const where = current.node.trim() && current.node.trim() !== "local" ? current.node.trim() : "Local";
    const agentLabel = profile ? profile.name : connected ? provider : "No agent connected";
    return `${agentLabel} · ${where}${connected ? "" : " · connect an agent"}${mcpCount > 0 ? ` · ${mcpCount} MCP` : ""}`;
  });
  const selectionBadge = computed(() => {
    const references = referenceAddresses()?.length ?? 0;
    if (references > 0) return `${references} referenced Turn(s) · fresh`;
    if (sameThreadSelection().length > 0) {
      const seeds = seedTurnIds().length;
      return `${seeds > 0 ? seeds : sameThreadSelection().length} selected Turn(s) · fresh`;
    }
    return "";
  });

  // Identity of the inputs a plan was requested for; late responses are dropped.
  const inputRevision = computed(() => {
    const current = draft();
    const addresses = referenceAddresses();
    const preview = visiblePreview();
    return JSON.stringify([
      props.threadId,
      props.viewingVersion ?? null,
      props.versionId,
      props.headVersion,
      props.versionTurnIds,
      referenceIntent(),
      current.mode,
      current.prompt,
      current.participant,
      current.node,
      current.cwd,
      current.provider,
      current.command,
      current.fresh,
      current.terminalCommand,
      current.mcpServers,
      selectedTurns().map((item) => item.key),
      addresses,
      preview ? [preview.signature, preview.digest, preview.confirmed] : null,
      seedTurnIds(),
    ]);
  });

  let promptInput: InputRef | undefined;
  let handledFocusRequest = untracked(() => props.focusRequest);

  effect(() => {
    // Any selection or Version change invalidates an existing reference preview.
    const signature = referenceSignature();
    if (signature === previewSignatureSeen) return;
    previewSignatureSeen = signature;
    previewEpoch += 1;
    untracked(() => {
      previewBusy.set(false);
      previewState.set(null);
      planResult.set(null);
    });
  });

  let planRevisionSeen = "";
  effect(() => {
    // Discard a displayed plan when execution settings, selection or Version change.
    const revision = inputRevision();
    if (revision === planRevisionSeen) return;
    planRevisionSeen = revision;
    untracked(() => {
      planResult.set(null);
    });
  });

  let settingsThread = untracked(() => props.threadId);
  effect(() => {
    const threadId = props.threadId;
    if (threadId === settingsThread) return;
    settingsThread = threadId;
    const hasCommand = untracked(() => draft().command.trim().length > 0);
    untracked(() => {
      settingsOpen.set(false);
      configure.set(false);
      selectedProfileId.set("");
      profileName.set("");
    });
  });

  effect(() => {
    const request = props.focusRequest;
    if (request <= 0 || request === handledFocusRequest) return;
    handledFocusRequest = request;
    const threadId = untracked(() => props.threadId);
    queueMicrotask(() => {
      if (untracked(() => draft().mode) !== "agent") {
        updateRoomDraft(threadId, { mode: "agent", consent: false });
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
    const mcp = readMcpServers(current.mcpServers);
    if (mcp.error) {
      error.set(mcp.error);
      return null;
    }
    const addresses = referenceAddresses();
    if (addresses === null) {
      error.set("Selected Turn references need a Thread, Version and Turn id");
      return null;
    }
    if (addresses.length > 32) {
      error.set("Select at most 32 referenced Turns");
      return null;
    }
    const provider = current.provider.trim() || props.activeRun?.provider || undefined;
    const base = {
      threadId: props.threadId,
      version: props.viewingVersion ?? undefined,
      node: current.node.trim() || "local",
      cwd,
      command,
      provider,
      participant,
      mcpServers: mcp.servers,
    };
    if (addresses.length > 0) {
      const approved = visiblePreview();
      if (!approved) {
        error.set("Preview the selected Turn references before planning or sending");
        return null;
      }
      if (!approved.confirmed) {
        error.set("Confirm the reference preview before planning or sending");
        return null;
      }
      return continueRequestFields({
        ...base,
        fresh: true,
        references: addresses,
        referenceDigest: approved.digest,
      });
    }
    const seeds = seedTurnIds();
    if (sameThreadSelection().length !== seeds.length) {
      error.set("Selected turns must belong to the version being sent. Review the selection first.");
      return null;
    }
    const fresh =
      sameThreadSelection().length > 0 || seeds.length > 0 ? true : current.fresh;
    return continueRequestFields({
      ...base,
      fresh,
      seeds,
    });
  }

  function toggleSettings() {
    if (focusMode()) configure.set(!configure());
    else settingsOpen.set(!settingsOpen());
  }

  function applyProfile(profile: ExecutionProfile) {
    error.set("");
    patch(draftPatchFromProfile(profile));
    selectedProfileId.set(profile.id);
    settingsOpen.set(false);
    configure.set(false);
  }

  async function saveCurrentProfile() {
    if (profileBusy()) return;
    error.set("");
    const mcp = readMcpServers(draft().mcpServers);
    if (mcp.error) {
      error.set(mcp.error);
      return;
    }
    const provider = draft().provider.trim() || props.activeRun?.provider || "";
    profileBusy.set(true);
    try {
      const result = await saveExecutionProfile({
        name: profileName(),
        provider,
        argv: splitCommandLine(draft().command),
        mcpServers: mcp.servers,
      });
      if (!result.ok) {
        error.set(result.error);
        return;
      }
      profileName.set("");
      selectedProfileId.set(result.profile.id);
    } catch (caught) {
      error.set(shortError(caught, "Could not save execution profile"));
    } finally {
      profileBusy.set(false);
    }
  }

  async function removeProfile(id: string) {
    if (!id || profileBusy()) return;
    error.set("");
    profileBusy.set(true);
    try {
      const result = await deleteExecutionProfile(id);
      if (!result.ok) {
        error.set(result.error);
        return;
      }
      if (selectedProfileId() === id) selectedProfileId.set("");
    } catch (caught) {
      error.set(shortError(caught, "Could not delete execution profile"));
    } finally {
      profileBusy.set(false);
    }
  }

  async function connectAgent(agent: AgentCatalogEntry) {
    if (!agent || agent.command.length === 0) {
      throw new Error("This agent has no runnable ACP command");
    }
    const current = draft();
    const mcp = readMcpServers(current.mcpServers);
    const saved = await saveExecutionProfile({
      name: agent.name,
      provider: agent.provider,
      argv: agent.command,
      mcpServers: mcp.error ? [] : mcp.servers,
    });
    if (!saved.ok) throw new Error(saved.error);
    patch({
      provider: agent.provider,
      command: joinCommandLine(agent.command),
      ...(current.cwd.trim() || !props.workspacePath?.trim() ? {} : { cwd: props.workspacePath }),
    });
    selectedProfileId.set(saved.profile.id);
    planResult.set(null);
    agentModal.set(false);
    toast.success(`${agent.name} connected`);
  }

  function addMcpServer() {
    patch({
      mcpServers: [...draft().mcpServers, { name: "", command: "", args: "" }],
    });
  }

  function updateMcpServer(index: number, update: Partial<McpServerDraft>) {
    patch({
      mcpServers: draft().mcpServers.map((row, rowIndex) =>
        rowIndex === index ? { ...row, ...update } : row,
      ),
    });
  }

  function removeMcpServer(index: number) {
    patch({
      mcpServers: draft().mcpServers.filter((_, rowIndex) => rowIndex !== index),
    });
  }

  async function previewReferences() {
    if (previewBusy()) return;
    error.set("");
    const addresses = referenceAddresses();
    if (addresses === null) {
      error.set("Selected Turn references need a Thread, Version and Turn id");
      return;
    }
    if (addresses.length === 0) {
      error.set("Select Turns to preview references");
      return;
    }
    if (addresses.length > 32) {
      error.set("Select at most 32 referenced Turns");
      return;
    }
    const signature = referenceSignature();
    const epoch = ++previewEpoch;
    previewBusy.set(true);
    try {
      const result = await threadCall<{ text: string; digest: string }>({
        op: "attention_preview",
        references: addresses,
      });
      if (epoch !== previewEpoch || signature !== referenceSignature()) return;
      const digest = typeof result?.digest === "string" ? result.digest.trim() : "";
      if (typeof result?.text !== "string" || !digest) {
        throw new Error("Reference preview returned an incomplete response");
      }
      previewState.set({
        signature,
        references: addresses,
        text: result.text,
        digest,
        confirmed: false,
      });
      planResult.set(null);
    } catch (caught) {
      if (epoch === previewEpoch && signature === referenceSignature()) {
        previewState.set(null);
        error.set(shortError(caught, "Reference preview failed"));
      }
    } finally {
      if (epoch === previewEpoch) previewBusy.set(false);
    }
  }

  function confirmPreview(checked: boolean) {
    const current = previewState();
    if (!current || current.signature !== referenceSignature()) return;
    previewState.set({ ...current, confirmed: checked });
    planResult.set(null);
  }

  async function planContinue() {
    if (planBusy()) return;
    error.set("");
    const base = continueFields();
    if (!base) return;
    const revision = inputRevision();
    planBusy.set(true);
    try {
      const result = await threadCall<ThreadContinuePlan>({
        op: "thread_continue_plan",
        ...base,
        prompt: draft().prompt.trim() || undefined,
      });
      if (revision !== inputRevision()) return;
      planResult.set(result);
    } catch (caught) {
      if (revision === inputRevision()) {
        error.set(shortError(caught, "Continue planning failed"));
      }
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
      previewEpoch += 1;
      previewState.set(null);
      previewBusy.set(false);
      settingsOpen.set(false);
      configure.set(false);
      requestThreadRefresh();
      void refreshDesk();
    } catch (caught) {
      error.set(shortError(caught, "Could not start live ACP session"));
    } finally {
      streamBusy.set(false);
    }
  }

  async function stopRunning() {
    const job = runningJob();
    if (!job || stopping() || job.cancelRequested) return;
    stopping.set(true);
    error.set("");
    try {
      await cancelThreadStream(job.jobId);
    } catch (caught) {
      error.set(shortError(caught, "Could not stop the running turn"));
    } finally {
      stopping.set(false);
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

  const freshForced = () => selectedTurns().length > 0;
  const freshChecked = () => freshForced() || draft().fresh;
  const activeRun = () => props.activeRun;
  const planMode = () => planResult()?.plan?.mode ?? planResult()?.mode ?? "";
  const planSession = () => planResult()?.plan?.session_id ?? "";

  return (
    <View
      testID="room-composer"
      class="mx-3 mb-3 shrink-0 flex-col gap-2 rounded-xl border border-rule bg-card px-3 py-2.5"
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
        <If when={configExpanded() || draft().mode === "terminal"}>
          <Text class="text-[12px] font-semibold text-ink">
            {draft().mode === "agent"
              ? props.canResume
                ? "Resume agent session"
                : "Start new session from Version"
              : "Terminal session"}
          </Text>
        </If>
        <If when={selectionBadge().length > 0}>
          <Badge variant="warning" label={selectionBadge()} />
        </If>
        <View class="flex-1" />
        <If when={configExpanded()}>
          <Text class="font-mono text-[10px] text-muted">
            Version {shortHash(props.versionId || props.headVersion, 8)}
          </Text>
        </If>
      </View>

      <If when={draft().mode === "agent"}>
        <View class="flex-row flex-wrap items-center gap-2">
          <Button
            variant={draft().command.trim() ? "ghost" : "outline"}
            size="sm"
            testID="agent-connect-open"
            onPress={() => agentModal.set(true)}
          >
            <Icon name="Bot" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">
              {draft().command.trim() ? "Change agent" : "Connect agent"}
            </Text>
          </Button>
          <Button variant="ghost" size="sm" testID="focus-run-settings" onPress={toggleSettings}>
            <Text class="text-[12px] text-muted">
              {configExpanded() ? "Hide settings" : "Execution settings"}
            </Text>
          </Button>
          <If when={!configExpanded()}>
            <Text
              testID="room-config-summary"
              class="min-w-0 flex-1 truncate font-mono text-[10px] text-muted"
            >
              {configSummary()}
            </Text>
          </If>
        </View>
        <TextInput
          ref={(node) => {
            promptInput = node;
          }}
          testID="continue-prompt"
          accessibilityLabel="Continue prompt"
          multiline
          class="min-h-[60px] max-h-[90px]"
          placeholder={
            draft().command.trim()
              ? "Ask the agent anything…"
              : "Connect an agent, then describe the work…"
          }
          value={draft().prompt}
          onChange={(value) => patch({ prompt: value })}
        />

        <If when={details() || referenceTargets().length > 0}>
          <ScrollArea testID="room-settings-scroll"
            class={windowSize().height < 720 ? "max-h-[126px] shrink-0" : "max-h-[216px] shrink-0"}
            contentClass="gap-2 pr-1">
            <If when={!focusMode()}>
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

            <View class="gap-1.5 rounded-md border border-rule bg-surface px-2.5 py-2">
              <View class="flex-row flex-wrap items-center gap-2">
                <Text class="text-[11px] font-semibold text-ink">Execution profiles</Text>
                <Text class="text-[10px] leading-4 text-muted">
                  Local to this device. Do not store API keys, tokens or other secrets;
                  one-time consent is never saved.
                </Text>
              </View>
              <View class="flex-row flex-wrap items-center gap-2">
                <If
                  when={executionProfiles().length > 0}
                  else={
                    <Text class="text-[11px] text-muted">
                      No saved profiles yet — save the current provider, argv and MCP servers.
                    </Text>
                  }
                >
                  <Each of={executionProfiles()} key={(profile) => profile.id}>
                    {(profile) => (
                      <View class="flex-row items-center gap-0.5 rounded-md border border-rule bg-card px-1 py-0.5">
                        <Button
                          variant="ghost"
                          size="sm"
                          testID={`room-profile-apply-${profile().id}`}
                          accessibilityLabel={`Use profile ${profile().name}`}
                          disabled={profileBusy()}
                          onPress={() => applyProfile(profile())}
                        >
                          <Text class="text-[11px] font-medium text-ink">
                            {profileLabel(profile())}
                          </Text>
                        </Button>
                        <Button
                          variant="ghost"
                          size="sm"
                          testID={`room-profile-delete-${profile().id}`}
                          accessibilityLabel={`Delete profile ${profile().name}`}
                          disabled={profileBusy()}
                          onPress={() => {
                            void removeProfile(profile().id);
                          }}
                        >
                          <Icon name="Trash2" size={11} tone="muted" />
                          <Text class="text-[10px] text-muted">Delete</Text>
                        </Button>
                      </View>
                    )}
                  </Each>
                </If>
              </View>
              <View class="flex-row flex-wrap items-center gap-2">
                <View class="min-w-[140px] flex-1">
                  <TextInput
                    testID="room-profile-name"
                    accessibilityLabel="Profile name"
                    placeholder="Profile name"
                    maxLength={128}
                    value={profileName()}
                    onChange={(value) => profileName.set(value)}
                  />
                </View>
                <Button
                  variant="outline"
                  size="sm"
                  testID="room-profile-save"
                  disabled={profileBusy()}
                  busy={profileBusy()}
                  onPress={() => {
                    void saveCurrentProfile();
                  }}
                >
                  <Text class="text-[12px] font-medium">Save profile</Text>
                </Button>
              </View>
            </View>

            <View class="gap-1.5">
              <View class="flex-row flex-wrap items-center gap-2">
                <Text class="text-[10px] text-muted">MCP stdio servers (optional)</Text>
                <Button
                  variant="outline"
                  size="sm"
                  testID="room-mcp-add"
                  onPress={addMcpServer}
                >
                  <Icon name="Plus" size={11} tone="ink" />
                  <Text class="text-[11px] font-medium">Add server</Text>
                </Button>
              </View>
              <If when={draft().mcpServers.length > 0}>
                <Each of={draft().mcpServers} key="index">
                  {(row, index) => (
                    <View class="grid grid-cols-1 gap-2 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1fr)_auto] md:items-end">
                      <View class="gap-0.5">
                        <Text class="text-[10px] text-muted">MCP name</Text>
                        <TextInput
                          testID={`room-mcp-name-${index()}`}
                          accessibilityLabel={`MCP server ${index() + 1} name`}
                          placeholder="context7"
                          value={row().name}
                          onChange={(value) => updateMcpServer(index(), { name: value })}
                        />
                      </View>
                      <View class="gap-0.5">
                        <Text class="text-[10px] text-muted">MCP command</Text>
                        <TextInput
                          testID={`room-mcp-command-${index()}`}
                          accessibilityLabel={`MCP server ${index() + 1} command`}
                          placeholder="npx"
                          value={row().command}
                          onChange={(value) => updateMcpServer(index(), { command: value })}
                        />
                      </View>
                      <View class="gap-0.5">
                        <Text class="text-[10px] text-muted">MCP args</Text>
                        <TextInput
                          testID={`room-mcp-args-${index()}`}
                          accessibilityLabel={`MCP server ${index() + 1} args`}
                          placeholder="-y @upstash/context7-mcp"
                          value={row().args}
                          onChange={(value) => updateMcpServer(index(), { args: value })}
                        />
                      </View>
                      <Button
                        variant="ghost"
                        size="icon"
                        testID={`room-mcp-remove-${index()}`}
                        accessibilityLabel={`Remove MCP server ${index() + 1}`}
                        onPress={() => removeMcpServer(index())}
                      >
                        <Icon name="Trash2" size={12} tone="muted" />
                      </Button>
                    </View>
                  )}
                </Each>
              </If>
            </View>

            </If>
            <If when={referenceTargets().length > 0}>
              <View
                testID="room-reference-panel"
                class="gap-1.5 rounded-md border border-warn/30 bg-warn/10 px-2.5 py-1.5"
              >
                <View class="flex-row flex-wrap items-center gap-2">
                  <Icon name="Link2" size={12} tone="warn" />
                  <Text class="text-[11px] font-semibold text-ink">
                    {referenceIntent()
                      ? "Pinned terminal-history references"
                      : "Explicit cross-Thread references"}
                  </Text>
                  <Badge
                    variant="warning"
                    label={`${referenceAddresses()?.length ?? 0} reference(s) · fresh`}
                  />
                  <View class="flex-1" />
                  <Button
                    variant="outline"
                    size="sm"
                    testID="room-reference-preview"
                    disabled={previewBusy() || referenceAddresses() === null}
                    busy={previewBusy()}
                    onPress={() => {
                      void previewReferences();
                    }}
                  >
                    <Icon name="Eye" size={11} tone="ink" />
                    <Text class="text-[12px] font-medium">
                      {visiblePreview() ? "Preview again" : "Preview references"}
                    </Text>
                  </Button>
                </View>
                <Text class="text-[10px] leading-4 text-muted">
                  Review the text below. Sending starts a new session and saves this text in the destination Thread.
                </Text>
                <If when={referenceIntent()}>
                  <Text
                    testID="room-reference-handoff"
                    class="text-[10px] leading-4 text-warn"
                  >
                    Pinned from Terminal history — these Turns stay references even in their
                    own Thread; preview and confirm before sending.
                  </Text>
                </If>
                <If
                  when={referenceAddresses() !== null}
                  else={
                    <Text class="text-[10px] text-danger">
                      Selected Turns need Thread, Version and Turn ids before previewing.
                    </Text>
                  }
                >
                  <Each of={referenceAddresses() ?? []} key={(reference) => reference}>
                    {(reference) => (
                      <Text class="min-w-0 font-mono text-[10px] leading-4 text-ink">
                        {reference()}
                      </Text>
                    )}
                  </Each>
                </If>
                <If when={visiblePreview()}>
                  {(preview) => (
                    <View class="gap-1.5">
                      <ScrollArea class="max-h-[140px] border border-rule rounded-md bg-card px-2 py-1.5">
                        <Text
                          testID="room-reference-preview-text"
                          class="text-[11px] leading-4 text-ink"
                        >
                          {preview().text}
                        </Text>
                      </ScrollArea>
                      <Text
                        testID="room-reference-digest"
                        class="font-mono text-[10px] leading-4 text-muted"
                      >
                        digest {preview().digest}
                      </Text>
                      <CheckRow
                        testID="room-reference-confirm"
                        checked={preview().confirmed}
                        onChange={(checked) => confirmPreview(checked)}
                        label="Confirm these referenced Turns for planning and sending"
                      />
                    </View>
                  )}
                </If>
                <If
                  when={
                    visiblePreview() === null &&
                    (referenceAddresses()?.length ?? 0) > 0
                  }
                >
                  <Text class="text-[10px] leading-4 text-warn">
                    Preview and confirm the selected references before Plan or Send.
                  </Text>
                </If>
              </View>
            </If>
          </ScrollArea>
        </If>
        <View class="flex-row flex-wrap items-center gap-3">
          <If when={configExpanded()}>
            <CheckRow
              testID="room-fresh"
              checked={freshChecked()}
              disabled={freshForced()}
              onChange={(checked) => patch({ fresh: checked })}
              label="Fresh session"
              text="Fresh session (no resume)"
            />
          </If>
          <CheckRow
            testID="continue-consent"
            checked={draft().consent}
            onChange={(checked) => patch({ consent: checked })}
            label="I consent to execution on this node target"
          />
          <View class="flex-1" />
          <If when={configExpanded()}>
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
          </If>
          <If when={runningJob() !== undefined}>
            <Button
              variant="outline"
              size="sm"
              testID="composer-stop"
              disabled={stopping() || runningJob()?.cancelRequested === true}
              busy={stopping()}
              onPress={() => {
                void stopRunning();
              }}
            >
              <Icon name="Ban" size={12} tone="ink" />
              <Text class="text-[12px] font-medium">
                {runningJob()?.cancelRequested ? "Stopping…" : "Stop"}
              </Text>
            </Button>
          </If>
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

        <If
          when={
            referenceTargets().length === 0 &&
            sameThreadSelection().length > 0
          }
        >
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

      <If when={draft().mode === "agent"}>
        <AgentConnectModal
          open={agentModal()}
          currentProvider={draft().provider}
          currentCommand={draft().command}
          onClose={() => agentModal.set(false)}
          onConnect={connectAgent}
          onAdvanced={() => {
            agentModal.set(false);
            if (focusMode()) configure.set(true);
            else settingsOpen.set(true);
          }}
        />
      </If>
    </View>
  );
}
