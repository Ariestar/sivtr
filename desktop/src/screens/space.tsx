import type { InputRef } from "nsh";
import {
  computed,
  effect,
  linkedSignal,
  resource,
  signal,
  Storage,
  Text,
  View,
  windowSize,
} from "nsh";
import { Popover, ResizablePanel, ResizablePanelGroup } from "nsh/base";
import {
  cloudStatus,
  effectiveBackendLabel,
  effectiveThreadSyncLabel,
  newThreadRequested,
  refreshSpaces,
  requestThreadRefresh,
  spaces,
  spacesError,
  spacesLoaded,
  syncBusy,
  syncError,
  syncNow,
  syncResult,
  syncSummary,
  threadPoolTotal,
  threadRefreshVersion,
  threadSearchFocusRequest,
  threadStreams,
  workspaceFacets,
  workspaceSelection,
} from "../app/thread-state";
import { navigate, route, type SpaceView } from "../app/router";
import { SidebarToggle } from "../app/toolbar";
import { errorTextOr } from "../console/common";
import { THREAD_PAGE_SIZE, shortHash } from "../console/thread-model";
import {
  listThreads,
  threadCall,
  type Space,
  type ThreadSummary,
  type WorkspaceFacet,
} from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button, IconButton } from "../ui/button";
import { CheckRow, DetailRow, SectionTitle, tooltipBubble } from "../console/controls";
import { ConfirmDialog, Modal } from "../ui/dialog";
import { EmptyState, ErrorState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";
import { Select } from "../ui/select";
import { Segmented } from "../ui/tabs";
import { toast } from "../ui/toast";
import { ThreadDetailScreen } from "./thread-detail";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

function ThreadRow(props: {
  thread: ThreadSummary;
  spacePolicy: Space["policy"];
  selected: boolean;
  showWorkspace?: boolean;
  live?: boolean;
  pinned?: boolean;
  streaming?: boolean;
  onPress: () => void;
}) {
  const thread = () => props.thread;
  return (
    <View
      testID={`thread-row-${thread().id}`}
      role="button"
      accessibilityLabel={thread().title}
      accessibilityState={{ selected: props.selected }}
      onPress={props.onPress}
      class={cn(
        "gap-1 border-b border-rule px-3 py-2.5 active:opacity-85",
        props.selected ? "bg-selection" : "hover:bg-surface",
      )}
    >
      <View class="flex-row items-center gap-2">
        <If when={props.live}>
          <View
            testID={
              props.streaming
                ? `thread-streaming-indicator-${thread().id}`
                : `thread-live-indicator-${thread().id}`
            }
            accessibilityLabel={props.streaming ? "Working on this device" : "Active on this device"}
            class="h-4 w-4 shrink-0 flex-row items-center justify-center"
          >
            <Icon
              name={props.streaming ? "LoaderCircle" : props.pinned ? "Pin" : "Bot"}
              size={12}
              tone="muted"
              class={props.streaming ? "animate-spin" : undefined}
            />
          </View>
        </If>
        <Text
          class={cn(
            "min-w-0 flex-1 shrink truncate text-[13px]",
            props.selected ? "font-semibold text-ink" : "font-medium text-ink",
          )}
        >
          {thread().title || "Untitled Thread"}
        </Text>
        <If when={thread().archived}>
          <Badge variant="warning" label="archived" />
        </If>
        <If when={thread().deleted}>
          <Badge variant="danger" label="deleted" />
        </If>
      </View>
      <View class="flex-row flex-wrap items-center gap-2">
        <Text class="font-mono text-[10px] text-muted">{shortHash(thread().head_version, 8)}</Text>
        <Text class="text-[10px] text-muted">{thread().turn_count ?? 0} Turn(s)</Text>
        <Text class="text-[10px] text-muted">
          {effectiveThreadSyncLabel(thread().sync_state, thread().policy, props.spacePolicy)}
        </Text>
        <If when={props.showWorkspace !== false && Boolean(thread().project)}>
          <Text class="min-w-0 shrink truncate text-[10px] text-muted">{thread().project}</Text>
        </If>
        <If when={thread().labels.length > 0}>
          <Text class="min-w-0 shrink truncate text-[10px] text-muted">
            {thread().labels.join(" · ")}
          </Text>
        </If>
      </View>
    </View>
  );
}

const THREAD_LIST_COLLAPSE_KEY = ["sivtr", "desktop", "thread-list-collapse"].join(".");

function ThreadsWorkspace(props: { spaceId: string }) {
  let searchInput: InputRef | undefined;
  let handledFocus = 0;
  const draftQuery = signal("");
  const query = signal("");
  const collapsedThreads = signal(false);
  const collapsedWorkspaces = signal<string[]>([]);
  let collapseWrite = Promise.resolve();
  void (async () => {
    try {
      const raw = await Storage.getItem(THREAD_LIST_COLLAPSE_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw) as { threads?: unknown; workspaces?: unknown };
      if (typeof parsed.threads === "boolean") collapsedThreads.set(parsed.threads);
      if (Array.isArray(parsed.workspaces)) {
        collapsedWorkspaces.set(
          parsed.workspaces.filter((item): item is string => typeof item === "string"),
        );
      }
    } catch (error) {
      console.warn("Could not restore Thread list collapse state", error);
    }
  })();
  function persistCollapse() {
    const payload = JSON.stringify({
      threads: collapsedThreads(),
      workspaces: collapsedWorkspaces(),
    });
    collapseWrite = collapseWrite.then(async () => {
      try {
        await Storage.setItem(THREAD_LIST_COLLAPSE_KEY, payload);
      } catch (error) {
        console.warn("Could not save Thread list collapse state", error);
      }
    });
  }
  function toggleThreadsCollapsed() {
    collapsedThreads.set(!collapsedThreads());
    persistCollapse();
  }
  function toggleWorkspaceCollapsed(key: string) {
    const current = collapsedWorkspaces();
    const next = current.includes(key)
      ? current.filter((item) => item !== key)
      : [...current, key];
    collapsedWorkspaces.set(next);
    persistCollapse();
  }
  const searchActive = computed(() => query().trim().length > 0);
  const threadsExpanded = computed(() => searchActive() || !collapsedThreads());
  const collapsedWorkspaceSet = computed(() => new Set(collapsedWorkspaces()));
  function workspaceExpanded(key: string): boolean {
    return searchActive() || !collapsedWorkspaceSet().has(key);
  }
  const workspaceMenuOpen = linkedSignal<boolean>(() => {
    void props.spaceId;
    return false;
  });
  const listWidth = signal(330);
  const newModal = signal(false);
  const newTitle = signal("");
  const newText = signal("");
  const newBusy = signal(false);
  let handledNewRequest = 0;

  const liveResource = resource(
    () => `${props.spaceId}:${threadRefreshVersion()}`,
    async () =>
      listThreads({ active: true, offset: 0, limit: 100 }),
  );
  const liveThreads = computed(() => {
    const list = liveResource()?.threads ?? [];
    const streams = threadStreams();
    const streaming = (id: string) =>
      streams[id]?.status === "running" && Boolean(streams[id]);
    return [...list].sort(
      (left, right) => Number(streaming(right.id)) - Number(streaming(left.id)),
    );
  });

  const workspaceKey = computed(() =>
    workspaceSelection() === null
      ? "*"
      : [...(workspaceSelection() ?? [])].sort().join("\u001f"),
  );
  const filterKey = computed(
    () => `${props.spaceId}:${workspaceKey()}:${query()}:${threadRefreshVersion()}`,
  );
  const pageIndex = linkedSignal<number>(() => {
    void filterKey();
    return 1;
  });
  const listKey = computed(() => `${filterKey()}:${pageIndex()}`);
  const pageResource = resource(listKey, async () =>
    listThreads({
      query: query().trim() || undefined,
      workspaces:
        workspaceSelection() === null ? undefined : (workspaceSelection() ?? []),
      active: false,
      offset: (pageIndex() - 1) * THREAD_PAGE_SIZE,
      limit: THREAD_PAGE_SIZE,
    }),
  );
  const threads = computed(() => pageResource()?.threads ?? []);
  const total = computed(() => pageResource()?.total ?? 0);
  const totalPages = computed(() => Math.max(1, Math.ceil(total() / THREAD_PAGE_SIZE)));
  const pageStart = computed(() =>
    threads().length === 0 ? 0 : (pageIndex() - 1) * THREAD_PAGE_SIZE + 1,
  );
  const pageEnd = computed(() => (pageIndex() - 1) * THREAD_PAGE_SIZE + threads().length);
  const spacePolicy = computed<Space["policy"]>(
    () => spaces().find((space) => space.id === props.spaceId)?.policy ?? "local-only",
  );
  const workspaceFacets = computed<WorkspaceFacet[]>(
    () => pageResource()?.workspaces ?? [],
  );
  const allWorkspaceKeys = computed(() => workspaceFacets().map((facet) => facet.key));
  const selectedWorkspaceKeys = computed<string[]>(() =>
    workspaceSelection() === null ? allWorkspaceKeys() : (workspaceSelection() ?? []),
  );
  const workspaceFilterLabel = computed(() => {
    const facets = workspaceFacets();
    const selection = workspaceSelection();
    if (selection === null) return facets.length > 0 ? "All workspaces" : "Workspaces";
    if (selection.length === 0) return "No workspaces";
    if (selection.length === 1) {
      const key = selection[0] ?? "";
      const facet = facets.find((item) => item.key === key);
      return facet?.label ?? (key || "No workspace");
    }
    return `${selection.length} workspaces`;
  });
  const workspaceGroups = computed(() => {
    const facets = new Map(workspaceFacets().map((facet) => [facet.key, facet]));
    const groups = new Map<
      string,
      { key: string; label: string; total: number; threads: ThreadSummary[] }
    >();
    for (const thread of threads()) {
      const key = thread.workspace_key ?? "";
      const facet = facets.get(key);
      const label =
        facet?.label ?? (thread.project?.trim() || key.trim() || "No workspace");
      let group = groups.get(key);
      if (!group) {
        group = { key, label, total: facet?.count ?? 0, threads: [] };
        groups.set(key, group);
      }
      group.threads.push(thread);
    }
    for (const group of groups.values()) {
      if (group.total === 0) group.total = group.threads.length;
    }
    return [...groups.values()].sort((left, right) => left.label.localeCompare(right.label));
  });

  function toggleWorkspace(key: string) {
    const all = allWorkspaceKeys();
    const current =
      workspaceSelection() === null ? [...all] : [...(workspaceSelection() ?? [])];
    const index = current.indexOf(key);
    if (index >= 0) current.splice(index, 1);
    else current.push(key);
    const allSelected = all.length > 0 && all.every((item) => current.includes(item));
    workspaceSelection.set(allSelected ? null : current);
  }

  function setAllWorkspaces(checked: boolean) {
    workspaceSelection.set(checked ? null : []);
  }
  const selectedId = computed(() => {
    const current = route();
    if (current.name === "space" && current.threadId) return current.threadId;
    return liveThreads()[0]?.id ?? threads()[0]?.id;
  });
  const selectedListThread = computed<ThreadSummary | undefined>(() => {
    const id = selectedId();
    if (!id) return undefined;
    return threads().find((thread) => thread.id === id);
  });
  function selectedThreadInGroup(key: string): ThreadSummary | undefined {
    if (workspaceExpanded(key)) return undefined;
    const selected = selectedListThread();
    return selected && (selected.workspace_key ?? "") === key ? selected : undefined;
  }
  const routeThreadId = computed(() => {
    const current = route();
    return current.name === "space" ? current.threadId : undefined;
  });

  effect(() => {
    const request = threadSearchFocusRequest();
    if (request === 0 || request === handledFocus) return;
    handledFocus = request;
    queueMicrotask(() => searchInput?.focus());
  });

  effect(() => {
    const request = newThreadRequested();
    if (request === 0 || request === handledNewRequest) return;
    handledNewRequest = request;
    newTitle.set("");
    newText.set("");
    newModal.set(true);
  });

  function submitSearch() {
    query.set(draftQuery());
  }

  function goToPage(next: number) {
    const target = Math.min(Math.max(1, next), totalPages());
    if (target === pageIndex()) return;
    pageIndex.set(target);
    const current = route();
    if (current.name === "space" && current.threadId) {
      navigate({ name: "space", spaceId: props.spaceId, view: "threads" });
    }
  }

  async function createThread() {
    const title = newTitle().trim();
    const text = newText().trim();
    if (!title && !text) {
      toast.info("Enter a title or initial prompt");
      return;
    }
    if (newBusy()) return;
    newBusy.set(true);
    try {
      const result = await threadCall<{ thread: ThreadSummary }>({
        op: "thread_create",
        title: title || undefined,
        text: text || undefined,
      });
      const created = result.thread;
      newModal.set(false);
      newTitle.set("");
      newText.set("");
      toast.success("Thread created with initial Version");
      requestThreadRefresh();
      await refreshSpaces();
      if (created?.id) {
        navigate({
          name: "space",
          spaceId: props.spaceId,
          view: "threads",
          threadId: created.id,
          tab: "workline",
        });
      }
    } catch (error) {
      toast.error(shortError(error, "Could not create Thread"));
    } finally {
      newBusy.set(false);
    }
  }

  function renderLiveThreadRow(thread: ThreadSummary) {
    return (
      <ThreadRow
        thread={thread}
        spacePolicy={spacePolicy()}
        selected={selectedId() === thread.id}
        showWorkspace
        live
        pinned={Boolean(thread.pinned)}
        streaming={
          (threadStreams()[thread.id]?.status === "running") ||
          thread.active_run?.status === "running"
        }
        onPress={() =>
          navigate({
            name: "space",
            spaceId: props.spaceId,
            view: "threads",
            threadId: thread.id,
            tab: "workline",
          })
        }
      />
    );
  }

  function renderThreadRow(thread: ThreadSummary, showWorkspace: boolean) {
    return (
      <ThreadRow
        thread={thread}
        spacePolicy={spacePolicy()}
        selected={selectedId() === thread.id}
        showWorkspace={showWorkspace}
        onPress={() =>
          navigate({
            name: "space",
            spaceId: props.spaceId,
            view: "threads",
            threadId: thread.id,
            tab: "workline",
          })
        }
      />
    );
  }

  function renderListPane() {
    const loading = pageResource() === undefined && pageResource.error() === undefined;
    return (
      <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="thread-list-pane">
        <View class="shrink-0 gap-2 border-b border-rule px-3 py-2.5">
          <View class="flex-row items-center justify-between gap-2">
            <View class="min-w-0 flex-row items-baseline gap-2">
              <Text class="text-[13px] font-semibold text-ink">Threads</Text>
              <Text class="text-[11px] tabular-nums text-muted" testID="thread-list-total">
                {total()}
              </Text>
            </View>
            <Button
              variant="primary"
              size="sm"
              testID="new-thread"
              onPress={() => {
                newTitle.set("");
                newText.set("");
                newModal.set(true);
              }}
            >
              <Icon name="Plus" size={12} tone="accent-ink" />
              <Text class="text-[12px] font-medium">New Thread</Text>
            </Button>
          </View>
          <View class="relative">
            <TextInput
              ref={(node) => {
                searchInput = node;
              }}
              value={draftQuery()}
              onChange={draftQuery.set}
              onSubmit={() => submitSearch()}
              placeholder="Search Threads"
              accessibilityLabel="Search Threads"
              testID="thread-search"
              class="pl-8 pr-8"
            />
            <View class="pointer-events-none absolute left-2.5 top-0 h-8 flex-row items-center">
              <Icon name="Search" size={14} tone="muted" />
            </View>
            <If when={draftQuery().length > 0 || query().length > 0}>
              <View class="absolute right-1 top-0 h-8 flex-row items-center">
                <IconButton
                  icon="X"
                  label="Clear search"
                  testID="thread-search-clear"
                  variant="ghost"
                  class="h-7 w-7"
                  onPress={() => {
                    draftQuery.set("");
                    query.set("");
                  }}
                />
              </View>
            </If>
          </View>
          <Popover
            open={workspaceMenuOpen()}
            onOpenChange={(event) => workspaceMenuOpen.set(event.open)}
            placement="bottom"
            align="start"
            offset={4}
            popupClass="w-72 rounded-md border border-rule bg-popover p-2 shadow-overlay"
            trigger={
              <View
                testID="workspace-filter"
                role="button"
                accessibilityLabel="Workspace filter"
                class="h-8 min-w-0 flex-row items-center justify-between gap-2 rounded-md border border-rule bg-card px-2.5 hover:bg-surface active:opacity-90"
              >
                <View class="min-w-0 flex-row items-center gap-1.5">
                  <Icon name="FolderGit2" size={12} tone="muted" />
                  <Text class="min-w-0 shrink truncate text-[12px] font-medium text-ink">
                    {workspaceFilterLabel()}
                  </Text>
                </View>
                <Icon name="ChevronDown" size={12} tone="muted" />
              </View>
            }
          >
            <View class="gap-1">
              <View class="rounded-sm px-1 py-1 hover:bg-surface">
                <CheckRow
                  checked={workspaceSelection() === null}
                  onChange={setAllWorkspaces}
                  label="All workspaces"
                  text={`All workspaces (${workspaceFacets().length})`}
                  testID="workspace-all"
                />
              </View>
              <ScrollArea class="max-h-64" contentClass="gap-0.5">
                <Each of={workspaceFacets()} key={(facet) => facet.key || "__none__"}>
                  {(facet) => (
                    <View class="rounded-sm px-1 py-1 hover:bg-surface">
                      <CheckRow
                        checked={selectedWorkspaceKeys().includes(facet().key)}
                        onChange={() => toggleWorkspace(facet().key)}
                        label={facet().label}
                        text={`${facet().label} · ${facet().count}`}
                        testID={`workspace-option-${facet().key || "none"}`}
                      />
                    </View>
                  )}
                </Each>
              </ScrollArea>
            </View>
          </Popover>
        </View>

        <If when={loading}>
          <View class="gap-2 p-3">
            <Skeleton class="h-12 w-full" />
            <Skeleton class="h-12 w-full" />
            <Skeleton class="h-12 w-full" />
          </View>
        </If>
        <If when={pageResource.error() !== undefined && pageResource() === undefined}>
          <ErrorState
            message={shortError(pageResource.error(), "Could not load Threads")}
            onRetry={() => requestThreadRefresh()}
          />
        </If>
        <If when={pageResource() !== undefined}>
          <ScrollArea class="min-h-0 flex-1" contentClass="gap-0" testID="thread-list-scroll">
            <View role="listbox" accessibilityLabel="Threads" testID="thread-list">
              <View
                testID="main-section-header"
                class="sticky top-0 z-20 w-full flex-row items-center gap-2 border-b border-rule bg-background px-3 py-1.5"
                tooltip={tooltipBubble(
                  "Main shows pinned Threads and Threads with a running agent Run. Thread data syncs across devices; Runs stay node-local.",
                  "bottom",
                )}
              >
                <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
                  Main
                </Text>
                <Text class="text-[10px] tabular-nums text-muted">{liveThreads().length}</Text>
              </View>
              <If
                when={liveThreads().length > 0}
                else={
                  <View class="border-b border-rule px-3 py-2.5" testID="no-live-thread">
                    <Text class="text-[11px] text-muted">
                      No active Thread — pin one or start an agent Run
                    </Text>
                  </View>
                }
              >
                <Each of={liveThreads()} key={(thread) => thread.id}>
                  {(thread) => renderLiveThreadRow(thread())}
                </Each>
              </If>
              <View
                testID="threads-section-header"
                class="sticky top-0 z-20 w-full flex-row items-center justify-between gap-2 border-b border-rule bg-background px-3 py-1.5"
              >
                <View
                  testID="threads-section-toggle"
                  role="button"
                  accessibilityLabel={
                    threadsExpanded() ? "Collapse Threads" : "Expand Threads"
                  }
                  accessibilityState={{ expanded: threadsExpanded() }}
                  onPress={toggleThreadsCollapsed}
                  class="min-w-0 flex-1 flex-row items-center gap-1.5 active:opacity-80"
                >
                  <Icon
                    name={threadsExpanded() ? "ChevronDown" : "ChevronRight"}
                    size={11}
                    tone="muted"
                  />
                  <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
                    Threads
                  </Text>
                  <Text class="text-[10px] tabular-nums text-muted">{total()}</Text>
                </View>
              </View>
              <If
                when={threadsExpanded()}
                else={
                  <If when={selectedListThread()}>
                    {(thread) => renderThreadRow(thread(), false)}
                  </If>
                }
              >
                <Each of={workspaceGroups()} key={(group) => group.key || "__none__"}>
                  {(group) => (
                    <View testID={`workspace-group-${group().key || "none"}`}>
                      <View
                        testID={`workspace-toggle-${group().key || "none"}`}
                        role="button"
                        accessibilityLabel={
                          workspaceExpanded(group().key)
                            ? `Collapse ${group().label}`
                            : `Expand ${group().label}`
                        }
                        accessibilityState={{ expanded: workspaceExpanded(group().key) }}
                        onPress={() => toggleWorkspaceCollapsed(group().key)}
                        class="h-8 w-full flex-row items-center gap-1.5 border-b border-rule/50 bg-surface/30 px-3 hover:bg-surface active:opacity-80"
                      >
                        <Icon
                          name={workspaceExpanded(group().key) ? "ChevronDown" : "ChevronRight"}
                          size={11}
                          tone="muted"
                        />
                        <Icon name="FolderGit2" size={11} tone="muted" />
                        <Text class="min-w-0 flex-1 shrink truncate text-[11px] font-medium text-muted">
                          {group().label}
                        </Text>
                        <Text class="text-[10px] tabular-nums text-muted">
                          {group().total}
                        </Text>
                      </View>
                      <If when={workspaceExpanded(group().key)}>
                        <Each of={group().threads} key={(thread) => thread.id}>
                          {(thread) => renderThreadRow(thread(), false)}
                        </Each>
                      </If>
                      <If when={!workspaceExpanded(group().key)}>
                        <If when={selectedThreadInGroup(group().key)}>
                          {(thread) => renderThreadRow(thread(), false)}
                        </If>
                      </If>
                    </View>
                  )}
                </Each>
              </If>
            </View>
            <If when={workspaceGroups().length === 0}>
              <EmptyState
                icon="FileStack"
                title={
                  query().trim()
                    ? "No Threads match"
                    : workspaceSelection() !== null && workspaceSelection()?.length === 0
                      ? "No workspaces selected"
                      : workspaceSelection() !== null
                        ? "No Threads in selected workspaces"
                        : "No Threads yet"
                }
                description={
                  query().trim()
                    ? "Try a different search or clear the filter."
                    : workspaceSelection() !== null && workspaceSelection()?.length === 0
                      ? "Pick at least one workspace from the filter."
                      : workspaceSelection() !== null
                        ? "Choose another workspace subset or reset to All workspaces."
                        : "Create a Thread from a prompt or compose selected Turns across Threads."
                }
              />
            </If>
            <View class="flex-row items-center justify-between gap-3 border-t border-rule px-3 py-2.5">
              <Text class="text-[11px] tabular-nums text-muted" testID="thread-list-count">
                Showing {pageStart()}–{pageEnd()} of {total()} Thread(s)
              </Text>
              <View class="flex-row items-center gap-1.5">
                <IconButton
                  icon="ChevronLeft"
                  label="Previous Threads page"
                  testID="thread-page-prev"
                  class="h-7 w-7"
                  disabled={pageIndex() <= 1}
                  onPress={() => goToPage(pageIndex() - 1)}
                />
                <Text
                  class="text-[11px] tabular-nums text-muted"
                  testID="thread-page-info"
                >
                  Page {pageIndex()} of {totalPages()}
                </Text>
                <IconButton
                  icon="ChevronRight"
                  label="Next Threads page"
                  testID="thread-page-next"
                  class="h-7 w-7"
                  disabled={pageIndex() >= totalPages()}
                  onPress={() => goToPage(pageIndex() + 1)}
                />
              </View>
            </View>
          </ScrollArea>
        </If>
      </View>
    );
  }

  const wide = () => windowSize().width >= 1100;
  const showDetailOnly = () => !wide() && Boolean(routeThreadId());

  return (
    <View class="flex-1 min-h-0 min-w-0 flex-col" testID="threads-workspace">
      <If when={showDetailOnly()}>
        <View class="h-10 shrink-0 flex-row items-center gap-2 border-b border-rule px-3">
          <Button
            variant="ghost"
            size="sm"
            testID="thread-back"
            onPress={() => navigate({ name: "space", spaceId: props.spaceId, view: "threads" })}
          >
            <Icon name="ArrowLeft" size={13} tone="muted" />
            <Text class="text-[12px] font-medium">Threads</Text>
          </Button>
        </View>
      </If>
      <If when={wide()} else={<View class="flex-1 min-h-0 min-w-0">{showDetailOnly() ? (routeThreadId() ? <ThreadDetailScreen threadId={routeThreadId() ?? ""} spaceId={props.spaceId} /> : null) : renderListPane()}</View>}>
        <ResizablePanelGroup
          axis="horizontal"
          class="flex-1 min-h-0 min-w-0"
          handleClass="bg-rule"
          handleThumbClass="h-5 w-[3px] rounded-full bg-muted opacity-0 group-hover:opacity-40 transition"
          handleAccessibilityLabel="Resize Thread list"
        >
          <ResizablePanel
            size={listWidth()}
            minSize={260}
            maxSize={460}
            onResize={({ size }) => listWidth.set(size)}
          >
            {renderListPane()}
          </ResizablePanel>
          <ResizablePanel minSize={420}>
            <View class="flex-1 min-h-0 min-w-0 bg-background">
              <If
                when={selectedId() !== undefined}
                else={
                  <EmptyState
                    icon="FileStack"
                    title="Select a Thread"
                    description="Pick a Thread on the left to inspect its Turns, Versions and agent Runs."
                  />
                }
              >
                <If when={selectedId() !== undefined}>
                  <ThreadDetailScreen threadId={selectedId() ?? ""} spaceId={props.spaceId} />
                </If>
              </If>
            </View>
          </ResizablePanel>
        </ResizablePanelGroup>
      </If>

      <Modal
        open={newModal()}
        title="New Thread"
        description="Create a Thread with a first Turn and immutable initial Version."
        onOpenChange={newModal.set}
        footer={
          <View class="flex-row gap-2">
            <Button variant="outline" onPress={() => newModal.set(false)}>
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="new-thread-submit"
              disabled={newBusy()}
              busy={newBusy()}
              onPress={() => {
                void createThread();
              }}
            >
              <Text class="text-[13px] font-medium">Create Thread</Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2.5">
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Title</Text>
            <TextInput
              testID="new-thread-title"
              accessibilityLabel="New Thread title"
              placeholder="Untitled Thread"
              value={newTitle()}
              onChange={newTitle.set}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Initial prompt / work</Text>
            <TextInput
              testID="new-thread-text"
              accessibilityLabel="Initial prompt"
              multiline
              placeholder="What is this Thread about?"
              value={newText()}
              onChange={newText.set}
            />
          </View>
        </View>
      </Modal>
    </View>
  );
}

function replicaStateLabel(spacePolicy?: string): string {
  if (spacePolicy === "local-only") return "Local only — policy disables sync";
  if (cloudStatus() === undefined) return "checking cloud…";
  if (cloudStatus() === null) return "Local only — no cloud remote configured";
  return syncSummary();
}

function ReplicaPanel(props: { spaceId: string }) {
  const result = () => syncResult();
  const error = () => syncError();
  const spacePolicy = computed<Space["policy"]>(
    () => spaces().find((space) => space.id === props.spaceId)?.policy ?? "local-only",
  );
  const syncDisabled = () =>
    syncBusy() || cloudStatus() === null || spacePolicy() === "local-only";
  const threads = () => {
    const current = syncResult();
    return current?.threads ?? current?.pull?.threads ?? current?.push?.threads ?? [];
  };
  return (
    <ScrollArea class="min-h-0 flex-1" contentClass="gap-4 p-4" testID="space-replica">
      <View class="gap-1.5 rounded-md border border-rule bg-surface px-3 py-2.5">
        <View class="flex-row items-center gap-2">
          <Icon
            name={cloudStatus() === null ? "CloudOff" : "Cloud"}
            size={14}
            tone="muted"
          />
          <Text class="text-[13px] font-semibold text-ink">Space replica state</Text>
        </View>
        <Text class="text-[12px] leading-5 text-muted">
          {spacePolicy() === "local-only"
            ? "This Space is local-only. Replication is disabled by policy and bytes stay on this device."
            : cloudStatus() === null
              ? "Cloud sync is not configured. All Thread data stays local on this device; no Thread bytes are uploaded."
              : "Cloud-backed Spaces replicate Thread metadata, Version DAG manifests, Turn bodies, cells, blobs, labels and tombstones. Agent Runs, leases and local paths never sync. Offline divergence forks a Thread — it never uses last-writer-wins."}
        </Text>
        <Text class="text-[11px] text-muted">
          Space {props.spaceId} · {replicaStateLabel(spacePolicy())}
        </Text>
      </View>
      <If when={cloudStatus() === null}>
        <View
          class="gap-1.5 rounded-md border border-rule bg-card px-3 py-2.5"
          testID="replica-no-cloud"
        >
          <Text class="text-[12px] font-semibold text-ink">Cloud sync not configured</Text>
          <Text class="text-[12px] leading-5 text-muted">
            Add a cloud remote and library key in Settings to enable replication. Until then
            this Space is local only.
          </Text>
          <View class="flex-row">
            <Button variant="outline" size="sm" onPress={() => navigate({ name: "settings" })}>
              <Text class="text-[12px] font-medium">Open cloud settings</Text>
            </Button>
          </View>
        </View>
      </If>
      <View class="flex-row flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          testID="replica-sync"
          disabled={syncDisabled()}
          busy={syncBusy()}
          onPress={() => {
            void syncNow("both");
          }}
        >
          <Icon name="RefreshCw" size={13} tone="accent-ink" />
          <Text class="text-[12px] font-medium">Sync now</Text>
        </Button>
        <Button
          variant="outline"
          size="sm"
          testID="replica-push"
          disabled={syncDisabled()}
          onPress={() => {
            void syncNow("push");
          }}
        >
          <Icon name="Upload" size={13} tone="ink" />
          <Text class="text-[12px] font-medium">Push local Versions</Text>
        </Button>
        <Button
          variant="outline"
          size="sm"
          testID="replica-pull"
          disabled={syncDisabled()}
          onPress={() => {
            void syncNow("pull");
          }}
        >
          <Icon name="Download" size={13} tone="ink" />
          <Text class="text-[12px] font-medium">Pull remote graph</Text>
        </Button>
      </View>
      <If when={error() !== null}>
        <View class="gap-1.5 rounded-md border border-danger/30 bg-danger/10 px-3 py-2.5" testID="replica-error">
          <Text class="text-[12px] font-semibold text-danger">Replica unavailable</Text>
          <Text class="text-[12px] leading-5 text-ink">{error()}</Text>
          <Text class="text-[11px] text-muted">
            Configure a cloud remote and library key in Settings. Local-only Spaces skip replication as an explicit privacy exception.
          </Text>
          <View class="flex-row">
            <Button variant="outline" size="sm" onPress={() => navigate({ name: "settings" })}>
              <Text class="text-[12px] font-medium">Open cloud settings</Text>
            </Button>
          </View>
        </View>
      </If>
      <If when={result() !== null}>
        <View class="gap-2 rounded-lg border border-rule bg-card p-3" testID="replica-result">
          <Text class="text-[13px] font-semibold text-ink">Last sync</Text>
          <View class="flex-row flex-wrap items-center gap-2">
            <Badge variant="default" label={`generation ${result()?.push?.generation ?? result()?.generation ?? 0}`} />
            <Badge variant="verified" label={`added ${result()?.pull?.added ?? result()?.added ?? 0}`} />
            <Badge variant="default" label={`fast-forwarded ${result()?.pull?.fast_forwarded ?? result()?.fast_forwarded ?? 0}`} />
            <Badge variant="warning" label={`forked ${result()?.pull?.forked ?? result()?.forked ?? 0}`} />
          </View>
          <Each of={threads()} key={(entry) => `${entry.thread}-${entry.status}`}>
            {(entry) => (
              <View class="flex-row flex-wrap items-center gap-2 border-b border-rule/60 py-1.5 last:border-b-0">
                <Text class="font-mono text-[11px] text-ink">{shortHash(entry().thread, 12)}</Text>
                <Badge variant="default" label={entry().status} />
                <If when={Boolean(entry().reason)}>
                  <Text class="text-[11px] text-muted">{entry().reason}</Text>
                </If>
                <If when={Boolean(entry().fork_thread)}>
                  <Text class="font-mono text-[10px] text-warn">
                    fork {shortHash(entry().fork_thread, 10)}
                  </Text>
                </If>
              </View>
            )}
          </Each>
        </View>
      </If>
      <View class="gap-2 rounded-lg border border-rule bg-card p-3">
        <Text class="text-[13px] font-semibold text-ink">Replication rules</Text>
        <DetailRow label="Payload" value="Threads, Versions, Turns, cells, blobs, labels, tombstones" />
        <DetailRow label="Excluded" value="Runs, leases, cwd, local paths, process state" />
        <DetailRow label="Head updates" value="Compare-and-swap / fast-forward only" />
        <DetailRow label="Divergence" value="Fork Thread + merge candidate (no LWW)" />
        <DetailRow label="Local-only" value="Explicit privacy exception; never uploaded" />
      </View>
    </ScrollArea>
  );
}

function SpaceSettingsPanel(props: { space: Space }) {
  const policyDraft = linkedSignal<Space["policy"]>(() => props.space.policy);
  const saving = signal(false);
  const name = computed(() => props.space.name);
  const isTeam = computed(() => props.space.kind === "team");

  async function savePolicy(next: Space["policy"]) {
    if (saving()) return;
    saving.set(true);
    try {
      await threadCall({
        op: "space_set_policy",
        space: props.space.id,
        policy: next,
      });
      toast.success(`Space policy saved: ${next}`);
      await refreshSpaces();
    } catch (error) {
      toast.error(shortError(error, "Could not save Space policy"));
    } finally {
      saving.set(false);
    }
  }

  return (
    <ScrollArea class="min-h-0 flex-1" contentClass="gap-4 p-4" testID="space-settings">
      <View class="gap-2 rounded-lg border border-rule bg-card p-3">
        <SectionTitle>Space policy</SectionTitle>
        <Text class="text-[12px] leading-5 text-muted">
          {name()} is a {isTeam() ? "team" : "personal"} Space. Cloud-backed is the
          replication policy; local-only is the explicit privacy exception. With no cloud
          remote configured, all data remains local on this device.
        </Text>
        <View class="flex-row flex-wrap items-center gap-2">
          <Segmented
            accessibilityLabel="Space replication policy"
            items={[
              { value: "cloud-backed", label: "Cloud-backed" },
              { value: "local-only", label: "Local-only" },
            ]}
            value={policyDraft()}
            onChange={(value) => policyDraft.set(value === "local-only" ? "local-only" : "cloud-backed")}
          />
          <Button
            variant="primary"
            size="sm"
            testID="space-policy-save"
            disabled={saving() || policyDraft() === props.space.policy}
            busy={saving()}
            onPress={() => {
              void savePolicy(policyDraft());
            }}
          >
            <Text class="text-[12px] font-medium">Save policy</Text>
          </Button>
          <Text class="font-mono text-[11px] text-muted">
            current {props.space.policy}
          </Text>
        </View>
      </View>

      <View class="gap-2 rounded-lg border border-rule bg-card p-3">
        <SectionTitle>Members &amp; roles</SectionTitle>
        <If when={isTeam()}>
          <DetailRow label="Team group" value={props.space.team_group ?? props.space.id} />
          <DetailRow label="Owner" value="group owner · grant + roster authority" />
          <DetailRow label="Members" value="group members · granted read on contributed Spaces" />
          <Text class="text-[11px] leading-5 text-muted">
            Team membership reuses the group/grant/mount roster; there is no duplicate team database or Thread copy.
          </Text>
        </If>
        <If when={!isTeam()}>
          <DetailRow label="Members" value="1 · this device profile" />
          <DetailRow label="Role" value="Owner" />
          <Text class="text-[11px] leading-5 text-muted">
            Personal Space. Create or join a team group to share live replica access through the existing group/grant/mount model.
          </Text>
        </If>
      </View>

      <View class="gap-2 rounded-lg border border-rule bg-card p-3">
        <SectionTitle>Cloud sync &amp; replica</SectionTitle>
        <DetailRow label="Replica state" value={replicaStateLabel(props.space.policy)} />
        <DetailRow label="Policy" value={props.space.policy} />
        <DetailRow
          label="Remote"
          value={
            syncResult()?.remote ??
            syncResult()?.pull?.remote ??
            syncResult()?.push?.remote ??
            cloudStatus()?.remote ??
            (cloudStatus() === undefined ? "checking cloud…" : "not configured")
          }
        />
        <If when={cloudStatus() === null || props.space.policy === "local-only"}>
          <Text class="text-[11px] leading-5 text-muted" testID="space-sync-unavailable">
            {props.space.policy === "local-only"
              ? "Local-only policy: sync is disabled and Thread data stays on this device."
              : "No cloud remote configured: Thread data stays local until cloud sync is set up."}
          </Text>
        </If>
        <View class="flex-row flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            testID="space-settings-replica"
            onPress={() => navigate({ name: "space", spaceId: props.space.id, view: "replica" })}
          >
            <Icon name="Cloud" size={13} tone="ink" />
            <Text class="text-[12px] font-medium">Open Replica</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="space-settings-sync"
            disabled={
              syncBusy() || cloudStatus() === null || props.space.policy === "local-only"
            }
            busy={syncBusy()}
            onPress={() => {
              void syncNow("both");
            }}
          >
            <Text class="text-[12px] font-medium">Sync now</Text>
          </Button>
        </View>
      </View>

      <View class="gap-2 rounded-lg border border-rule bg-card p-3">
        <SectionTitle>Retention</SectionTitle>
        <Text class="text-[12px] leading-5 text-muted">
          Archived and deleted Threads keep reversible tombstones. Content garbage collection runs only after no Version, share or replica reference remains. Retention windows are applied by the Space replica policy.
        </Text>
      </View>

      <View class="gap-2 rounded-lg border border-rule bg-card p-3">
        <SectionTitle>Keys</SectionTitle>
        <Text class="text-[12px] leading-5 text-muted">
          The library key encrypts cloud graph objects (Versions, Turns, cells, blobs) and capability payloads. S3 credentials stay in the OS keychain; local-only Spaces never upload bytes.
        </Text>
        <View class="flex-row flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            testID="space-settings-keys"
            onPress={() => navigate({ name: "settings" })}
          >
            <Icon name="KeyRound" size={13} tone="ink" />
            <Text class="text-[12px] font-medium">Open keys &amp; credentials</Text>
          </Button>
        </View>
      </View>
    </ScrollArea>
  );
}

function SpaceToolbar(props: { title: string; subtitle?: string; sync?: boolean }) {
  const wide = () => windowSize().width >= 900;
  return (
    <View class="h-12 shrink-0 flex-row items-center gap-2 border-b border-rule bg-background px-3">
      <If when={wide()}>
        <SidebarToggle />
      </If>
      <View class="min-w-0 flex-1 shrink flex-row items-baseline gap-2">
        <Text class="min-w-0 shrink truncate text-[13px] font-semibold text-ink" testID="route-title">
          {props.title}
        </Text>
        <If when={props.subtitle}>
          {(subtitle) => (
            <Text class="min-w-0 shrink truncate text-[11px] text-muted">{subtitle()}</Text>
          )}
        </If>
      </View>
      <If when={props.sync}>
        <View class="shrink-0 flex-row items-center gap-1.5">
          <IconButton
            icon="RefreshCw"
            label="Sync Thread replica"
            testID="space-sync-chip"
            class="h-8 w-8"
            iconSize={14}
            disabled={syncBusy() || cloudStatus() === null}
            onPress={() => {
              void syncNow("both");
            }}
          />
        </View>
      </If>
    </View>
  );
}

export function SpaceScreen() {
  const current = () => {
    const value = route();
    return value.name === "space" ? value : { name: "space" as const, spaceId: "personal", view: "threads" as SpaceView };
  };
  const spaceId = () => current().spaceId;
  const view = (): SpaceView => current().view ?? "threads";
  const space = computed<Space | undefined>(() => spaces().find((item) => item.id === spaceId()));
  const displaySpace = computed<Space>(() => {
    const found = space();
    if (found) return found;
    return {
      id: spaceId(),
      name: spaceId() === "personal" ? "Personal" : spaceId(),
      kind: "personal",
      policy: "local-only",
      created_at: "",
    };
  });

  if (view() === "replica") {
    return (
      <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="replica-screen">
        <SpaceToolbar title="Replica" subtitle={displaySpace().name} />
        <ReplicaPanel spaceId={spaceId()} />
      </View>
    );
  }
  if (view() === "workspace-settings") {
    return (
      <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="policy-screen">
        <SpaceToolbar title="Policy & keys" subtitle={displaySpace().name} />
        <SpaceSettingsPanel space={displaySpace()} />
      </View>
    );
  }
  const threadsTitle = computed(() => {
    const selection = workspaceSelection();
    if (selection === null) return "All Threads";
    if (selection.length === 1) {
      const key = selection[0] ?? "";
      const facet = workspaceFacets().find((item) => item.key === key);
      return facet?.label ?? (key || "No workspace");
    }
    return `${selection.length} workspaces`;
  });
  return (
    <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="threads-screen">
      <SpaceToolbar
        title={threadsTitle()}
        subtitle={`${threadPoolTotal()} Threads`}
        sync
      />
      <ThreadsWorkspace spaceId={spaceId()} />
    </View>
  );
}
