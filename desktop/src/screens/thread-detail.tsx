import {
  computed,
  effect,
  linkedSignal,
  signal,
  Text,
  untracked,
  View,
} from "nsh";
import {
  continueDialogRequested,
  dismissThreadStream,
  effectiveThreadSyncLabel,
  refreshSpaces,
  requestThreadRefresh,
  spaces,
  startThreadStream,
  threadRefreshVersion,
  threadShareRequested,
  threadStream,
} from "../app/thread-state";
import { navigate, route, type ThreadTab } from "../app/router";
import {
  deselectTurns,
  isTurnSelected,
  selectTurns,
  selectionKey,
  toggleTurnSelection,
  type SelectedTurn,
} from "../app/selection-state";
import { errorTextOr } from "../console/common";
import {
  TURN_PAGE_SIZE,
  buildVersionGraph,
  provenanceLine,
  shortHash,
  segmentFields,
  splitCommandLine,
  turnNumber,
  turnPreview,
  turnNumberLabel,
  turnSegments,
  versionParentsText,
  versionRelationLabel,
  type TurnSegment,
} from "../console/thread-model";
import {
  cacheThreadShow,
  cacheThreadVersions,
  cachedThreadShow,
  cachedThreadVersions,
} from "../app/thread-cache";
import {
  showThread,
  threadCall,
  getThreadVersions,
  type Binding,
  type Thread,
  type ThreadContinuePlan,
  type ThreadSharePreview,
  type ThreadShowResult,
  type ThreadVersion,
  type Turn,
} from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button, IconButton, TextLink } from "../ui/button";
import { CheckRow } from "../console/controls";
import { ConfirmDialog, Modal } from "../ui/dialog";
import { EmptyState, ErrorState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";
import { MarkdownView } from "../ui/markdown";
import { Segmented, Tabs } from "../ui/tabs";
import { ScrollArea } from "../ui/scroll";
import { toast } from "../ui/toast";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

function SegmentView(props: { segment: TurnSegment }) {
  const view = () => segmentFields(props.segment);
  return (
    <View class="gap-1">
      <If when={view().kind === "attachment"}>
        <View class="flex-row flex-wrap items-center gap-1.5 rounded-md border border-rule bg-surface px-2 py-1.5">
          <Icon name="Paperclip" size={12} tone="muted" />
          <Text class="text-[12px] font-medium text-ink">{view().name}</Text>
          <Text class="font-mono text-[11px] text-muted">{view().mediaType}</Text>
          <If when={Boolean(view().hash)}>
            <Text class="font-mono text-[10px] text-muted">{shortHash(view().hash, 10)}</Text>
          </If>
          <If when={Boolean(view().bytes)}>
            <Text class="font-mono text-[10px] text-muted">{view().bytes}</Text>
          </If>
        </View>
      </If>
      <If when={view().kind === "message"}>
        <View class="gap-0.5">
          <View class="flex-row items-center gap-1.5">
            <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
              {view().role}
            </Text>
            <If when={Boolean(view().label)}>
              <Text class="font-mono text-[10px] text-muted">{view().label}</Text>
            </If>
          </View>
          <MarkdownView text={view().text} testID="message-markdown" />
        </View>
      </If>
      <If when={view().kind === "action"}>
        <View class="gap-1">
          <View class="flex-row flex-wrap items-center gap-1.5">
            <Icon name="Terminal" size={12} tone="muted" />
            <Text class="font-mono text-[11px] font-medium text-ink">{view().target}</Text>
            <If when={Boolean(view().status)}>
              <Badge variant="default" label={view().status} />
            </If>
          </View>
          <If when={Boolean(view().input)}>
            <View class="rounded-md border border-rule bg-surface px-2 py-1">
              <Text class="font-mono text-[11px] leading-4 text-ink">
                {view().input}
              </Text>
            </View>
          </If>
          <If when={Boolean(view().output)}>
            <View class="rounded-md border border-rule bg-background px-2 py-1">
              <Text class="font-mono text-[11px] leading-4 text-muted">
                {view().output}
              </Text>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

function TurnCard(props: {
  turn: Turn;
  number: string;
  selected: boolean;
  onToggleSelection: () => void;
  onEdit?: () => void;
}) {
  const turn = () => props.turn;
  const segments = () => turnSegments(turn());
  return (
    <View
      testID={`turn-${turn().turn_id}`}
      class={cn(
        "gap-2.5 border-b border-rule px-4 py-3 last:border-b-0",
        props.selected && "bg-selection/50",
      )}
    >
      <View class="flex-row flex-wrap items-center gap-2">
        <View
          testID={`turn-select-${turn().turn_id}`}
          role="checkbox"
          accessibilityLabel={`Select Turn ${props.number}`}
          accessibilityState={{ checked: props.selected }}
          onPress={props.onToggleSelection}
          class={cn(
            "h-4 w-4 shrink-0 flex-row items-center justify-center rounded-sm border active:opacity-70",
            props.selected ? "border-accent bg-accent" : "border-rule bg-card",
          )}
        >
          <If when={props.selected}>
            <Icon name="Check" size={11} tone="accent-ink" />
          </If>
        </View>
        <Text
          testID="turn-number"
          class="font-mono text-[12px] font-semibold text-ink"
        >
          {props.number}
        </Text>
        <Badge variant="default" label={turn().provenance.source_kind || "turn"} />
        <Text class="min-w-0 flex-1 shrink truncate text-[11px] text-muted">
          {provenanceLine(turn().provenance)}
        </Text>
        <If when={Boolean(turn().derived_from)}>
          <Badge variant="warning" label={`derived from ${shortHash(turn().derived_from, 8)}`} />
        </If>
        <Text class="shrink-0 font-mono text-[10px] text-muted">
          {shortHash(turn().turn_id, 8)}
        </Text>
        <If when={Boolean(props.onEdit)}>
          <IconButton
            icon="Clapperboard"
            label="Edit Turn"
            testID={`turn-edit-${turn().turn_id}`}
            class="h-6 w-6"
            iconSize={12}
            onPress={() => props.onEdit?.()}
          />
        </If>
      </View>
      <View class="gap-2">
        <Each of={segments()} key={(segment) => segment.key}>
          {(segment) => <SegmentView segment={segment()} />}
        </Each>
      </View>
    </View>
  );
}

function BindingBanner(props: {
  binding: Binding | null | undefined;
  derived: boolean;
  isHead: boolean;
  busy: boolean;
  onBind: () => void;
  onUnbind: () => void;
}) {
  const binding = () => props.binding;
  const derived = () => props.derived;
  return (
    <View
      testID="binding-banner"
      class={cn(
        "mx-4 mt-3 gap-1.5 rounded-md border px-3 py-2",
        binding()
          ? "border-verified/30 bg-verified/10"
          : derived() || !props.isHead
            ? "border-warn/30 bg-warn/10"
            : "border-rule bg-surface",
      )}
    >
      <If when={binding() !== null && binding() !== undefined}>
        <View class="flex-row flex-wrap items-center gap-2">
          <Icon name="Play" size={12} tone="verified" />
          <Text class="text-[12px] font-semibold text-verified">Live binding</Text>
          <Text class="font-mono text-[11px] text-ink">
            {binding()?.provider} · session {binding()?.session_id}
          </Text>
          <Badge variant="verified" label={binding()?.transport ?? "acp"} />
        </View>
        <Text class="font-mono text-[11px] text-muted">
          cwd {binding()?.cwd} · lease {binding()?.lease_holder ?? "none"}
          {binding()?.until ? ` until ${binding()?.until}` : ""} · head {shortHash(binding()?.bound_version, 10)}
        </Text>
        <Text class="text-[11px] text-muted">
          Continuing resumes this ACP/native session while the head matches the bound Version.
        </Text>
        <View class="flex-row flex-wrap items-center gap-1.5">
          <Button
            variant="outline"
            size="sm"
            testID="thread-rebind"
            disabled={props.busy || !props.isHead}
            onPress={props.onBind}
          >
            <Text class="text-[11px] font-medium">Replace binding</Text>
          </Button>
          <Button
            variant="ghost"
            size="sm"
            testID="thread-unbind"
            disabled={props.busy}
            onPress={props.onUnbind}
          >
            <Text class="text-[11px] font-medium">Unbind</Text>
          </Button>
        </View>
      </If>
      <If when={!(binding() !== null && binding() !== undefined)}>
        <View class="flex-row flex-wrap items-center gap-2">
          <Icon name="Unlink" size={12} tone="muted" />
          <Text class="text-[12px] font-semibold text-ink">No live binding</Text>
          <If when={derived() || !props.isHead}>
            <Badge
              variant="warning"
              label="Derived / historical version"
            />
          </If>
        </View>
        <Text class="text-[11px] leading-4 text-muted">
          {derived() || !props.isHead
            ? "Continuing this derived Version starts a new agent session seeded from the selected Turns — it never pretends to be the old native session."
            : "Continuing an unbound Thread opens a new agent session on an explicit node target with absolute cwd and consent."}
        </Text>
        <View class="flex-row flex-wrap items-center gap-1.5">
          <Button
            variant="outline"
            size="sm"
            testID="thread-bind"
            disabled={props.busy || !props.isHead}
            onPress={props.onBind}
          >
            <Text class="text-[11px] font-medium">Bind session</Text>
          </Button>
          <Text class="text-[11px] text-muted">
            Attach an existing ACP/native session to this head on this node.
          </Text>
        </View>
      </If>
    </View>
  );
}

export function ThreadDetailScreen(props: { threadId: string; spaceId: string }) {
  const currentTab = (): ThreadTab => {
    const current = route();
    return current.name === "space" && current.tab === "history"
      ? "history"
      : "workline";
  };
  const setTab = (tab: ThreadTab) => {
    navigate({ name: "space", spaceId: props.spaceId, view: "threads", threadId: props.threadId, tab });
  };
  const viewingVersion = linkedSignal<string | undefined>(() => {
    void props.threadId;
    return undefined;
  });
  const turnBaseKey = computed(
    () => `${props.threadId}:${viewingVersion() ?? "head"}:${threadRefreshVersion()}`,
  );
  const turnPage = linkedSignal<number>(() => {
    void turnBaseKey();
    return 1;
  });
  const pageKey = computed(() => `${turnBaseKey()}:${turnPage()}`);
  const initialShow = untracked(() =>
    cachedThreadShow(props.threadId, viewingVersion(), turnPage()),
  );
  const initialVersions = untracked(() =>
    currentTab() === "history" ? cachedThreadVersions(props.threadId) : undefined,
  );
  const show = signal<ThreadShowResult | undefined>(initialShow);
  const showError = signal<unknown>(undefined);
  const showLoading = signal(false);
  const versionsList = signal<ThreadVersion[]>(initialVersions?.versions ?? []);
  const versionsThread = signal(initialVersions ? props.threadId : "");
  const versionsError = signal<unknown>(undefined);
  const versionsLoading = signal(false);
  const versions = computed(() =>
    versionsThread() === props.threadId ? versionsList() : [],
  );
  const versionGraph = computed(() => buildVersionGraph(versions()));
  let lastShowKey = "";
  let showRequestGeneration = 0;
  effect(() => {
    const key = pageKey();
    if (key === lastShowKey) return;
    lastShowKey = key;
    const threadId = props.threadId;
    const version = viewingVersion();
    const page = turnPage();
    const cached = cachedThreadShow(threadId, version, page);
    if (cached) {
      untracked(() => {
        show.set(cached);
        showError.set(undefined);
      });
    }
    untracked(() => {
      showLoading.set(true);
      showError.set(undefined);
    });
    const generation = ++showRequestGeneration;
    void (async () => {
      try {
        const result = await showThread({
          thread: threadId,
          version,
          turn_offset: (page - 1) * TURN_PAGE_SIZE,
          turn_limit: TURN_PAGE_SIZE,
          include_items: true,
        });
        cacheThreadShow(threadId, version, page, result);
        if (generation !== showRequestGeneration) return;
        untracked(() => {
          show.set(result);
          showError.set(undefined);
          showLoading.set(false);
        });
      } catch (error) {
        if (generation !== showRequestGeneration) return;
        untracked(() => {
          showError.set(error);
          showLoading.set(false);
        });
      }
    })();
  });
  let lastVersionsKey = "";
  let versionsRequestGeneration = 0;
  effect(() => {
    const tab = currentTab();
    const key = `${props.threadId}:${threadRefreshVersion()}`;
    if (tab !== "history" || key === lastVersionsKey) return;
    lastVersionsKey = key;
    const threadId = props.threadId;
    const cached = cachedThreadVersions(threadId);
    if (cached) {
      untracked(() => {
        versionsThread.set(threadId);
        versionsList.set(cached.versions);
        versionsError.set(undefined);
      });
    }
    untracked(() => {
      versionsLoading.set(true);
      versionsError.set(undefined);
    });
    const generation = ++versionsRequestGeneration;
    void (async () => {
      try {
        const result = await getThreadVersions(threadId);
        cacheThreadVersions(threadId, result);
        if (generation !== versionsRequestGeneration) return;
        untracked(() => {
          versionsThread.set(threadId);
          versionsList.set(result.versions);
          versionsError.set(undefined);
          versionsLoading.set(false);
        });
      } catch (error) {
        if (generation !== versionsRequestGeneration) return;
        untracked(() => {
          versionsError.set(error);
          versionsLoading.set(false);
        });
      }
    })();
  });
  const thread = computed<Thread | undefined>(() => show()?.thread);
  const turns = computed(() => show()?.turns ?? []);
  const totalTurns = computed(() => show()?.total_turns ?? turns().length);
  const totalTurnPages = computed(() =>
    Math.max(1, Math.ceil(totalTurns() / TURN_PAGE_SIZE)),
  );
  const turnPageStart = computed(() =>
    turns().length === 0 ? 0 : (turnPage() - 1) * TURN_PAGE_SIZE + 1,
  );
  const turnPageEnd = computed(
    () => (turnPage() - 1) * TURN_PAGE_SIZE + turns().length,
  );
  const isHead = computed(() => show()?.is_head ?? true);
  const derivedHead = computed(() => {
    const current = show();
    if (!current) return false;
    if (!current.is_head) return true;
    if (current.thread.forked_from) return true;
    return current.version.relation !== "initial" && current.version.relation !== "append";
  });
  const binding = computed(() => show()?.thread.binding ?? show()?.binding ?? null);
  const headVersion = computed(
    () =>
      show()?.thread.head_version ??
      versions().find((version) => version.is_head)?.id ??
      "",
  );
  const canResume = computed(() => {
    const current = binding();
    return Boolean(current && isHead() && current.bound_version === headVersion());
  });
  const spacePolicy = computed(
    () => spaces().find((space) => space.id === props.spaceId)?.policy ?? "local-only",
  );
  const selectionVersionId = computed(() => show()?.version.id ?? "");
  const threadTitle = computed(() => thread()?.title ?? props.threadId);

  function selectionItemFor(turn: Turn): SelectedTurn {
    const index = turns().findIndex((candidate) => candidate.turn_id === turn.turn_id);
    return {
      key: selectionKey(props.threadId, selectionVersionId(), turn.turn_id),
      threadId: props.threadId,
      threadTitle: threadTitle(),
      versionId: selectionVersionId(),
      turnId: turn.turn_id,
      number:
        turn.number ??
        turn.position ??
        turnNumber(turn, index < 0 ? 0 : index, (turnPage() - 1) * TURN_PAGE_SIZE),
      preview: turnPreview(turn),
    };
  }

  function toggleTurn(turn: Turn) {
    toggleTurnSelection(selectionItemFor(turn));
  }

  const pageAllSelected = computed(() => {
    const items = turns();
    const versionId = selectionVersionId();
    return (
      items.length > 0 &&
      items.every((turn) => isTurnSelected(selectionKey(props.threadId, versionId, turn.turn_id)))
    );
  });

  function togglePageSelection() {
    const items = turns().map(selectionItemFor);
    if (pageAllSelected()) {
      deselectTurns(items.map((item) => item.key));
    } else {
      selectTurns(items);
    }
  }

  function goToTurnPage(next: number) {
    const target = Math.min(Math.max(1, next), totalTurnPages());
    if (target !== turnPage()) turnPage.set(target);
  }

  // --- Modals / actions ----------------------------------------------------
  const actionBusy = signal<string | null>(null);
  const forkModal = signal(false);
  const forkTitle = signal("");
  const mergeModal = signal(false);
  const mergeSource = signal("");
  const mergeTurns = signal("");
  const composeModal = signal(false);
  const composeSources = signal("");
  const composeTitle = signal("");
  const splitModal = signal(false);
  const splitTurns = signal("");
  const splitTitle = signal("");
  const continueModal = signal(false);
  const continueNode = signal("local");
  const continueCwd = signal("");
  const continueProvider = signal("");
  const continueCommand = signal("");
  const continueConsent = signal(false);
  const continuePrompt = signal("");
  const continueResult = signal<ThreadContinuePlan | null>(null);
  const activeStream = computed(() => {
    const current = threadStream();
    return current && current.threadId === props.threadId ? current : null;
  });
  const streamThreadId = computed(() => activeStream()?.threadId ?? "");
  const streamJobId = computed(() => activeStream()?.jobId ?? "");
  const streamStatus = computed<"idle" | "running" | "done" | "error">(
    () => activeStream()?.status ?? "idle",
  );
  const streamMode = computed(() => activeStream()?.mode ?? "");
  const streamText = computed(() => activeStream()?.text ?? "");
  const streamError = computed(() => activeStream()?.error ?? "");
  const bindModal = signal(false);
  const bindProvider = signal("");
  const bindSessionId = signal("");
  const bindCwd = signal("");
  const bindTransport = signal<"acp" | "native">("acp");
  const bindCapabilities = signal("");
  const bindLeaseHolder = signal("");
  const bindUntil = signal("");
  const bindReplace = signal(false);
  const unbindConfirm = signal(false);
  const archiveModal = signal(false);
  const deleteModal = signal(false);
  const shareModal = signal(false);
  const studioModal = signal(false);
  const moreModal = signal(false);
  const restoreTarget = signal<ThreadVersion | null>(null);
  let handledContinueRequest = 0;
  let handledShareRequest = 0;

  effect(() => {
    const request = continueDialogRequested();
    if (request === 0 || request === handledContinueRequest) return;
    handledContinueRequest = request;
    if (route().name === "space" && props.threadId) {
      openContinue();
    }
  });

  function openContinue() {
    const bound = untracked(() => binding());
    continueNode.set("local");
    continueCwd.set(bound?.cwd ?? "");
    continueProvider.set(bound?.provider ?? "");
    continueCommand.set("");
    continueConsent.set(false);
    continuePrompt.set("");
    continueResult.set(null);
    continueModal.set(true);
  }

  function openBind() {
    const bound = untracked(() => binding());
    bindProvider.set(bound?.provider ?? "");
    bindSessionId.set(bound?.session_id ?? "");
    bindCwd.set(bound?.cwd ?? "");
    bindTransport.set(bound?.transport ?? "acp");
    bindCapabilities.set((bound?.capabilities ?? []).join(", "));
    bindLeaseHolder.set(bound?.lease_holder ?? "");
    bindUntil.set(bound?.until ?? "");
    bindReplace.set(Boolean(bound));
    bindModal.set(true);
  }

  async function runAction(key: string, request: Record<string, unknown>, success: string): Promise<Record<string, unknown> | null> {
    if (actionBusy()) return null;
    actionBusy.set(key);
    try {
      const result = await threadCall<Record<string, unknown>>(request);
      toast.success(success);
      requestThreadRefresh();
      void refreshSpaces();
      return result;
    } catch (error) {
      toast.error(shortError(error, "Thread operation failed"));
      return null;
    } finally {
      actionBusy.set(null);
    }
  }

  async function submitFork() {
    const result = await runAction(
      "fork",
      {
        op: "thread_fork",
        thread: props.threadId,
        title: forkTitle().trim() || undefined,
      },
      "Forked Thread at this Version (zero body copy, no binding)",
    );
    if (result) {
      forkModal.set(false);
      forkTitle.set("");
      const created = result.thread as Thread | undefined;
      const createdId = created?.id;
      if (createdId) {
        navigate({
          name: "space",
          spaceId: props.spaceId,
          view: "threads",
          threadId: createdId,
          tab: "workline",
        });
      }
    }
  }

  async function forkVersion(version: ThreadVersion) {
    const result = await runAction(
      "fork-version",
      { op: "thread_fork", thread: props.threadId, version: version.id },
      `Forked Thread at ${shortHash(version.id)}`,
    );
    const created = result?.thread as Thread | undefined;
    if (created?.id) {
      navigate({
        name: "space",
        spaceId: props.spaceId,
        view: "threads",
        threadId: created.id,
        tab: "workline",
      });
    }
  }

  async function submitMerge() {
    const source = mergeSource().trim();
    if (!source) {
      toast.info("Enter a source Thread or version ref");
      return;
    }
    const turnList = mergeTurns()
      .split(/[,\s]+/)
      .map((value) => value.trim())
      .filter(Boolean);
    const sourceObject: Record<string, unknown> = source.startsWith("thread/")
      ? { ref: source }
      : source.startsWith("version:")
        ? { version: source.slice("version:".length) }
        : { thread: source };
    if (turnList.length > 0) sourceObject.turns = turnList;
    const result = await runAction(
      "merge",
      {
        op: "thread_merge",
        thread: props.threadId,
        expected: headVersion(),
        sources: [sourceObject],
        message: `merge from ${source}`,
      },
      "Merged selected Turns into a new Version (binding cleared)",
    );
    if (result) {
      mergeModal.set(false);
      mergeSource.set("");
      mergeTurns.set("");
      viewingVersion.set(undefined);
    }
  }

  async function submitCompose() {
    const refs = composeSources()
      .split(/[\n,]+/)
      .map((value) => value.trim())
      .filter(Boolean);
    if (refs.length === 0) {
      toast.info("Enter at least one source Thread or version ref");
      return;
    }
    const sources = refs.map((source) =>
      source.startsWith("thread/")
        ? { ref: source }
        : source.startsWith("version:")
          ? { version: source.slice("version:".length) }
          : { thread: source },
    );
    const result = await runAction(
      "compose",
      {
        op: "thread_compose",
        sources,
        title: composeTitle().trim() || undefined,
      },
      "Composed a new Thread with a multi-parent Version",
    );
    if (result) {
      composeModal.set(false);
      composeSources.set("");
      composeTitle.set("");
      const created = result.thread as Thread | undefined;
      if (created?.id) {
        navigate({
          name: "space",
          spaceId: props.spaceId,
          view: "threads",
          threadId: created.id,
          tab: "workline",
        });
      }
    }
  }

  async function submitSplit() {
    const selected = splitTurns()
      .split(/[,\s]+/)
      .map((value) => value.trim())
      .filter(Boolean);
    if (selected.length === 0) {
      toast.info("Enter Turn ids to split into a new Thread");
      return;
    }
    const result = await runAction(
      "split",
      {
        op: "thread_split",
        thread: props.threadId,
        version: viewingVersion() ?? headVersion(),
        turns: selected,
        title: splitTitle().trim() || undefined,
      },
      "Split selected Turns into a new Thread",
    );
    if (result) {
      splitModal.set(false);
      splitTurns.set("");
      splitTitle.set("");
      const created = result.thread as Thread | undefined;
      if (created?.id) {
        navigate({
          name: "space",
          spaceId: props.spaceId,
          view: "threads",
          threadId: created.id,
          tab: "workline",
        });
      }
    }
  }

  async function submitContinue() {
    if (!continueConsent()) {
      toast.info("Execution requires explicit consent");
      return;
    }
    const bound = untracked(() => binding());
    actionBusy.set("continue");
    try {
      const result = await threadCall<ThreadContinuePlan>({
        op: "thread_continue_plan",
        thread: props.threadId,
        node: continueNode().trim(),
        cwd: continueCwd().trim(),
        consent: true,
        provider: continueProvider().trim() || bound?.provider || undefined,
        prompt: continuePrompt().trim() || undefined,
      });
      continueResult.set(result);
      const mode = result.plan?.mode ?? result.mode;
      toast.success(
        mode === "resume"
          ? `Resume plan ready for session ${result.plan?.session_id ?? ""}`
          : "Replay plan ready — continuing starts a new agent session",
      );
    } catch (error) {
      toast.error(shortError(error, "Continue planning failed"));
    } finally {
      actionBusy.set(null);
    }
  }

  async function startContinueStream() {
    if (!continueConsent()) {
      toast.info("Execution requires explicit consent");
      return;
    }
    const command = splitCommandLine(continueCommand());
    if (command.length === 0) {
      toast.info("Enter the ACP agent command to start a live session");
      return;
    }
    if (actionBusy()) return;
    const bound = untracked(() => binding());
    const threadId = props.threadId;
    actionBusy.set("continue");
    try {
      const result = await threadCall<{
        job_id?: string;
        mode?: string;
        plan?: { mode?: string };
      }>({
        op: "thread_continue_stream_start",
        thread: threadId,
        node: continueNode().trim(),
        cwd: continueCwd().trim(),
        consent: true,
        provider: continueProvider().trim() || bound?.provider || undefined,
        prompt: continuePrompt().trim() || undefined,
        command,
      });
      const jobId = result.job_id;
      if (!jobId) throw new Error("stream start returned no job id");
      continueModal.set(false);
      startThreadStream(threadId, jobId, result.mode ?? result.plan?.mode ?? "");
    } catch (error) {
      toast.error(shortError(error, "Could not start live ACP session"));
    } finally {
      actionBusy.set(null);
    }
  }

  async function submitBind() {
    const provider = bindProvider().trim();
    const sessionId = bindSessionId().trim();
    const cwd = bindCwd().trim();
    if (!provider || !sessionId || !cwd) {
      toast.info("Provider, session id and absolute cwd are required");
      return;
    }
    if (actionBusy()) return;
    actionBusy.set("bind");
    try {
      const capabilities = bindCapabilities()
        .split(/[,\s]+/)
        .map((value) => value.trim())
        .filter(Boolean);
      await threadCall({
        op: "thread_bind",
        thread: props.threadId,
        provider,
        session_id: sessionId,
        cwd,
        transport: bindTransport(),
        capabilities: capabilities.length > 0 ? capabilities : undefined,
        lease_holder: bindLeaseHolder().trim() || undefined,
        until: bindUntil().trim() || undefined,
        expected: headVersion() || undefined,
        replace: bindReplace(),
      });
      bindModal.set(false);
      toast.success(`Bound live session ${provider}/${sessionId}`);
      requestThreadRefresh();
      void refreshSpaces();
    } catch (error) {
      toast.error(shortError(error, "Could not bind live session"));
    } finally {
      actionBusy.set(null);
    }
  }

  async function unbindThread() {
    if (actionBusy()) return;
    actionBusy.set("unbind");
    try {
      await threadCall({
        op: "thread_unbind",
        thread: props.threadId,
        expected: headVersion() || undefined,
        force: true,
      });
      unbindConfirm.set(false);
      toast.success("Live binding cleared");
      requestThreadRefresh();
      void refreshSpaces();
    } catch (error) {
      toast.error(shortError(error, "Could not clear binding"));
    } finally {
      actionBusy.set(null);
    }
  }

  async function restoreVersion(version: ThreadVersion) {
    const result = await runAction(
      "restore",
      {
        op: "thread_restore",
        thread: props.threadId,
        expected: headVersion(),
        version: version.id,
      },
      `Restored a new Version from ${shortHash(version.id)}`,
    );
    if (result) {
      restoreTarget.set(null);
      viewingVersion.set(undefined);
    }
  }

  // --- Studio editing ------------------------------------------------------
  const editTurnId = signal("");
  const editAction = signal<"mask" | "replace">("mask");
  const editIndex = signal("1");
  const editPath = signal("/parts/0/content");
  const editValue = signal("");
  const excludeTurns = signal("");
  const reorderTurns = signal("");

  function submitEdit() {
    const turnId = editTurnId().trim();
    if (!turnId) {
      toast.info("Enter a Turn id to edit");
      return;
    }
    const index = Number(editIndex());
    const edit: Record<string, unknown> = {
      action: editAction(),
      index: Number.isSafeInteger(index) && index > 0 ? index : 1,
      path: editPath().trim(),
    };
    if (editAction() === "replace") {
      try {
        edit.value = JSON.parse(editValue());
      } catch {
        edit.value = editValue();
      }
    }
    void runAction(
      "edit",
      {
        op: "thread_edit",
        thread: props.threadId,
        expected: headVersion(),
        turn_id: turnId,
        edits: [edit],
        message: `${editAction()} via Thread Studio`,
      },
      "Derived Turn created · new immutable Version · binding cleared",
    );
  }

  function submitExclude() {
    const list = excludeTurns()
      .split(/[,\s]+/)
      .map((value) => value.trim())
      .filter(Boolean);
    if (list.length === 0) {
      toast.info("Enter Turn ids to exclude");
      return;
    }
    void runAction(
      "exclude",
      {
        op: "thread_exclude",
        thread: props.threadId,
        expected: headVersion(),
        turns: list,
      },
      "Excluded Turns in a new Version (binding cleared)",
    );
  }

  function submitReorder() {
    const list = reorderTurns()
      .split(/[,\s]+/)
      .map((value) => value.trim())
      .filter(Boolean);
    if (list.length === 0) {
      toast.info("Enter every Turn id in the new order");
      return;
    }
    void runAction(
      "reorder",
      {
        op: "thread_reorder",
        thread: props.threadId,
        expected: headVersion(),
        turns: list,
      },
      "Reordered Turns in a new Version (binding cleared)",
    );
  }

  function submitUndo() {
    void runAction(
      "undo",
      {
        op: "thread_undo",
        thread: props.threadId,
        expected: headVersion(),
      },
      "Undo created a new Version restoring the previous Turns",
    );
  }

  // --- Share ---------------------------------------------------------------
  const shareIncludeAttachments = signal(true);
  const shareExpires = signal("");
  const shareMode = signal<"hosted" | "device">("hosted");
  const shareRecipient = signal("");
  const sharePreview = signal<ThreadSharePreview | null>(null);
  const shareConfirm = signal(false);
  const shareCreated = signal<ThreadSharePreview | null>(null);
  const shareBusy = signal(false);

  effect(() => {
    const request = threadShareRequested();
    if (request === 0 || request === handledShareRequest) return;
    handledShareRequest = request;
    if (route().name === "space" && props.threadId) {
      queueMicrotask(() => {
        threadShareRequested.set(0);
        sharePreview.set(null);
        shareCreated.set(null);
        shareModal.set(true);
      });
    }
  });

  async function previewShare() {
    if (shareBusy()) return;
    shareBusy.set(true);
    sharePreview.set(null);
    shareCreated.set(null);
    try {
      const result = await threadCall<ThreadSharePreview>({
        op: "thread_share",
        thread: props.threadId,
        version: viewingVersion() ?? headVersion(),
        include_attachments: shareIncludeAttachments(),
        expires: shareExpires().trim() || undefined,
      });
      sharePreview.set(result);
      toast.success("Disclosure preview ready — review the digest before confirming");
    } catch (error) {
      toast.error(shortError(error, "Share preview failed"));
    } finally {
      shareBusy.set(false);
    }
  }

  async function confirmShare() {
    const preview = sharePreview();
    if (!preview?.digest) return;
    shareBusy.set(true);
    try {
      const result = await threadCall<ThreadSharePreview>({
        op: "thread_share",
        thread: props.threadId,
        version: viewingVersion() ?? headVersion(),
        include_attachments: shareIncludeAttachments(),
        expires: shareExpires().trim() || undefined,
        confirm: true,
        preview: preview.digest,
        mode: shareMode(),
        recipient: shareMode() === "device" ? shareRecipient().trim() : undefined,
      });
      shareCreated.set(result);
      shareConfirm.set(false);
      toast.success(
        result.mode === "device"
          ? `Device snapshot share created (${result.id ?? ""})`
          : "Read-only snapshot link created",
      );
    } catch (error) {
      toast.error(shortError(error, "Share confirmation failed"));
    } finally {
      shareBusy.set(false);
    }
  }

  const archived = computed(() => thread()?.archived ?? false);
  const deleted = computed(() => thread()?.deleted ?? false);

  function renderTimeline() {
    const current = show();
    if (!current) {
      return (
        <View class="flex-1 min-h-0 items-center justify-center">
          <Skeleton class="h-24 w-full" />
        </View>
      );
    }
    return (
      <ScrollArea class="min-h-0 flex-1" contentClass="pb-6" testID="thread-timeline">
        <If when={streamStatus() !== "idle" && streamThreadId() === props.threadId}>
          <View
            class={cn(
              "mx-4 mt-3 gap-1.5 rounded-md border px-3 py-2",
              streamStatus() === "error"
                ? "border-danger/30 bg-danger/10"
                : streamStatus() === "done"
                  ? "border-verified/30 bg-verified/10"
                  : "border-rule bg-card",
            )}
            testID="stream-panel"
          >
            <View class="flex-row items-center gap-2">
              <Icon
                name={
                  streamStatus() === "running"
                    ? "LoaderCircle"
                    : streamStatus() === "error"
                      ? "TriangleAlert"
                      : "CheckCircle2"
                }
                size={13}
                tone={
                  streamStatus() === "error"
                    ? "danger"
                    : streamStatus() === "done"
                      ? "verified"
                      : "muted"
                }
                class={streamStatus() === "running" ? "animate-spin" : undefined}
              />
              <Text class="text-[12px] font-semibold text-ink">Live session stream</Text>
              <Badge
                variant={
                  streamStatus() === "error"
                    ? "danger"
                    : streamStatus() === "done"
                      ? "verified"
                      : "default"
                }
                label={streamStatus()}
              />
              <If when={streamMode().length > 0}>
                <Badge variant="default" label={streamMode()} />
              </If>
              <Text class="min-w-0 flex-1 shrink truncate font-mono text-[10px] text-muted">
                {streamJobId()}
              </Text>
              <IconButton
                icon="X"
                label="Dismiss stream"
                testID="stream-dismiss"
                class="h-7 w-7"
                onPress={dismissThreadStream}
              />
            </View>
            <If when={streamText().length > 0}>
              <MarkdownView text={streamText()} testID="stream-markdown" />
            </If>
            <If when={streamError().length > 0}>
              <Text class="text-[12px] leading-5 text-danger">{streamError()}</Text>
            </If>
            <Text class="text-[11px] leading-4 text-muted">
              {streamStatus() === "running"
                ? "ACP session/update notifications stream here; the Turn and Version commit on completion."
                : streamStatus() === "done"
                  ? "Turn committed to this Thread; Versions has the new snapshot."
                  : ""}
            </Text>
          </View>
        </If>
        <BindingBanner
          binding={binding()}
          derived={derivedHead()}
          isHead={isHead()}
          busy={actionBusy() !== null}
          onBind={openBind}
          onUnbind={() => unbindConfirm.set(true)}
        />
        <If when={!isHead()}>
          <View class="mx-4 mt-2 flex-row flex-wrap items-center gap-2 rounded-md border border-warn/30 bg-warn/10 px-3 py-2">
            <Icon name="History" size={13} tone="warn" />
            <Text class="text-[12px] font-medium text-ink">
              Viewing immutable Version {shortHash(current.version.id, 10)}
            </Text>
            <TextLink label="Back to head" onPress={() => viewingVersion.set(undefined)} />
          </View>
        </If>
        <View class="mt-2" testID="turn-list">
          <Each of={turns()} key={(turn) => turn.turn_id}>
            {(turn) => {
              const index = () => turns().findIndex((candidate) => candidate.turn_id === turn().turn_id);
              return (
                <TurnCard
                  turn={turn()}
                  number={turnNumberLabel(
                    turn(),
                    index(),
                    (turnPage() - 1) * TURN_PAGE_SIZE,
                  )}
                  selected={isTurnSelected(
                    selectionKey(props.threadId, selectionVersionId(), turn().turn_id),
                  )}
                  onToggleSelection={() => toggleTurn(turn())}
                  onEdit={() => {
                    editTurnId.set(turn().turn_id);
                    studioModal.set(true);
                  }}
                />
              );
            }}
          </Each>
        </View>
        <If when={turns().length === 0}>
          <EmptyState
            icon="FileStack"
            title="No Turns in this Version"
            description="This Version has an empty Turn manifest."
          />
        </If>
        <View class="flex-row items-center justify-between gap-3 border-t border-rule px-4 py-2.5">
          <Text class="text-[11px] tabular-nums text-muted" testID="turn-count">
            Showing {turnPageStart()}–{turnPageEnd()} of {totalTurns()} Turn(s)
          </Text>
          <View class="flex-row items-center gap-1.5">
            <Button
              variant="ghost"
              size="sm"
              testID="turn-select-page"
              disabled={turns().length === 0}
              onPress={togglePageSelection}
            >
              <Text class="text-[11px] font-medium">
                {pageAllSelected() ? "Clear page" : "Select page"}
              </Text>
            </Button>
            <IconButton
              icon="ChevronLeft"
              label="Previous Turns page"
              testID="turn-page-prev"
              class="h-7 w-7"
              disabled={turnPage() <= 1}
              onPress={() => goToTurnPage(turnPage() - 1)}
            />
            <Text class="text-[11px] tabular-nums text-muted" testID="turn-page-info">
              Page {turnPage()} of {totalTurnPages()}
            </Text>
            <IconButton
              icon="ChevronRight"
              label="Next Turns page"
              testID="turn-page-next"
              class="h-7 w-7"
              disabled={turnPage() >= totalTurnPages()}
              onPress={() => goToTurnPage(turnPage() + 1)}
            />
          </View>
        </View>
      </ScrollArea>
    );
  }

  function renderVersions() {
    const versionsErrorValue = versionsError();
    if (versionsErrorValue !== undefined && versions().length === 0) {
      return (
        <ErrorState
          message={shortError(versionsErrorValue, "Could not load Version history")}
          onRetry={() => requestThreadRefresh()}
        />
      );
    }
    if (versions().length === 0) {
      if (!versionsLoading()) {
        return (
          <EmptyState
            icon="GitBranch"
            title="No Versions yet"
            description="This Thread has no Version history."
          />
        );
      }
      return (
        <View class="flex-1 items-center justify-center">
          <Skeleton class="h-24 w-full" />
        </View>
      );
    }
    const forkOrigin = thread()?.forked_from;
    const graph = versionGraph();
    const graphWidth = graph.laneCount * 18 + 8;
    return (
      <ScrollArea class="min-h-0 flex-1" contentClass="gap-0" testID="thread-versions">
        <If when={forkOrigin !== null && forkOrigin !== undefined}>
          <View class="mx-4 my-3 flex-row flex-wrap items-center gap-2 rounded-md border border-rule bg-surface px-3 py-2">
            <Icon name="GitFork" size={13} tone="muted" />
            <Text class="text-[12px] font-medium text-ink">Fork origin</Text>
            <Text class="font-mono text-[11px] text-muted">
              {shortHash(forkOrigin?.thread_id, 10)} @ {shortHash(forkOrigin?.version_id, 10)}
            </Text>
          </View>
        </If>
        <View testID="version-graph">
          <Each of={graph.rows} key={(row) => row.version.id}>
            {(row) => (
              <View
                testID={`version-${row().version.id}`}
                class="flex-row gap-3 border-b border-rule/70 px-4 py-3 last:border-b-0 hover:bg-surface/40"
              >
                <View
                  class="relative shrink-0"
                  style={{ width: graphWidth, minHeight: 64 }}
                >
                  <Each of={row().through} key={(lane) => `through-${lane}`}>
                    {(lane) => (
                      <View
                        class="absolute top-0 bottom-0 w-[2px] bg-rule"
                        style={{ left: lane() * 18 + 7 }}
                      />
                    )}
                  </Each>
                  <Each of={row().top} key={(lane) => `top-${lane}`}>
                    {(lane) => (
                      <View
                        class="absolute top-0 w-[2px] bg-rule"
                        style={{ left: lane() * 18 + 7, height: "50%" }}
                      />
                    )}
                  </Each>
                  <Each of={row().bottom} key={(lane) => `bottom-${lane}`}>
                    {(lane) => (
                      <View
                        class="absolute bottom-0 w-[2px] bg-rule"
                        style={{ left: lane() * 18 + 7, height: "50%" }}
                      />
                    )}
                  </Each>
                  <Each
                    of={row().edges}
                    key={(edge) => `edge-${edge.from}-${edge.to}`}
                  >
                    {(edge) => (
                      <View
                        class="absolute h-[2px] bg-rule"
                        style={{
                          left: Math.min(edge().from, edge().to) * 18 + 7,
                          width: Math.abs(edge().from - edge().to) * 18,
                          top: "50%",
                          marginTop: -1,
                        }}
                      />
                    )}
                  </Each>
                  <View
                    class={cn(
                      "absolute h-2.5 w-2.5 rounded-full border-2",
                      row().version.is_head
                        ? "border-verified bg-verified"
                        : "border-ink bg-card",
                    )}
                    style={{
                      left: row().lane * 18 + 2,
                      top: "50%",
                      marginTop: -5,
                    }}
                  />
                </View>
                <View class="min-w-0 flex-1 gap-1.5">
                  <View class="flex-row flex-wrap items-center gap-2">
                    <Text class="font-mono text-[12px] font-semibold text-ink">
                      {shortHash(row().version.id, 12)}
                    </Text>
                    <If when={row().version.is_head === true}>
                      <Badge variant="verified" label="Head" />
                    </If>
                    <Badge
                      variant="default"
                      label={versionRelationLabel(row().version.relation)}
                    />
                    <Text class="min-w-0 flex-1 shrink truncate text-[11px] text-muted">
                      {row().version.created_by} ·{" "}
                      {row().version.created_at?.slice(0, 16).replace("T", " ")}
                    </Text>
                    <View class="flex-row items-center gap-1.5">
                      <Button
                        variant="outline"
                        size="sm"
                        testID={`view-version-${shortHash(row().version.id)}`}
                        onPress={() => viewingVersion.set(row().version.id)}
                      >
                        <Text class="text-[12px] font-medium">View</Text>
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        testID={`restore-version-${shortHash(row().version.id)}`}
                        disabled={actionBusy() !== null}
                        onPress={() => restoreTarget.set(row().version)}
                      >
                        <Text class="text-[12px] font-medium">Restore</Text>
                      </Button>
                      <Button
                        variant="ghost"
                        size="sm"
                        testID={`fork-version-${shortHash(row().version.id)}`}
                        disabled={actionBusy() !== null}
                        onPress={() => {
                          void forkVersion(row().version);
                        }}
                      >
                        <Text class="text-[12px] font-medium">Fork</Text>
                      </Button>
                    </View>
                  </View>
                  <View class="flex-row flex-wrap items-center gap-2">
                    <Text class="text-[11px] text-muted">
                      {versionParentsText(row().version.parents ?? [])}
                    </Text>
                    <Text class="text-[11px] text-muted">
                      · {(row().version.turns ?? []).length} Turn(s)
                    </Text>
                    <Text class="font-mono text-[10px] text-muted">
                      {(row().version.turns ?? [])
                        .map((turn) => shortHash(turn, 8))
                        .join(" · ")}
                    </Text>
                  </View>
                  <If when={Boolean(row().version.message)}>
                    <Text class="text-[12px] text-ink">{row().version.message}</Text>
                  </If>
                  <If
                    when={
                      (row().version.labels ?? []).length > 0 ||
                      (row().version.annotations ?? []).length > 0
                    }
                  >
                    <View class="flex-row flex-wrap items-center gap-1.5">
                      <Each of={row().version.labels ?? []} key={(label) => label}>
                        {(label) => <Badge variant="default" label={label()} />}
                      </Each>
                      <Each
                        of={row().version.annotations ?? []}
                        key={(annotation) =>
                          `${annotation.kind}-${annotation.position}`
                        }
                      >
                        {(annotation) => (
                          <Badge
                            variant="default"
                            label={`${annotation().kind}:${annotation().position}${annotation().label ? ` ${annotation().label}` : ""}`}
                          />
                        )}
                      </Each>
                    </View>
                  </If>
                  <Text class="font-mono text-[10px] text-muted">
                    {row().version.id}
                  </Text>
                </View>
              </View>
            )}
          </Each>
        </View>
      </ScrollArea>
    );
  }

  function renderStudio() {
    const current = show();
    if (!current) {
      return (
        <View class="flex-1 items-center justify-center">
          <Skeleton class="h-24 w-full" />
        </View>
      );
    }
    const currentTurns = turns();
    return (
      <ScrollArea class="h-[460px]" contentClass="gap-4 p-4" testID="thread-studio">
        <View class="gap-1 rounded-md border border-rule bg-surface px-3 py-2.5">
          <View class="flex-row items-center gap-2">
            <Icon name="Clapperboard" size={14} tone="muted" />
            <Text class="text-[13px] font-semibold text-ink">Thread Studio · editor mode</Text>
          </View>
          <Text class="text-[12px] leading-5 text-muted">
            Edits derive new immutable Turns (derived_from) and a new Version. Original Turn bytes stay untouched. Derived heads clear any live binding, so continuing starts a new agent session seeded from selected Turns.
          </Text>
        </View>

        <View class="gap-2 rounded-lg border border-rule bg-card p-3">
          <Text class="text-[13px] font-semibold text-ink">Edit / mask / replace a Turn</Text>
          <View class="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <TextInput
              testID="studio-turn-id"
              accessibilityLabel="Turn id to edit"
              placeholder="Turn id"
              value={editTurnId()}
              onChange={editTurnId.set}
            />
            <Segmented
              accessibilityLabel="Edit action"
              items={[
                { value: "mask", label: "Mask" },
                { value: "replace", label: "Replace" },
              ]}
              value={editAction()}
              onChange={(value) => editAction.set(value === "replace" ? "replace" : "mask")}
            />
            <TextInput
              testID="studio-edit-index"
              accessibilityLabel="Body item index"
              placeholder="Item index (1-based)"
              value={editIndex()}
              onChange={editIndex.set}
            />
            <TextInput
              testID="studio-edit-path"
              accessibilityLabel="JSON pointer path"
              placeholder="/parts/0/content"
              value={editPath()}
              onChange={editPath.set}
            />
          </View>
          <If when={editAction() === "replace"}>
            <TextInput
              testID="studio-edit-value"
              accessibilityLabel="Replacement JSON value"
              placeholder="Replacement value (JSON or text)"
              value={editValue()}
              onChange={editValue.set}
            />
          </If>
          <View class="flex-row items-center justify-between gap-2">
            <Text class="min-w-0 flex-1 truncate text-[11px] text-muted">
              {currentTurns.length > 0
                ? `Available Turns: ${currentTurns.map((turn) => shortHash(turn.turn_id)).join(", ")}`
                : "This Version has no Turns"}
            </Text>
            <Button
              variant="primary"
              size="sm"
              testID="studio-apply-edit"
              disabled={actionBusy() !== null}
              busy={actionBusy() === "edit"}
              onPress={submitEdit}
            >
              <Text class="text-[12px] font-medium">Apply derived Turn</Text>
            </Button>
          </View>
        </View>

        <View class="gap-2 rounded-lg border border-rule bg-card p-3">
          <Text class="text-[13px] font-semibold text-ink">Exclude / reorder Turn manifest</Text>
          <View class="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <View class="gap-1">
              <Text class="text-[11px] text-muted">Exclude Turn ids</Text>
              <TextInput
                testID="studio-exclude-turns"
                accessibilityLabel="Exclude Turn ids"
                placeholder="turn-id-a, turn-id-b"
                value={excludeTurns()}
                onChange={excludeTurns.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[11px] text-muted">Reorder (all Turn ids in order)</Text>
              <TextInput
                testID="studio-reorder-turns"
                accessibilityLabel="Reorder Turn ids"
                placeholder="turn-id-b, turn-id-a"
                value={reorderTurns()}
                onChange={reorderTurns.set}
              />
            </View>
          </View>
          <View class="flex-row flex-wrap items-center gap-2">
            <Button variant="outline" size="sm" testID="studio-apply-exclude" onPress={submitExclude}>
              <Text class="text-[12px] font-medium">Exclude Turns</Text>
            </Button>
            <Button variant="outline" size="sm" testID="studio-apply-reorder" onPress={submitReorder}>
              <Text class="text-[12px] font-medium">Reorder Turns</Text>
            </Button>
            <Button variant="ghost" size="sm" testID="studio-apply-undo" onPress={submitUndo}>
              <Icon name="Undo2" size={13} tone="muted" />
              <Text class="text-[12px] font-medium">Undo last Version</Text>
            </Button>
          </View>
        </View>

        <View class="gap-2 rounded-lg border border-rule bg-card p-3">
          <Text class="text-[13px] font-semibold text-ink">Turn manifest</Text>
          <Each of={currentTurns} key={(turn) => turn.turn_id}>
            {(turn) => (
              <View class="flex-row flex-wrap items-center gap-2 border-b border-rule/60 py-1.5 last:border-b-0">
                <Text class="font-mono text-[11px] text-ink">{shortHash(turn().turn_id, 12)}</Text>
                <Text class="font-mono text-[10px] text-muted">{turn().turn_id}</Text>
                <Text class="text-[11px] text-muted">{turn().provenance.source_kind}</Text>
                <Button
                  variant="ghost"
                  size="sm"
                  onPress={() => {
                    editTurnId.set(turn().turn_id);
                    studioModal.set(true);
                  }}
                >
                  <Text class="text-[11px] font-medium">Edit</Text>
                </Button>
              </View>
            )}
          </Each>
        </View>
      </ScrollArea>
    );
  }

  function renderShare() {
    const preview = sharePreview();
    const created = shareCreated();
    return (
      <ScrollArea class="h-[420px]" contentClass="gap-4 p-4" testID="thread-share">
        <View class="gap-1.5 rounded-md border border-rule bg-surface px-3 py-2.5">
          <View class="flex-row items-center gap-2">
            <Icon name="ShieldCheck" size={14} tone="muted" />
            <Text class="text-[13px] font-semibold text-ink">Version-scoped snapshot share</Text>
          </View>
          <Text class="text-[12px] leading-5 text-muted">
            Shares are capability grants on this exact immutable Version. Secrets and local paths are redacted before bytes leave this device. Hosted links are server-side decrypted by the share Worker; device capabilities are end-to-end encrypted to a registered recipient.
          </Text>
        </View>

        <View class="gap-3 rounded-lg border border-rule bg-card p-3">
          <Text class="text-[13px] font-semibold text-ink">
            Snapshot at {shortHash(viewingVersion() ?? headVersion(), 12)}
          </Text>
          <CheckRow
            testID="share-include-attachments"
            checked={shareIncludeAttachments()}
            onChange={shareIncludeAttachments.set}
            label="Include attachments"
          />
          <View class="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <View class="gap-1">
              <Text class="text-[11px] text-muted">Expires (optional, e.g. 7d)</Text>
              <TextInput
                testID="share-expires"
                accessibilityLabel="Share expiry"
                placeholder="7d"
                value={shareExpires()}
                onChange={shareExpires.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[11px] text-muted">Delivery</Text>
              <Segmented
                accessibilityLabel="Share delivery"
                items={[
                  { value: "hosted", label: "Hosted link" },
                  { value: "device", label: "Device" },
                ]}
                value={shareMode()}
                onChange={(value) => shareMode.set(value === "device" ? "device" : "hosted")}
              />
            </View>
          </View>
          <If when={shareMode() === "device"}>
            <View class="gap-1">
              <Text class="text-[11px] text-muted">Registered recipient device</Text>
              <TextInput
                testID="share-recipient"
                accessibilityLabel="Share recipient"
                placeholder="recipient device id"
                value={shareRecipient()}
                onChange={shareRecipient.set}
              />
            </View>
          </If>
          <View class="flex-row flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              testID="share-preview"
              disabled={shareBusy()}
              busy={shareBusy() && !shareConfirm()}
              onPress={() => {
                void previewShare();
              }}
            >
              <Text class="text-[12px] font-medium">Preview disclosure</Text>
            </Button>
            <Button
              variant="primary"
              size="sm"
              testID="share-create"
              disabled={shareBusy() || !preview?.digest || (shareMode() === "device" && !shareRecipient().trim())}
              onPress={() => shareConfirm.set(true)}
            >
              <Text class="text-[12px] font-medium">Create fixed snapshot share</Text>
            </Button>
          </View>
        </View>

        <If when={preview !== null}>
          <View class="gap-2 rounded-lg border border-rule bg-card p-3" testID="share-preview-panel">
            <Text class="text-[13px] font-semibold text-ink">Disclosure preview</Text>
            <View class="flex-row flex-wrap items-center gap-2">
              <Badge variant="verified" label="Frozen snapshot" />
              <Badge variant="default" label={String(preview?.record_count ?? 0) + " record(s)"} />
              <Badge variant="default" label={String(preview?.attachment_count ?? 0) + " attachment(s)"} />
              <Badge variant="warning" label={String(preview?.redactions ?? 0) + " redaction(s)"} />
            </View>
            <Text class="font-mono text-[11px] text-muted">scope {preview?.scope}</Text>
            <Text class="font-mono text-[10px] text-muted">
              digest {preview?.digest}
            </Text>
            <Text class="text-[11px] text-muted">
              The confirmation digest locks the exact redacted payload. Any Version change requires a new preview.
            </Text>
          </View>
        </If>

        <If when={created !== null}>
          <View class="gap-2 rounded-lg border border-verified/30 bg-verified/10 p-3" testID="share-created-panel">
            <View class="flex-row items-center gap-2">
              <Icon name="CheckCircle2" size={14} tone="verified" />
              <Text class="text-[13px] font-semibold text-ink">Snapshot share created</Text>
            </View>
            <Text class="font-mono text-[11px] text-ink">
              {created?.url ?? created?.id ?? ""}
            </Text>
            <Text class="font-mono text-[11px] text-muted">
              id {created?.id} · scope {created?.scope} · {created?.mode ?? "hosted"}
            </Text>
          </View>
        </If>
      </ScrollArea>
    );
  }

  const tabItems = [
    { value: "workline", label: "Workline" },
    { value: "history", label: "Versions" },
  ];
  const showFailed = computed(
    () => showError() !== undefined && show()?.thread.id !== props.threadId,
  );
  const loadingFirst = computed(() => show() === undefined && showError() === undefined);
  const currentThread = computed(() => thread());

  if (!props.threadId) {
    return <EmptyState icon="FileStack" title="Select a Thread" description="Choose a Thread from the list." />;
  }

  return (
    <View class="relative flex-1 min-h-0 min-w-0 flex-col bg-background" testID="thread-detail">
      <If when={showLoading()}>
        <View
          testID="thread-loading-bar"
          class="absolute left-0 right-0 top-0 z-30 h-[2px] bg-accent/60 animate-pulse"
        />
      </If>
      <View class="shrink-0 gap-2.5 border-b border-rule px-4 py-3">
        <View class="flex-row flex-wrap items-center gap-2">
          <Text
            testID="thread-title"
            class="min-w-0 flex-1 shrink truncate text-[15px] font-semibold text-ink"
          >
            {currentThread()?.title ?? "Loading Thread…"}
          </Text>
          <If when={currentThread() !== undefined}>
            <Badge
              variant={deleted() ? "danger" : archived() ? "warning" : "default"}
              label={
                deleted()
                  ? "Deleted"
                  : archived()
                    ? "Archived"
                    : effectiveThreadSyncLabel(
                        currentThread()?.sync_state ?? "pending",
                        currentThread()?.policy ?? "inherit",
                        spacePolicy(),
                      )
              }
            />
            <Text class="font-mono text-[10px] text-muted">
              {shortHash(currentThread()?.id, 10)}
            </Text>
          </If>
        </View>
        <View class="flex-row flex-wrap items-center gap-1.5">
          <Button
            variant="primary"
            size="sm"
            testID="thread-continue"
            disabled={currentThread() === undefined}
            onPress={openContinue}
          >
            <Icon name="Play" size={12} tone="accent-ink" />
            <Text class="text-[12px] font-medium">Continue</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="thread-fork"
            disabled={actionBusy() !== null || currentThread() === undefined}
            onPress={() => {
              forkTitle.set("");
              forkModal.set(true);
            }}
          >
            <Icon name="GitFork" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">Fork</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="thread-edit"
            disabled={currentThread() === undefined}
            onPress={() => {
              editTurnId.set("");
              studioModal.set(true);
            }}
          >
            <Icon name="Clapperboard" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">Edit</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="thread-share-open"
            onPress={() => {
              sharePreview.set(null);
              shareCreated.set(null);
              shareModal.set(true);
            }}
          >
            <Icon name="Share2" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">Share</Text>
          </Button>
          <Button
            variant="ghost"
            size="sm"
            testID="thread-more"
            disabled={currentThread() === undefined}
            onPress={() => moreModal.set(true)}
          >
            <Icon name="SlidersHorizontal" size={12} tone="muted" />
            <Text class="text-[12px] font-medium">More</Text>
          </Button>
        </View>
        <View class="flex-row flex-wrap items-center gap-3">
          <Text class="font-mono text-[11px] text-muted">
            head {shortHash(headVersion(), 12)}
          </Text>
          <If when={currentThread()?.forked_from !== null && currentThread()?.forked_from !== undefined}>
            <Text class="font-mono text-[11px] text-muted">
              forked from {shortHash(currentThread()?.forked_from?.thread_id, 10)} @ {shortHash(currentThread()?.forked_from?.version_id, 10)}
            </Text>
          </If>
          <If when={currentThread()?.space_id}>
            <Text class="font-mono text-[11px] text-muted">Space {currentThread()?.space_id}</Text>
          </If>
        </View>
      </View>

      <Tabs
        class="shrink-0 px-4"
        items={tabItems}
        value={currentTab()}
        onChange={(value) => setTab(value as ThreadTab)}
        accessibilityLabel="Thread views"
      />

      <If when={showFailed()}>
        <ErrorState
          message={shortError(showError(), "Could not load Thread")}
          onRetry={() => requestThreadRefresh()}
        />
      </If>
      <If when={loadingFirst()}>
        <View class="gap-2 p-4">
          <Skeleton class="h-6 w-1/3" />
          <Skeleton class="h-24 w-full" />
          <Skeleton class="h-24 w-full" />
        </View>
      </If>
      <If when={show() !== undefined && !showFailed()}>
        <If when={currentTab() === "workline"}>{renderTimeline()}</If>
        <If when={currentTab() === "history"}>{renderVersions()}</If>
      </If>

      <Modal
        open={moreModal()}
        title="Thread actions"
        description="Advanced operations on this Thread. Context-changing edits create new Versions and clear any live binding."
        onOpenChange={moreModal.set}
        footer={
          <Button
            variant="outline"
            testID="thread-more-close"
            onPress={() => moreModal.set(false)}
          >
            <Text class="text-[13px] font-medium">Close</Text>
          </Button>
        }
      >
        <View class="flex-row flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            testID="thread-merge"
            disabled={actionBusy() !== null}
            onPress={() => {
              moreModal.set(false);
              mergeSource.set("");
              mergeTurns.set("");
              mergeModal.set(true);
            }}
          >
            <Icon name="GitMerge" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">Merge / cherry-pick</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="thread-compose"
            onPress={() => {
              moreModal.set(false);
              composeSources.set(props.threadId);
              composeTitle.set("");
              composeModal.set(true);
            }}
          >
            <Icon name="Layers" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">Compose new Thread</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="thread-split"
            onPress={() => {
              moreModal.set(false);
              splitTurns.set("");
              splitTitle.set("");
              splitModal.set(true);
            }}
          >
            <Icon name="Scissors" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">Split Version</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="thread-archive"
            disabled={actionBusy() !== null}
            onPress={() => {
              moreModal.set(false);
              archiveModal.set(true);
            }}
          >
            <Icon name="Bookmark" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">
              {archived() ? "Unarchive" : "Archive"}
            </Text>
          </Button>
          <Button
            variant="danger-outline"
            size="sm"
            testID="thread-delete"
            disabled={actionBusy() !== null}
            onPress={() => {
              moreModal.set(false);
              deleteModal.set(true);
            }}
          >
            <Icon name="Trash2" size={12} tone="danger" />
            <Text class="text-[12px] font-medium text-danger">
              {deleted() ? "Undelete" : "Delete"}
            </Text>
          </Button>
        </View>
      </Modal>

      <Modal
        open={studioModal()}
        title="Thread editor"
        description="Edits derive immutable Turns and a new Version. Derived heads clear any live binding."
        onOpenChange={(open) => {
          if (!open && actionBusy() === null) studioModal.set(false);
        }}
        footer={
          <Button
            variant="outline"
            testID="studio-close"
            onPress={() => studioModal.set(false)}
          >
            <Text class="text-[13px] font-medium">Close</Text>
          </Button>
        }
      >
        {renderStudio()}
      </Modal>

      <Modal
        open={shareModal()}
        title="Share Version snapshot"
        description="Frozen capability grant scoped to this exact immutable Version."
        onOpenChange={(open) => {
          if (!open && !shareBusy()) shareModal.set(false);
        }}
        footer={
          <Button
            variant="outline"
            testID="share-close"
            disabled={shareBusy()}
            onPress={() => shareModal.set(false)}
          >
            <Text class="text-[13px] font-medium">Close</Text>
          </Button>
        }
      >
        {renderShare()}
      </Modal>

      <Modal
        open={forkModal()}
        title="Fork Thread"
        description="A branch is a new Thread at the current Version. No body bytes are copied and the fork has no live binding."
        onOpenChange={forkModal.set}
        footer={
          <View class="flex-row gap-2">
            <Button variant="outline" onPress={() => forkModal.set(false)}>
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="fork-confirm"
              disabled={actionBusy() !== null}
              busy={actionBusy() === "fork"}
              onPress={() => {
                void submitFork();
              }}
            >
              <Text class="text-[13px] font-medium">Create fork</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-1">
          <Text class="text-[12px] font-medium text-ink">Fork title (optional)</Text>
          <TextInput
            testID="fork-title"
            accessibilityLabel="Fork title"
            placeholder={currentThread()?.title ? `${currentThread()?.title} (fork)` : "Fork title"}
            value={forkTitle()}
            onChange={forkTitle.set}
          />
        </View>
      </Modal>

      <Modal
        open={mergeModal()}
        title="Merge / cherry-pick Turns"
        description="Create a new Version with parents = current head + source Version(s). The binding is cleared."
        onOpenChange={mergeModal.set}
        footer={
          <View class="flex-row gap-2">
            <Button variant="outline" onPress={() => mergeModal.set(false)}>
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="merge-confirm"
              disabled={actionBusy() !== null}
              busy={actionBusy() === "merge"}
              onPress={() => {
                void submitMerge();
              }}
            >
              <Text class="text-[13px] font-medium">Merge into Thread</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2">
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Source Thread id or ref</Text>
            <TextInput
              testID="merge-source"
              accessibilityLabel="Merge source"
              placeholder="thread id, thread/<id>@<version>, or version:<id>"
              value={mergeSource()}
              onChange={mergeSource.set}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Selected Turn ids (optional, all when empty)</Text>
            <TextInput
              testID="merge-turns"
              accessibilityLabel="Merge turns"
              placeholder="turn-a, turn-b"
              value={mergeTurns()}
              onChange={mergeTurns.set}
            />
          </View>
        </View>
      </Modal>

      <Modal
        open={composeModal()}
        title="Compose new Thread"
        description="Create a new Thread with a multi-parent initial Version from selected Turns or Versions. Composed heads have no live binding."
        onOpenChange={composeModal.set}
        footer={
          <View class="flex-row gap-2">
            <Button variant="outline" onPress={() => composeModal.set(false)}>
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="compose-confirm"
              disabled={actionBusy() !== null}
              busy={actionBusy() === "compose"}
              onPress={() => {
                void submitCompose();
              }}
            >
              <Text class="text-[13px] font-medium">Create composed Thread</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2">
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Source Threads or version refs (one per line)</Text>
            <TextInput
              testID="compose-sources"
              accessibilityLabel="Compose sources"
              multiline
              placeholder={props.threadId}
              value={composeSources()}
              onChange={composeSources.set}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Title</Text>
            <TextInput
              testID="compose-title"
              accessibilityLabel="Compose title"
              placeholder="Composed Thread"
              value={composeTitle()}
              onChange={composeTitle.set}
            />
          </View>
        </View>
      </Modal>

      <Modal
        open={splitModal()}
        title="Split Version into new Thread"
        description="Create a new Thread whose head Version selects a subset of Turns. The original Thread stays unchanged."
        onOpenChange={splitModal.set}
        footer={
          <View class="flex-row gap-2">
            <Button variant="outline" onPress={() => splitModal.set(false)}>
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="split-confirm"
              disabled={actionBusy() !== null}
              busy={actionBusy() === "split"}
              onPress={() => {
                void submitSplit();
              }}
            >
              <Text class="text-[13px] font-medium">Create split Thread</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2">
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Turn ids for the new Thread</Text>
            <TextInput
              testID="split-turns"
              accessibilityLabel="Split turns"
              placeholder="turn-a, turn-b"
              value={splitTurns()}
              onChange={splitTurns.set}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Title</Text>
            <TextInput
              testID="split-title"
              accessibilityLabel="Split title"
              placeholder={`${currentThread()?.title ?? "Thread"} (split)`}
              value={splitTitle()}
              onChange={splitTitle.set}
            />
          </View>
        </View>
      </Modal>

      <Modal
        open={continueModal()}
        title={canResume() ? "Resume session" : "Start new session from Thread"}
        description={
          canResume()
            ? "Reattach the bound agent session with ACP session/load on an explicit node target. The session context matches this head, so no replay is needed."
            : "No resumable session for this head. Continuing starts a new agent session (session/new) seeded from this Version's Turns — context edits, forks, composes and stale bindings require replay."
        }
        onOpenChange={continueModal.set}
        footer={
          <View class="flex-row flex-wrap justify-end gap-2">
            <Button variant="outline" onPress={() => continueModal.set(false)}>
              <Text class="text-[13px] font-medium">Close</Text>
            </Button>
            <Button
              variant="outline"
              testID="continue-plan"
              disabled={actionBusy() !== null || !continueConsent()}
              busy={actionBusy() === "continue"}
              onPress={() => {
                void submitContinue();
              }}
            >
              <Text class="text-[13px] font-medium">Plan only</Text>
            </Button>
            <Button
              variant="primary"
              testID="continue-stream-start"
              disabled={
                actionBusy() !== null ||
                !continueConsent() ||
                continueCommand().trim().length === 0
              }
              busy={actionBusy() === "continue"}
              onPress={() => {
                void startContinueStream();
              }}
            >
              <Text class="text-[13px] font-medium">Start live</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2.5">
          <View class="rounded-md border border-rule bg-surface px-3 py-2">
            <Text class="text-[12px] leading-5 text-muted">
              {binding()
                ? `Bound session: ${binding()?.provider} / ${binding()?.session_id} · ${binding()?.cwd} · ${binding()?.transport}`
                : "Unbound or derived head: replay starts a new agent session seeded from selected Turns."}
            </Text>
            <Text class="text-[11px] leading-4 text-muted">
              Plan only checks resume/replay without launching a process. Fill an ACP command to
              start a live session and stream updates into the Workline.
            </Text>
          </View>
          <View class="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Node target</Text>
              <TextInput
                testID="continue-node"
                accessibilityLabel="Node target"
                placeholder="local"
                value={continueNode()}
                onChange={continueNode.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Absolute cwd</Text>
              <TextInput
                testID="continue-cwd"
                accessibilityLabel="Absolute cwd"
                placeholder="/absolute/path"
                value={continueCwd()}
                onChange={continueCwd.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Provider</Text>
              <TextInput
                testID="continue-provider"
                accessibilityLabel="Continue provider"
                placeholder="codex"
                value={continueProvider()}
                onChange={continueProvider.set}
              />
            </View>
          </View>
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Prompt (resume)</Text>
            <TextInput
              testID="continue-prompt"
              accessibilityLabel="Continue prompt"
              multiline
              placeholder="What should the agent do next?"
              value={continuePrompt()}
              onChange={continuePrompt.set}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">ACP agent command (live)</Text>
            <TextInput
              testID="continue-command"
              accessibilityLabel="ACP agent command"
              placeholder="codex-acp"
              value={continueCommand()}
              onChange={continueCommand.set}
            />
            <Text class="text-[11px] leading-4 text-muted">
              Required for Start live; argv is split on whitespace and supports quotes.
            </Text>
          </View>
          <CheckRow
            testID="continue-consent"
            checked={continueConsent()}
            onChange={continueConsent.set}
            label="I consent to execution on this node target"
          />
          <If when={continueResult() !== null}>
            <View class="gap-1.5 rounded-md border border-verified/30 bg-verified/10 px-3 py-2" testID="continue-plan-result">
              <Text class="text-[12px] font-semibold text-ink">
                Plan: {continueResult()?.plan?.mode ?? continueResult()?.mode} ({continueResult()?.plan?.reason || continueResult()?.reason || "ready"})
              </Text>
              <Text class="font-mono text-[11px] text-muted">
                provider {continueResult()?.plan?.provider}
                {(continueResult()?.plan?.mode ?? continueResult()?.mode) === "resume"
                  ? ` · resume session ${continueResult()?.plan?.session_id ?? ""}`
                  : " · new agent session (replay seed from selected Turns)"}
              </Text>
            </View>
          </If>
        </View>
      </Modal>

      <Modal
        open={bindModal()}
        title={binding() ? "Replace live binding" : "Bind live session"}
        description="Bind this Thread head to an existing ACP or native session on this node. Binding metadata stays local and never syncs."
        onOpenChange={bindModal.set}
        footer={
          <View class="flex-row gap-2">
            <Button variant="outline" onPress={() => bindModal.set(false)}>
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="bind-confirm"
              disabled={actionBusy() !== null}
              busy={actionBusy() === "bind"}
              onPress={() => {
                void submitBind();
              }}
            >
              <Text class="text-[13px] font-medium">Bind session</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2.5">
          <View class="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Provider</Text>
              <TextInput
                testID="bind-provider"
                accessibilityLabel="Binding provider"
                placeholder="codex"
                value={bindProvider()}
                onChange={bindProvider.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Session id</Text>
              <TextInput
                testID="bind-session-id"
                accessibilityLabel="Binding session id"
                placeholder="provider session id"
                value={bindSessionId()}
                onChange={bindSessionId.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Absolute cwd</Text>
              <TextInput
                testID="bind-cwd"
                accessibilityLabel="Binding cwd"
                placeholder="/absolute/path"
                value={bindCwd()}
                onChange={bindCwd.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Transport</Text>
              <Segmented
                accessibilityLabel="Binding transport"
                items={[
                  { value: "acp", label: "ACP" },
                  { value: "native", label: "Native" },
                ]}
                value={bindTransport()}
                onChange={(value) =>
                  bindTransport.set(value === "native" ? "native" : "acp")
                }
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Capabilities</Text>
              <TextInput
                testID="bind-capabilities"
                accessibilityLabel="Binding capabilities"
                placeholder="resume, replay"
                value={bindCapabilities()}
                onChange={bindCapabilities.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Lease holder (optional)</Text>
              <TextInput
                testID="bind-lease-holder"
                accessibilityLabel="Binding lease holder"
                placeholder="this node"
                value={bindLeaseHolder()}
                onChange={bindLeaseHolder.set}
              />
            </View>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Lease until (optional)</Text>
              <TextInput
                testID="bind-until"
                accessibilityLabel="Binding lease expiry"
                placeholder="2027-01-01T00:00:00Z"
                value={bindUntil()}
                onChange={bindUntil.set}
              />
            </View>
          </View>
          <CheckRow
            testID="bind-replace"
            checked={bindReplace()}
            onChange={bindReplace.set}
            label="Replace an existing binding on this Thread"
          />
        </View>
      </Modal>

      <ConfirmDialog
        open={unbindConfirm()}
        onOpenChange={unbindConfirm.set}
        title="Clear live binding?"
        description="The Thread and its Versions stay unchanged. Only the local runtime binding and lease are removed."
        confirmLabel="Unbind"
        confirmTestID="unbind-confirm"
        pending={actionBusy() === "unbind"}
        onConfirm={() => {
          void unbindThread();
        }}
      />

      <ConfirmDialog
        open={archiveModal()}
        onOpenChange={archiveModal.set}
        title={archived() ? "Unarchive Thread?" : "Archive Thread?"}
        description={
          archived()
            ? "Return this Thread to the active Thread list."
            : "Archive hides this Thread from the default list. Nothing is deleted and you can unarchive it later."
        }
        confirmLabel={archived() ? "Unarchive" : "Archive"}
        pending={actionBusy() === "archive"}
        onConfirm={() => {
          const next = !archived();
          void runAction(
            "archive",
            { op: "thread_archive", thread: props.threadId, archived: next },
            next ? "Thread archived (reversible)" : "Thread unarchived",
          ).then((result) => {
            if (result) archiveModal.set(false);
          });
        }}
      />

      <ConfirmDialog
        open={deleteModal()}
        onOpenChange={deleteModal.set}
        title={deleted() ? "Undelete Thread?" : "Delete Thread tombstone?"}
        description={
          deleted()
            ? "Restore this Thread from its reversible tombstone."
            : "Delete writes a reversible tombstone; content is retained until no Version, share or replica reference remains."
        }
        confirmLabel={deleted() ? "Undelete" : "Delete"}
        destructive={!deleted()}
        pending={actionBusy() === "delete"}
        onConfirm={() => {
          const next = !deleted();
          void runAction(
            "delete",
            { op: "thread_delete", thread: props.threadId, deleted: next },
            next ? "Thread tombstoned (reversible)" : "Thread undeleted",
          ).then((result) => {
            if (result) deleteModal.set(false);
          });
        }}
      />

      <ConfirmDialog
        open={restoreTarget() !== null}
        onOpenChange={(open) => {
          if (!open) restoreTarget.set(null);
        }}
        title="Restore earlier Version?"
        description="Restore creates a new Version with the restored ordered Turns and clears the binding. History is never rewritten."
        confirmLabel="Restore Version"
        pending={actionBusy() === "restore"}
        onConfirm={() => {
          const target = restoreTarget();
          if (target) void restoreVersion(target);
        }}
      >
        <View class="rounded-md border border-rule bg-surface px-3 py-2">
          <Text class="font-mono text-[11px] text-ink">
            {shortHash(restoreTarget()?.id, 16)} · {restoreTarget()?.turns.length ?? 0} Turn(s)
          </Text>
        </View>
      </ConfirmDialog>

      <ConfirmDialog
        open={shareConfirm()}
        onOpenChange={shareConfirm.set}
        title="Create fixed Version snapshot share?"
        description="This publishes the exact redacted projection previewed below. It is frozen at this Version and remains an immutable capability grant until revoked or expired. Hosted links are decrypted server-side for preview; device capabilities are end-to-end encrypted to the recipient."
        confirmLabel={shareMode() === "device" ? "Create device share" : "Create hosted link"}
        pending={shareBusy()}
        onConfirm={() => {
          void confirmShare();
        }}
      >
        <View class="gap-1.5 rounded-md border border-rule bg-surface px-3 py-2">
          <Text class="font-mono text-[11px] text-ink">
            {sharePreview()?.scope}
          </Text>
          <Text class="font-mono text-[10px] text-muted">
            preview digest {sharePreview()?.digest}
          </Text>
          <Text class="text-[11px] text-muted">
            {sharePreview()?.record_count ?? 0} record(s) · {sharePreview()?.attachment_count ?? 0} attachment(s) · {sharePreview()?.redactions ?? 0} redaction(s)
          </Text>
        </View>
      </ConfirmDialog>
    </View>
  );
}
