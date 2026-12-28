import type { ScrollRef } from "nsh";
import {
  computed,
  effect,
  keymap,
  linkedSignal,
  signal,
  Text,
  untracked,
  View,
  windowSize,
} from "nsh";
import { desk, focusMode, inspectId, returnStack, returnToFocus, roomPages, roomVersions, roomPositionKey } from "../app/attention-state";
import {
  closePeek,
  focusThread,
  narrowRail,
  peek,
  peekOpen,
  railVisible,
  resetAttentionView,
  showSurface,
  surfaceActivityId,
  surfaceTerminalId,
  toggleRadar,
  workSurface,
} from "../app/attention-controller";
import { goBack, route } from "../app/router";
import {
  deselectTurns,
  isTurnSelected,
  selectTurns,
  selectionKey,
  toggleTurnSelection,
  type SelectedTurn,
} from "../app/selection-state";
import {
  cacheThreadShow,
  cacheThreadVersions,
  cachedThreadShow,
  cachedThreadVersions,
} from "../app/thread-cache";
import {
  cancelThreadStream,
  continueDialogRequested,
  dismissStreamJob,
  effectiveThreadSyncLabel,
  rememberRoomScroll,
  requestThreadRefresh,
  roomScrollTop,
  streamJobs,
  threadRefreshVersion,
  threadShareRequested,
  type ThreadStreamState,
} from "../app/thread-state";
import { errorTextOr } from "../console/common";
import { CheckRow } from "../console/controls";
import {
  TURN_PAGE_SIZE,
  actionSummary,
  provenanceLine,
  shortHash,
  segmentFields,
  turnNumber,
  turnNumberLabel,
  turnPreview,
  turnSegments,
  type TurnSegment,
} from "../console/thread-model";
import {
  getThreadVersions,
  showThread,
  threadCall,
  type Thread,
  type ThreadSharePreview,
  type ThreadShowResult,
  type ThreadVersion,
  type Turn,
} from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button, IconButton, TextLink } from "../ui/button";
import { ConfirmDialog, Modal } from "../ui/dialog";
import { EmptyState, ErrorState, Skeleton } from "../ui/empty-state";
import { Icon, type IconName } from "../ui/icon";
import { TextInput } from "../ui/input";
import { MarkdownView } from "../ui/markdown";
import { ScrollArea } from "../ui/scroll";
import { Segmented } from "../ui/tabs";
import { toast } from "../ui/toast";
import { RoomComposer } from "./room-composer";
import {
  ActivityDetail,
  ActivityGraphSurface,
  RoomRail,
  TerminalSurface,
} from "./room-activity";
import { ChangesSurface } from "./room-changes";
import { RoomVersionGraph } from "./room-versions";
import { ReturnButton } from "./attention";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

function turnClock(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

function messageRoleLabel(role: string): string {
  switch (role.trim().toLowerCase()) {
    case "user":
      return "You";
    case "assistant":
      return "Assistant";
    case "system":
      return "System";
    case "reasoning":
      return "Reasoning";
    case "tool":
      return "Tool";
    default:
      return role.trim() || "Message";
  }
}

function SegmentView(props: { segment: TurnSegment }) {
  const view = () => segmentFields(props.segment);
  const role = () => view().role.trim().toLowerCase();
  return (
    <View class="gap-1">
      <If when={view().kind === "attachment"}>
        <View class="flex-row flex-wrap items-center gap-1.5 rounded-md border border-rule bg-surface px-2 py-1.5">
          <Icon name="Paperclip" size={12} tone="muted" />
          <Text class="text-[12px] font-medium text-ink">{view().name}</Text>
          <Text class="font-mono text-[11px] text-muted">{view().mediaType}</Text>
          <If when={Boolean(view().hash)}>
            <Text class="font-mono text-[10px] text-muted">
              {shortHash(view().hash, 10)}
            </Text>
          </If>
          <If when={Boolean(view().bytes)}>
            <Text class="font-mono text-[10px] text-muted">{view().bytes}</Text>
          </If>
        </View>
      </If>
      <If when={view().kind === "message" && role() === "user"}>
        <View testID="user-message" class="w-full min-w-0 flex-row justify-end">
          <View class="max-w-[86%] gap-1 rounded-2xl border border-rule/70 bg-surface px-3.5 py-2.5">
            <MarkdownView text={view().text} testID="message-markdown" />
          </View>
        </View>
      </If>
      <If when={view().kind === "message" && role() !== "user"}>
        <View
          testID="assistant-message"
          class={cn(
            "min-w-0 gap-1",
            role() === "assistant" ? "px-0.5" : "rounded-lg border-l-2 border-rule bg-surface/40 py-1 pl-2.5 pr-1",
          )}
        >
          <View class="flex-row items-center gap-1.5">
            <Text class="text-[11px] font-medium text-muted">
              {messageRoleLabel(role())}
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
            <Text class="font-mono text-[11px] font-medium text-ink">
              {view().target}
            </Text>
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
}) {
  const turn = () => props.turn;
  const segments = () => turnSegments(turn());
  const messages = () => segments().filter(segment => segmentFields(segment).kind !== "action");
  const actions = () => segments().filter(segment => segmentFields(segment).kind === "action");
  const actionsOpen = signal(false);
  return (
    <View
      testID={`turn-${turn().turn_id}`}
      class={cn(
        "gap-3 px-5 py-4",
        props.selected && "bg-selection/40",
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
        <Text testID="turn-number" class="font-mono text-[11px] font-semibold text-muted">
          {props.number}
        </Text>
        <If when={Boolean(turn().provenance.provider)}>
          <Text class="text-[11px] text-muted">{turn().provenance.provider}</Text>
        </If>
        <If when={Boolean(turn().provenance.source_kind && turn().provenance.source_kind !== "manual")}>
          <Text class="text-[11px] text-muted">{turn().provenance.source_kind}</Text>
        </If>
        <If when={turnClock(turn().created_at).length > 0}>
          <Text class="font-mono text-[10px] text-muted/80">{turnClock(turn().created_at)}</Text>
        </If>
        <View class="flex-1" />
        <If when={Boolean(turn().derived_from)}>
          <Badge variant="warning" label={"derived " + shortHash(turn().derived_from, 8)} />
        </If>
        <Text class="shrink-0 font-mono text-[10px] text-muted/70">{shortHash(turn().turn_id, 8)}</Text>
      </View>
      <View class="gap-3">
        <Each of={messages()} key={(segment) => segment.key}>
          {(segment) => <SegmentView segment={segment()} />}
        </Each>
      </View>
      <If when={actions().length > 0}>
        <View class="gap-1.5">
          <View class="flex-row items-center gap-2">
            <Icon name="Cpu" size={11} tone="muted" />
            <Text
              testID={`turn-actions-summary-${turn().turn_id}`}
              class="min-w-0 flex-1 truncate text-[11px] leading-4 text-muted"
            >
              {actionSummary(actions())}
            </Text>
            <Button variant="ghost" size="sm" class="h-6 px-2" testID={"turn-actions-toggle-" + turn().turn_id} onPress={() => actionsOpen.update(value => !value)}>
              <Text class="text-[11px] text-muted">{actionsOpen() ? "Hide" : "Details"}</Text>
            </Button>
          </View>
          <If when={actionsOpen()}>
            <View class="gap-2 border-l-2 border-rule/70 pl-2.5">
              <Each of={actions()} key={(segment) => segment.key}>
                {(segment) => <SegmentView segment={segment()} />}
              </Each>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}

function streamIcon(status: string): IconName {
  if (status === "running") return "LoaderCircle";
  if (status === "error") return "TriangleAlert";
  if (status === "cancelled") return "Ban";
  return "CheckCircle2";
}

function streamTone(status: string): "verified" | "danger" | "warn" | "muted" {
  if (status === "running" || status === "done") return "verified";
  if (status === "error") return "danger";
  if (status === "cancelled") return "warn";
  return "muted";
}

function StreamJobCard(props: { job: ThreadStreamState; primary: boolean }) {
  const job = () => props.job;
  const primary = () => props.primary;
  const resultVersion = () => job().result?.version?.id ?? "";
  const resultTurns = () => job().result?.version?.turns?.length ?? 0;
  const branch = () => job().result?.branch === true;
  const canInspect = () => desk().activities.some((item) => item.id === job().jobId);
  const title = () =>
    job().status === "running"
      ? "Working"
      : job().status === "error"
        ? "Agent error"
        : job().status === "cancelled"
          ? "Stopped"
          : "Assistant";

  return (
    <View
      testID={`stream-job-${job().jobId}`}
      class="gap-1.5 px-1 py-1"
    >
      <View class="flex-row flex-wrap items-center gap-1.5">
        <Icon
          name={streamIcon(job().status)}
          size={12}
          tone={streamTone(job().status)}
          class={job().status === "running" ? "animate-spin" : undefined}
        />
        <Text class="text-[12px] font-semibold text-ink">{title()}</Text>
        <If when={job().mode.length > 0}>
          <Text class="font-mono text-[10px] text-muted">{job().mode}</Text>
        </If>
        <If when={job().participant.length > 0}>
          <Text class="font-mono text-[10px] text-muted">{job().participant}</Text>
        </If>
        <View class="flex-1" />
        <If when={canInspect()}>
          <Button
            variant="ghost"
            size="sm"
            class="h-6 px-2"
            testID={`stream-inspect-${job().jobId}`}
            onPress={() => peek(job().jobId)}
          >
            <Text class="text-[10px] font-medium">Inspect</Text>
          </Button>
        </If>
        <If when={job().status === "running"}>
          <Button
            variant="outline"
            size="sm"
            class="h-6 px-2"
            testID={`stream-cancel-${job().jobId}`}
            disabled={job().cancelRequested}
            onPress={() => {
              void cancelThreadStream(job().jobId);
            }}
          >
            <Icon name="Ban" size={10} tone="ink" />
            <Text class="text-[10px] font-medium">
              {job().cancelRequested ? "Stopping…" : "Stop"}
            </Text>
          </Button>
        </If>
        <If when={job().status !== "running"}>
          <IconButton
            icon="X"
            label="Dismiss stream"
            testID={`stream-dismiss-${job().jobId}`}
            class="h-6 w-6"
            iconSize={11}
            onPress={() => dismissStreamJob(job().jobId)}
          />
        </If>
      </View>
      <If when={job().text.length > 0}>
        <ScrollArea class="max-h-32" contentClass="gap-0">
          <MarkdownView
            text={job().text}
            testID={primary() ? "stream-markdown" : `stream-markdown-${job().jobId}`}
          />
        </ScrollArea>
      </If>
      <If when={job().status === "running" && job().text.length === 0}>
        <Text testID={`stream-waiting-${job().jobId}`} class="text-[12px] text-muted">
          Waiting for the agent…
        </Text>
      </If>
      <If when={job().error.length > 0}>
        <Text
          testID={`stream-error-${job().jobId}`}
          class="text-[11px] leading-4 text-danger"
        >
          {job().error}
        </Text>
      </If>
      <If when={job().status === "done"}>
        <View
          testID={`stream-result-${job().jobId}`}
          class="flex-row flex-wrap items-center gap-1.5"
        >
          <Text class="text-[11px] leading-4 text-muted">
            Turn committed to this Thread
            {branch() ? " · saved to a separate version (parallel fork)" : ""}
          </Text>
          <If when={resultVersion().length > 0}>
            <Text class="font-mono text-[10px] text-muted">
              Version {shortHash(resultVersion(), 10)}
              {resultTurns() > 0 ? ` · ${resultTurns()} Turn(s)` : ""}
            </Text>
          </If>
        </View>
      </If>
      <If when={job().status === "cancelled"}>
        <Text class="text-[11px] leading-4 text-warn">
          Stream cancelled — no Turn committed.
        </Text>
      </If>
      <If when={branch() && job().status === "done"}>
        <Text class="text-[10px] leading-4 text-warn">
          The head advanced elsewhere while this run finished, so the result was kept
          as a parallel version.
        </Text>
      </If>
    </View>
  );
}


export function ThreadDetailScreen(props: { threadId: string }) {
  const viewingVersion = linkedSignal<string | undefined>(() => roomVersions.get(props.threadId));
  effect(() => {
    const id = props.threadId;
    const version = viewingVersion();
    if (version) roomVersions.set(id, version);
    else roomVersions.delete(id);
  });
  const turnContextKey = computed(
    () => roomPositionKey(props.threadId, viewingVersion()),
  );
  const turnBaseKey = computed(
    () => `${turnContextKey()}:${threadRefreshVersion()}`,
  );
  const turnPage = linkedSignal<number>(() => {
    return roomPages.get(turnContextKey()) ?? 1;
  });
  const pageKey = computed(() => `${turnBaseKey()}:${turnPage()}`);
  const initialShow = untracked(() =>
    cachedThreadShow(props.threadId, viewingVersion(), turnPage()),
  );
  const initialVersions = untracked(() => cachedThreadVersions(props.threadId));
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
    const key = `${props.threadId}:${threadRefreshVersion()}`;
    if (key === lastVersionsKey) return;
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

  const showForThread = computed<ThreadShowResult | undefined>(() => {
    const value = show();
    return value && value.thread.id === props.threadId ? value : undefined;
  });
  const thread = computed<Thread | undefined>(() => showForThread()?.thread);
  const turns = computed(() => showForThread()?.turns ?? []);
  const totalTurns = computed(() => showForThread()?.total_turns ?? turns().length);
  const totalTurnPages = computed(() =>
    Math.max(1, Math.ceil(totalTurns() / TURN_PAGE_SIZE)),
  );
  const turnPageStart = computed(() =>
    turns().length === 0 ? 0 : (turnPage() - 1) * TURN_PAGE_SIZE + 1,
  );
  const turnPageEnd = computed(
    () => (turnPage() - 1) * TURN_PAGE_SIZE + turns().length,
  );
  const isHead = computed(() => showForThread()?.is_head ?? true);
  const activeRun = computed(() => showForThread()?.active_run ?? null);
  const forkOrigin = computed(
    () => showForThread()?.fork_origin ?? thread()?.forked_from ?? null,
  );
  const headVersion = computed(
    () =>
      thread()?.head_version ??
      versions().find((version) => version.is_head)?.id ??
      show()?.thread.head_version ??
      "",
  );
  const targetVersion = computed(() => viewingVersion() ?? headVersion());
  const canResume = computed(() => {
    const current = activeRun();
    return Boolean(
      current &&
        current.session_id &&
        current.status !== "failed" &&
        current.status !== "cancelled" &&
        current.last_version === targetVersion(),
    );
  });
  const selectionVersionId = computed(() => showForThread()?.version.id ?? "");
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
      items.every((turn) =>
        isTurnSelected(selectionKey(props.threadId, versionId, turn.turn_id)),
      )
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
    if (target !== turnPage()) {
      roomPages.set(turnContextKey(), target);
      turnPage.set(target);
    }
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
  const archiveModal = signal(false);
  const deleteModal = signal(false);
  const shareModal = signal(false);
  const restoreTarget = signal<ThreadVersion | null>(null);
  const composerFocusRequest = signal(0);
  let handledContinueRequest = untracked(() => continueDialogRequested());
  let handledShareRequest = untracked(() => threadShareRequested());

  function requestComposerFocus() {
    showSurface("conversation");
    closePeek();
    narrowRail.set(false);
    composerFocusRequest.update((value) => value + 1);
  }

  effect(() => {
    const request = continueDialogRequested();
    if (request === 0 || request === handledContinueRequest) return;
    handledContinueRequest = request;
    if (route().name === "threads" && props.threadId) {
      requestComposerFocus();
    }
  });

  async function runAction(
    key: string,
    request: Record<string, unknown>,
    success: string,
  ): Promise<Record<string, unknown> | null> {
    if (actionBusy()) return null;
    actionBusy.set(key);
    try {
      const result = await threadCall<Record<string, unknown>>(request);
      toast.success(success);
      requestThreadRefresh();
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
      "Forked Thread at this Version (zero body copy, no inherited Runs)",
    );
    if (result) {
      forkModal.set(false);
      forkTitle.set("");
      const created = result.thread as Thread | undefined;
      const createdId = created?.id;
      if (createdId) {
        openOtherThread(createdId);
      }
    }
  }

  function openOtherThread(threadId: string) {
    focusThread(threadId);
  }

  async function forkVersion(version: ThreadVersion) {
    const result = await runAction(
      "fork-version",
      { op: "thread_fork", thread: props.threadId, version: version.id },
      `Forked Thread at ${shortHash(version.id)}`,
    );
    const created = result?.thread as Thread | undefined;
    if (created?.id) {
      historyOpen.set(false);
      openOtherThread(created.id);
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
      "Merged selected Turns into a new Version",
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
        openOtherThread(created.id);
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
        openOtherThread(created.id);
      }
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
      historyOpen.set(false);
    }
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
    if (route().name === "threads" && props.threadId) {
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

  // --- Attention Surface: Conversation / Terminal / Changes / Activity ------
  const moreModal = signal(false);
  const historyOpen = signal(false);
  const modalOpen = computed(
    () =>
      forkModal() ||
      mergeModal() ||
      composeModal() ||
      splitModal() ||
      shareModal() ||
      shareConfirm() ||
      archiveModal() ||
      deleteModal() ||
      restoreTarget() !== null ||
      moreModal() ||
      historyOpen(),
  );
  const showRail = computed(() => {
    if (focusMode()) return false;
    if (peekOpen()) return true;
    return windowSize().width < 820 ? narrowRail() : railVisible();
  });
  function toggleRailPanel(): void {
    if (focusMode()) {
      focusMode.set(false);
      closePeek();
      if (windowSize().width < 820) narrowRail.set(true);
      else railVisible.set(true);
      return;
    }
    if (windowSize().width < 820) {
      if (showRail()) {
        closePeek();
        narrowRail.set(false);
      } else {
        narrowRail.set(true);
      }
    } else {
      toggleRadar();
    }
  }
  const roomModeLabel = computed(() => (peekOpen() ? "Peek" : focusMode() ? "Focus" : "Live graph"));
  const rootActivities = computed(() =>
    desk().activities.filter(activity => activity.thread === props.threadId && !activity.parent).slice(-4),
  );
  const promotedActivity = computed(() =>
    desk().activities.find(activity => activity.thread === props.threadId && activity.id === surfaceActivityId()),
  );
  const promotedTerminal = computed(() =>
    desk().activities.find(activity => activity.thread === props.threadId && activity.id === surfaceTerminalId()),
  );
  const focusedSurfaceTitle = computed(() => {
    switch (workSurface()) {
      case "graph":
        return "Live graph";
      case "changes":
        return "Changes";
      case "terminal":
        return promotedTerminal()?.title || "Terminal";
      case "activity":
        return promotedActivity()?.title || "Activity";
      default:
        return "Conversation";
    }
  });
  const focusedSurfaceKind = computed(() => {
    switch (workSurface()) {
      case "graph":
        return "Agents, terminals and tools";
      case "changes":
        return "Read-only Git state";
      case "terminal":
        return "Terminal session";
      case "activity":
        return promotedActivity()?.kind || "Activity";
      default:
        return "";
    }
  });

  function toggleFocus() {
    if (focusMode()) {
      focusMode.set(false);
    } else {
      closePeek();
      focusMode.set(true);
    }
  }

  function openActivityInSurface(activityId: string) {
    peek(activityId);
  }

  function unwindInspect() {
    const current = inspectId();
    if (!current) return;
    const activity = desk().activities.find((item) => item.id === current);
    const parent = activity?.parent;
    if (
      parent &&
      desk().activities.some(
        (item) => item.id === parent && item.thread === props.threadId,
      )
    ) {
      inspectId.set(parent);
    } else {
      inspectId.set("");
    }
  }

  function unwindEscape() {
    if (peekOpen()) {
      unwindInspect();
      return;
    }
    if (workSurface() !== "conversation") {
      showSurface("conversation");
      return;
    }
    if (viewingVersion() !== undefined) {
      viewingVersion.set(undefined);
      return;
    }
    if (focusMode()) focusMode.set(false);
  }

  effect(() => {
    const blocked = modalOpen();
    const hasLayer =
      peekOpen() || workSurface() !== "conversation" || viewingVersion() !== undefined || focusMode();
    if (blocked || !hasLayer) return;
    return keymap.bind(
      "escape",
      () => {
        unwindEscape();
      },
      { overFocused: true },
    );
  });

  // Keep inspect/focus honest when the Room unmounts. Interrupt-driven
  // navigation into Inbox owns inspectId/focusMode itself; returning to the
  // same Thread owns its restored view. Leaving to another route or Thread
  // clears any promoted Surface so the next foreground starts in Conversation.
  effect(() => {
    return () => {
      const current = route();
      if (current.name === "inbox") return;
      if (current.name === "threads" && current.threadId === props.threadId) return;
      untracked(() => {
        resetAttentionView();
        focusMode.set(false);
      });
    };
  });

  effect(() => {
    if (windowSize().width >= 820) narrowRail.set(false);
  });

  effect(() => {
    const id = props.threadId;
    const current = inspectId();
    if (!id || !current) return;
    const found = desk().activities.find((item) => item.id === current);
    if (found && found.thread !== id) inspectId.set("");
  });

  // --- Main timeline scroll, preserved per Thread --------------------------
  let timelineScroller: ScrollRef | undefined;
  let restoredScrollThread = "";
  effect(() => {
    const threadId = props.threadId;
    const loaded = showForThread() !== undefined;
    if (!loaded) return;
    if (restoredScrollThread === threadId) return;
    restoredScrollThread = threadId;
    const y = roomScrollTop(threadId);
    if (y <= 0) return;
    const apply = () => {
      timelineScroller?.scrollTo({ y, animated: false });
    };
    queueMicrotask(apply);
    setTimeout(apply, 0);
  });

  const threadJobs = computed(() =>
    Object.values(streamJobs())
      .filter((job) => job.threadId === props.threadId)
      .sort((left, right) => left.seq - right.seq),
  );
  const primaryJobId = computed(() => {
    const jobs = threadJobs();
    if (jobs.length === 0) return "";
    for (let index = jobs.length - 1; index >= 0; index -= 1) {
      const job = jobs[index];
      if (job && job.status === "running") return job.jobId;
    }
    return jobs[jobs.length - 1]?.jobId ?? "";
  });

  function viewVersion(version: ThreadVersion) {
    viewingVersion.set(version.id);
    closePeek();
    narrowRail.set(false);
    historyOpen.set(false);
    showSurface("conversation");
  }

  function renderTimeline() {
    const current = showForThread();
    if (!current) {
      return (
        <View class="flex-1 min-h-0 items-center justify-center">
          <Skeleton class="h-24 w-full" />
        </View>
      );
    }
    const origin = forkOrigin();
    return (
      <ScrollArea
        ref={(node) => {
          timelineScroller = node;
        }}
        testID="thread-timeline"
        class="min-h-0 flex-1"
        contentClass="pb-4"
        contentOffset={{ y: roomScrollTop(props.threadId) }}
        onScroll={(event) => rememberRoomScroll(props.threadId, event.offset.y)}
      >
        <If when={origin !== null && origin !== undefined}>
          <View class="mx-4 mt-3 flex-row flex-wrap items-center gap-2 rounded-md border border-rule bg-surface px-3 py-2">
            <Icon name="GitFork" size={13} tone="muted" />
            <Text class="text-[12px] font-medium text-ink">Fork origin</Text>
            <Text class="font-mono text-[11px] text-muted">
              {shortHash(origin?.thread_id, 10)} @ {shortHash(origin?.version_id, 10)}
            </Text>
          </View>
        </If>
        <If when={!isHead()}>
          <View class="mx-4 mt-2 flex-row flex-wrap items-center gap-2 rounded-md border border-warn/30 bg-warn/10 px-3 py-2">
            <Icon name="History" size={13} tone="warn" />
            <Text class="text-[12px] font-medium text-ink">
              Viewing immutable Version {shortHash(current.version.id, 10)}
            </Text>
            <TextLink
              label="Back to head"
              onPress={() => viewingVersion.set(undefined)}
            />
          </View>
        </If>
        <If when={rootActivities().length > 0}>
          <View testID="delegation-summary" class="mx-4 mt-3 gap-1.5 rounded-lg border border-rule bg-surface px-3 py-2">
            <View class="flex-row items-center gap-2">
              <Text class="text-[10px] font-medium uppercase tracking-[0.08em] text-muted">In this work</Text>
              <View class="flex-1" />
              <Button variant="ghost" size="sm" testID="delegation-open-radar" onPress={() => { if (!railVisible()) toggleRadar(); }}>
                <Text class="text-[11px] text-muted">Live graph</Text>
              </Button>
            </View>
            <Each of={rootActivities()} key={activity => activity.id}>
              {activity => (
                <View
                  testID={"delegation-" + activity().id}
                  role="button"
                  accessibilityLabel={activity().title}
                  onPress={() => openActivityInSurface(activity().id)}
                  class="h-6 flex-row items-center gap-2 rounded px-1 hover:bg-card active:opacity-80"
                >
                  <View class={cn("h-1.5 w-1.5 shrink-0 rounded-full", activity().state === "running" ? "bg-verified" : activity().state === "waiting" ? "bg-warn" : activity().state === "failed" ? "bg-danger" : "bg-muted/50")} />
                  <Text class="min-w-0 flex-1 truncate text-[12px] text-ink">{activity().title}</Text>
                  <Text class="shrink-0 text-[10px] text-muted">{activity().state}</Text>
                </View>
              )}
            </Each>
          </View>
        </If>
        <View class="mt-2" testID="turn-list">
          <Each of={turns()} key={(turn) => turn.turn_id}>
            {(turn) => {
              const index = () =>
                turns().findIndex(
                  (candidate) => candidate.turn_id === turn().turn_id,
                );
              return (
                <TurnCard
                  turn={turn()}
                  number={turnNumberLabel(
                    turn(),
                    index(),
                    (turnPage() - 1) * TURN_PAGE_SIZE,
                  )}
                  selected={isTurnSelected(
                    selectionKey(
                      props.threadId,
                      selectionVersionId(),
                      turn().turn_id,
                    ),
                  )}
                  onToggleSelection={() => toggleTurn(turn())}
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
            <Text
              class="text-[11px] tabular-nums text-muted"
              testID="turn-page-info"
            >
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

  function renderShare() {
    const preview = sharePreview();
    const created = shareCreated();
    return (
      <ScrollArea class="h-[420px]" contentClass="gap-4 p-4" testID="thread-share">
        <View class="gap-1.5 rounded-md border border-rule bg-surface px-3 py-2.5">
          <View class="flex-row items-center gap-2">
            <Icon name="ShieldCheck" size={14} tone="muted" />
            <Text class="text-[13px] font-semibold text-ink">
              Version-scoped snapshot share
            </Text>
          </View>
          <Text class="text-[12px] leading-5 text-muted">
            Shares are capability grants on this exact immutable Version. Secrets and
            local paths are redacted before bytes leave this device. Hosted links are
            server-side decrypted by the share Worker; device capabilities are
            end-to-end encrypted to a registered recipient.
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
              disabled={
                shareBusy() ||
                !preview?.digest ||
                (shareMode() === "device" && !shareRecipient().trim())
              }
              onPress={() => shareConfirm.set(true)}
            >
              <Text class="text-[12px] font-medium">Create fixed snapshot share</Text>
            </Button>
          </View>
        </View>

        <If when={preview !== null}>
          <View
            class="gap-2 rounded-lg border border-rule bg-card p-3"
            testID="share-preview-panel"
          >
            <Text class="text-[13px] font-semibold text-ink">Disclosure preview</Text>
            <View class="flex-row flex-wrap items-center gap-2">
              <Badge variant="verified" label="Frozen snapshot" />
              <Badge
                variant="default"
                label={String(preview?.record_count ?? 0) + " record(s)"}
              />
              <Badge
                variant="default"
                label={String(preview?.attachment_count ?? 0) + " attachment(s)"}
              />
              <Badge
                variant="warning"
                label={String(preview?.redactions ?? 0) + " redaction(s)"}
              />
            </View>
            <Text class="font-mono text-[11px] text-muted">scope {preview?.scope}</Text>
            <Text class="font-mono text-[10px] text-muted">
              digest {preview?.digest}
            </Text>
            <Text class="text-[11px] text-muted">
              The confirmation digest locks the exact redacted payload. Any Version
              change requires a new preview.
            </Text>
          </View>
        </If>

        <If when={created !== null}>
          <View
            class="gap-2 rounded-lg border border-verified/30 bg-verified/10 p-3"
            testID="share-created-panel"
          >
            <View class="flex-row items-center gap-2">
              <Icon name="CheckCircle2" size={14} tone="verified" />
              <Text class="text-[13px] font-semibold text-ink">
                Snapshot share created
              </Text>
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

  const showFailed = computed(
    () => showError() !== undefined && showForThread() === undefined,
  );
  const loadingFirst = computed(
    () => showForThread() === undefined && showError() === undefined,
  );
  const currentThread = computed(() => thread());
  const versionsErrorMessage = computed(() =>
    versionsError() !== undefined
      ? shortError(versionsError(), "Could not load Version history")
      : "",
  );

  if (!props.threadId) {
    return (
      <EmptyState
        icon="FileStack"
        title="Select a Thread"
        description="Choose a Thread from the list."
      />
    );
  }

  return (
    <View
      class="relative flex-1 min-h-0 min-w-0 flex-col bg-background"
      testID="thread-detail"
    >
      <If when={showLoading()}>
        <View
          testID="thread-loading-bar"
          class="absolute left-0 right-0 top-0 z-30 h-[2px] bg-accent/60 animate-pulse"
        />
      </If>

      <View class="shrink-0 border-b border-rule">
        <View class="flex-row flex-wrap items-center gap-2 px-4 py-2.5">
          <IconButton
            icon="ArrowLeft"
            label="Back"
            testID="thread-back"
            class="h-7 w-7"
            iconSize={14}
            onPress={() => returnStack().length ? returnToFocus() : goBack({ name: "threads" })}
          />
          <View class="min-w-0 flex-1 flex-row items-center gap-2">
            <Text testID="thread-title" class="min-w-0 max-w-[360px] shrink truncate text-[14px] font-semibold text-ink">
              {currentThread()?.title ?? "Loading Thread…"}
            </Text>
            <Text class="min-w-0 max-w-[200px] shrink truncate text-[11px] text-muted">
              {currentThread()?.project?.trim() || currentThread()?.workspace_key?.trim() || ""}
            </Text>
            <If when={archived() || deleted()}>
              <Badge variant={deleted() ? "danger" : "warning"} label={deleted() ? "Deleted" : "Archived"} />
            </If>
            <If when={activeRun()?.status === "running"}>
              <View class="flex-row items-center gap-1 rounded-full bg-verified/10 px-1.5 py-0.5">
                <View class="h-1.5 w-1.5 rounded-full bg-verified" />
                <Text class="text-[10px] text-muted">working</Text>
              </View>
            </If>
          </View>
          <Text testID="room-mode-badge" class="shrink-0 font-mono text-[10px] text-muted">{roomModeLabel()}</Text>
          <If when={returnStack().length > 0}><ReturnButton /></If>
          <Button variant="ghost" size="sm" testID="room-focus-toggle" onPress={toggleFocus}>
            <Icon name={focusMode() ? "PanelLeftOpen" : "Focus"} size={12} tone="ink" />
            <Text class="text-[12px] font-medium">{focusMode() ? "Exit Focus" : "Focus"}</Text>
          </Button>
          <Button variant="ghost" size="sm" testID="room-rail-toggle" onPress={toggleRailPanel}>
            <Icon name="Activity" size={12} tone="ink" />
            <Text class="text-[12px] font-medium">{showRail() ? "Hide graph" : "Live graph"}</Text>
          </Button>
          <Button variant="outline" size="sm" testID="room-more" onPress={() => moreModal.set(true)}>
            <Text class="text-[12px] font-medium">More</Text>
          </Button>
        </View>
        <If when={workSurface() !== "conversation"}>
          <View testID="surface-focus" class="flex-row flex-wrap items-center gap-2 px-4 pb-2">
            <Button variant="ghost" size="sm" testID="surface-back" onPress={() => showSurface("conversation")}>
              <Icon name="ArrowLeft" size={11} tone="ink" />
              <Text class="text-[12px] font-medium">Conversation</Text>
            </Button>
            <Icon
              name={
                workSurface() === "terminal"
                  ? "Terminal"
                  : workSurface() === "changes"
                    ? "GitCompare"
                    : workSurface() === "graph"
                      ? "Layers3"
                      : "Activity"
              }
              size={12}
              tone="muted"
            />
            <Text testID="surface-focus-title" class="min-w-0 max-w-[360px] shrink truncate text-[12px] font-semibold text-ink">
              {focusedSurfaceTitle()}
            </Text>
            <Text class="min-w-0 truncate text-[11px] text-muted">{focusedSurfaceKind()}</Text>
            <View class="flex-1" />
            <Text class="text-[10px] text-muted">Esc returns to Conversation</Text>
          </View>
        </If>
      </View>

      <View class="flex-1 min-h-0 min-w-0 flex-row">
        <If when={!showRail() || windowSize().width >= 820}>
        <View class="flex-1 min-h-0 min-w-0 flex-col">
          <If when={showFailed()}>
            <ErrorState message={shortError(showError(), "Could not load Thread")} onRetry={() => requestThreadRefresh()} />
          </If>
          <If when={loadingFirst()}>
            <View class="flex-1 gap-2 p-4">
              <Skeleton class="h-6 w-1/3" />
              <Skeleton class="h-24 w-full" />
              <Skeleton class="h-24 w-full" />
            </View>
          </If>
          <If when={showForThread() !== undefined && !showFailed()}>
            <If when={workSurface() === "conversation"}>{renderTimeline()}</If>
            <If when={workSurface() === "activity"}>
              <ActivityDetail
                threadId={props.threadId}
                activityId={surfaceActivityId()}
                versions={versions()}
                headVersion={headVersion()}
                onViewVersion={viewVersion}
              />
            </If>
            <If when={workSurface() === "graph"}>
              <ActivityGraphSurface threadId={props.threadId} />
            </If>
            <If when={workSurface() === "terminal"}>
              <TerminalSurface
                threadId={props.threadId}
                activityId={surfaceTerminalId()}
              />
            </If>
            <If when={workSurface() === "changes"}>
              <ChangesSurface threadId={props.threadId} runs={showForThread()?.runs ?? []} />
            </If>
          </If>
          <If when={workSurface() === "conversation" && threadJobs().length > 0}>
            <View testID="stream-panel" class="max-h-[210px] shrink-0 gap-1 overflow-hidden border-t border-rule/60 bg-background px-5 py-2">
              <ScrollArea class="max-h-[190px]" contentClass="gap-1">
                <Each of={threadJobs()} key={(job) => job.jobId}>
                  {(job) => <StreamJobCard job={job()} primary={job().jobId === primaryJobId()} />}
                </Each>
              </ScrollArea>
            </View>
          </If>
          <If when={workSurface() === "conversation"}>
            <RoomComposer
              threadId={props.threadId}
              viewingVersion={viewingVersion()}
              versionId={selectionVersionId()}
              headVersion={headVersion()}
              versionTurnIds={showForThread()?.version.turns ?? []}
              activeRun={activeRun()}
              canResume={canResume()}
              focusRequest={composerFocusRequest()}
              workspacePath={showForThread()?.workspace_path ?? ""}
            />
          </If>
        </View>
        </If>
        <If when={showRail()}>
          <RoomRail
            runs={showForThread()?.runs ?? []}
            threadId={props.threadId}
            versions={versions()}
            versionsLoading={versionsLoading()}
            versionsError={versionsErrorMessage()}
            headVersion={headVersion()}
            viewingVersion={viewingVersion()}
            actionBusy={actionBusy()}
            onRetryVersions={() => requestThreadRefresh()}
            onViewVersion={viewVersion}
            onRestoreVersion={(version) => restoreTarget.set(version)}
            onForkVersion={(version) => { void forkVersion(version); }}
          />
        </If>
      </View>

      <Modal
        open={moreModal()}
        title="Thread actions"
        description="Advanced work actions stay out of the default path."
        onOpenChange={(open) => { if (!open) moreModal.set(false); }}
        footer={
          <Button variant="outline" onPress={() => moreModal.set(false)}>
            <Text class="text-[13px] font-medium">Close</Text>
          </Button>
        }
      >
        <ScrollArea class="max-h-[420px]" contentClass="gap-2 p-3" testID="room-more-menu">
          <View class="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
            <Button variant="outline" testID="thread-continue" onPress={() => { moreModal.set(false); requestComposerFocus(); }}>
              <Icon name="Play" size={12} tone="ink" /><Text class="text-[12px] font-medium">Continue</Text>
            </Button>
            <Button variant="outline" testID="thread-pin" disabled={actionBusy() !== null || currentThread() === undefined} onPress={() => { moreModal.set(false); const next = !currentThread()?.pinned; void runAction("pin", { op: "thread_update", thread: props.threadId, pinned: next }, next ? "Thread pinned" : "Thread unpinned"); }}>
              <Icon name="Pin" size={12} tone="ink" /><Text class="text-[12px] font-medium">{currentThread()?.pinned ? "Unpin" : "Pin"}</Text>
            </Button>
            <Button variant="outline" testID="thread-share-open" onPress={() => { moreModal.set(false); sharePreview.set(null); shareCreated.set(null); shareModal.set(true); }}>
              <Icon name="Share2" size={12} tone="ink" /><Text class="text-[12px] font-medium">Share</Text>
            </Button>
            <Button variant="outline" testID="thread-fork" disabled={actionBusy() !== null || currentThread() === undefined} onPress={() => { moreModal.set(false); forkTitle.set(""); forkModal.set(true); }}>
              <Icon name="GitFork" size={12} tone="ink" /><Text class="text-[12px] font-medium">Fork</Text>
            </Button>
            <Button variant="outline" testID="thread-merge" disabled={actionBusy() !== null || currentThread() === undefined} onPress={() => { moreModal.set(false); mergeSource.set(""); mergeTurns.set(""); mergeModal.set(true); }}>
              <Icon name="GitMerge" size={12} tone="ink" /><Text class="text-[12px] font-medium">Merge</Text>
            </Button>
            <Button variant="outline" testID="thread-compose" onPress={() => { moreModal.set(false); composeSources.set(props.threadId); composeTitle.set(""); composeModal.set(true); }}>
              <Icon name="Layers" size={12} tone="ink" /><Text class="text-[12px] font-medium">Compose</Text>
            </Button>
            <Button variant="outline" testID="thread-split" onPress={() => { moreModal.set(false); splitTurns.set(""); splitTitle.set(""); splitModal.set(true); }}>
              <Icon name="Scissors" size={12} tone="ink" /><Text class="text-[12px] font-medium">Split</Text>
            </Button>
            <Button variant="outline" testID="thread-archive" disabled={actionBusy() !== null} onPress={() => { moreModal.set(false); archiveModal.set(true); }}>
              <Icon name="Bookmark" size={12} tone="ink" /><Text class="text-[12px] font-medium">{archived() ? "Unarchive" : "Archive"}</Text>
            </Button>
            <Button variant="outline" testID="thread-delete" disabled={actionBusy() !== null} onPress={() => { moreModal.set(false); deleteModal.set(true); }}>
              <Icon name="Trash2" size={12} tone="ink" /><Text class="text-[12px] font-medium">{deleted() ? "Undelete" : "Delete"}</Text>
            </Button>
            <Button variant="outline" testID="thread-versions-open" onPress={() => { moreModal.set(false); historyOpen.set(true); }}>
              <Icon name="History" size={12} tone="ink" /><Text class="text-[12px] font-medium">Version history</Text>
            </Button>
          </View>
        </ScrollArea>
      </Modal>

      <Modal
        open={historyOpen()}
        title="Version history"
        description="Immutable snapshots. Restoring or forking creates a new Version."
        onOpenChange={historyOpen.set}
        footer={
          <Button variant="outline" testID="versions-close" onPress={() => historyOpen.set(false)}>
            <Text class="text-[13px] font-medium">Close</Text>
          </Button>
        }
      >
        <View testID="thread-versions-modal" class="h-[460px]">
          <ScrollArea testID="thread-versions" class="h-[460px]" contentClass="gap-0">
            <RoomVersionGraph
              versions={versions()}
              loading={versionsLoading()}
              errorMessage={versionsErrorMessage()}
              headVersion={headVersion()}
              viewingVersion={viewingVersion()}
              actionBusy={actionBusy()}
              onRetry={() => requestThreadRefresh()}
              onView={viewVersion}
              onRestore={(version) => restoreTarget.set(version)}
              onFork={(version) => { void forkVersion(version); }}
            />
          </ScrollArea>
        </View>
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
        description="A branch is a new Thread at the current Version. No body bytes are copied and the fork inherits no Runs."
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
            placeholder={
              currentThread()?.title
                ? `${currentThread()?.title} (fork)`
                : "Fork title"
            }
            value={forkTitle()}
            onChange={forkTitle.set}
          />
        </View>
      </Modal>

      <Modal
        open={mergeModal()}
        title="Merge / cherry-pick Turns"
        description="Create a new Version with parents = current head + source Version(s)."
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
            <Text class="text-[12px] font-medium text-ink">
              Source Thread id or ref
            </Text>
            <TextInput
              testID="merge-source"
              accessibilityLabel="Merge source"
              placeholder="thread id, thread/<id>@<version>, or version:<id>"
              value={mergeSource()}
              onChange={mergeSource.set}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">
              Selected Turn ids (optional, all when empty)
            </Text>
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
        description="Create a new Thread with a multi-parent initial Version from selected Turns or Versions. Composed Threads have no inherited Runs."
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
            <Text class="text-[12px] font-medium text-ink">
              Source Threads or version refs (one per line)
            </Text>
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
            <Text class="text-[12px] font-medium text-ink">
              Turn ids for the new Thread
            </Text>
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
        description="Restore creates a new Version with the restored ordered Turns. History is never rewritten."
        confirmLabel="Restore Version"
        pending={actionBusy() === "restore"}
        onConfirm={() => {
          const target = restoreTarget();
          if (target) void restoreVersion(target);
        }}
      >
        <View class="rounded-md border border-rule bg-surface px-3 py-2">
          <Text class="font-mono text-[11px] text-ink">
            {shortHash(restoreTarget()?.id, 16)} ·{" "}
            {restoreTarget()?.turns.length ?? 0} Turn(s)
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
            {sharePreview()?.record_count ?? 0} record(s) ·{" "}
            {sharePreview()?.attachment_count ?? 0} attachment(s) ·{" "}
            {sharePreview()?.redactions ?? 0} redaction(s)
          </Text>
        </View>
      </ConfirmDialog>
    </View>
  );
}
