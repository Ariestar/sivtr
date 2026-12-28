import { computed, effect, resource, signal, Text, View } from "nsh";
import { navigate } from "../app/router";
import {
  clearSelection,
  deselectTurns,
  handoffSelectionTo,
  isTurnSelected,
  selectTurns,
  selectTurn,
  selectedTurns,
  toggleTurnSelection,
} from "../app/selection-state";
import {
  requestThreadRefresh,
  threadRefreshVersion,
  turnReferenceAddress,
} from "../app/thread-state";
import { RouteToolbar } from "../app/toolbar";
import { errorTextOr, formatDateTime, plural } from "../console/common";
import {
  TERMINAL_HISTORY_PAGE_SIZE,
  parseTerminalHistoryResponse,
  terminalHistoryCapturedAt,
  terminalHistorySearchRequest,
  terminalHistorySelection,
  terminalHistorySourceLabel,
  type TerminalHistoryHit,
  type TerminalHistoryPage,
} from "../console/terminal-history-model";
import { shortHash } from "../console/thread-model";
import { listThreads, threadCall, type ThreadSummary } from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button, IconButton } from "../ui/button";
import { Modal } from "../ui/dialog";
import { EmptyState, ErrorState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";
import { toast } from "../ui/toast";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

function TerminalHitRow(props: {
  hit: TerminalHistoryHit;
  onToggle: (hit: TerminalHistoryHit) => void;
  onOpen: (hit: TerminalHistoryHit) => void;
  onSend: (hit: TerminalHistoryHit) => void;
}) {
  const hit = () => props.hit;
  const selected = () => isTurnSelected(hit().key);
  const source = () => terminalHistorySourceLabel(hit());
  const capturedAt = () => formatDateTime(terminalHistoryCapturedAt(hit()));
  return (
    <View
      testID={`terminal-hit-${hit().turnId}`}
      class={cn(
        "gap-2 border-b border-rule px-4 py-3 last:border-b-0",
        selected() && "bg-selection/40",
      )}
    >
      <View class="flex-row items-start gap-2.5">
        <View
          testID={`terminal-select-${hit().turnId}`}
          role="checkbox"
          accessibilityLabel={
            selected()
              ? `Deselect command ${hit().command}`
              : `Select command ${hit().command}`
          }
          accessibilityState={{ checked: selected() }}
          onPress={() => props.onToggle(hit())}
          class={cn(
            "mt-0.5 h-4 w-4 shrink-0 flex-row items-center justify-center rounded-sm border active:opacity-70",
            selected() ? "border-accent bg-accent" : "border-rule bg-card",
          )}
        >
          <If when={selected()}>
            <Icon name="Check" size={11} tone="accent-ink" />
          </If>
        </View>
        <View class="min-w-0 flex-1 gap-1.5">
          <View class="flex-row items-center gap-2">
            <Icon name="Terminal" size={13} tone="muted" />
            <Text
              testID={`terminal-command-${hit().turnId}`}
              class="min-w-0 flex-1 shrink truncate font-mono text-[12px] font-medium text-ink"
            >
              {hit().command}
            </Text>
            <If when={hit().position > 0}>
              <Text
                testID={`terminal-position-${hit().turnId}`}
                class="shrink-0 font-mono text-[10px] text-muted"
              >
                #{hit().position}
              </Text>
            </If>
          </View>
          <If when={hit().snippet.length > 0}>
            <View class="rounded-md border border-rule bg-surface px-2.5 py-1.5">
              <Text
                testID={`terminal-snippet-${hit().turnId}`}
                class="font-mono text-[11px] leading-4 text-muted"
              >
                {hit().snippet}
              </Text>
            </View>
          </If>
          <View class="flex-row flex-wrap items-center gap-2">
            <Badge variant="default" label="terminal" />
            <Text
              testID={`terminal-thread-${hit().turnId}`}
              class="min-w-0 shrink truncate text-[11px] text-muted"
            >
              {hit().threadTitle}
            </Text>
            <If when={source().length > 0}>
              <Text class="min-w-0 shrink truncate text-[11px] text-muted">{source()}</Text>
            </If>
            <If when={capturedAt() !== "—"}>
              <Text class="shrink-0 text-[10px] tabular-nums text-muted">{capturedAt()}</Text>
            </If>
          </View>
          <View class="flex-row flex-wrap items-center gap-2">
            <Text
              testID={`terminal-ref-${hit().turnId}`}
              class="min-w-0 flex-1 shrink truncate font-mono text-[10px] text-muted"
            >
              {hit().reference}
            </Text>
            <Button
              variant="ghost"
              size="sm"
              testID={`terminal-open-${hit().turnId}`}
              accessibilityLabel={`Open Thread ${hit().threadTitle}`}
              onPress={() => props.onOpen(hit())}
            >
              <Icon name="ArrowUpRight" size={12} tone="muted" />
              <Text class="text-[11px] font-medium">Open Thread</Text>
            </Button>
            <Button
              variant="outline"
              size="sm"
              testID={`terminal-send-${hit().turnId}`}
              accessibilityLabel={`Send command ${hit().command} to a Thread`}
              onPress={() => props.onSend(hit())}
            >
              <Icon name="Link2" size={12} tone="ink" />
              <Text class="text-[11px] font-medium">Send…</Text>
            </Button>
          </View>
        </View>
      </View>
    </View>
  );
}

export function TerminalHistoryScreen() {
  const draftQuery = signal("");
  const query = signal("");
  const pageIndex = signal(1);
  const sendOpen = signal(false);
  const threadFilter = signal("");

  const searchSource = computed(
    () => `${query()}\u001f${pageIndex()}\u001f${threadRefreshVersion()}`,
  );
  const pageResource = resource(searchSource, async () => {
    const offset = (pageIndex() - 1) * TERMINAL_HISTORY_PAGE_SIZE;
    const payload = await threadCall<unknown>(
      terminalHistorySearchRequest({
        query: query(),
        offset,
        limit: TERMINAL_HISTORY_PAGE_SIZE,
      }),
    );
    return parseTerminalHistoryResponse(payload);
  });

  const page = computed<TerminalHistoryPage | undefined>(() => pageResource());
  const hits = computed(() => page()?.hits ?? []);
  const total = computed(() => page()?.total ?? 0);
  const pageOffset = computed(
    () => page()?.offset ?? (pageIndex() - 1) * TERMINAL_HISTORY_PAGE_SIZE,
  );
  const totalPages = computed(() =>
    Math.max(1, Math.ceil(total() / TERMINAL_HISTORY_PAGE_SIZE)),
  );
  const displayedPage = computed(
    () => Math.floor(pageOffset() / TERMINAL_HISTORY_PAGE_SIZE) + 1,
  );
  const pageStart = computed(() => (hits().length === 0 ? 0 : pageOffset() + 1));
  const pageEnd = computed(() => pageOffset() + hits().length);
  const loading = computed(() => page() === undefined && pageResource.error() === undefined);
  const failed = computed(
    () => pageResource.error() !== undefined && page() === undefined,
  );
  const staleError = computed(
    () => pageResource.error() !== undefined && page() !== undefined,
  );
  const busy = computed(() => pageResource.loading());

  const selection = computed(() => selectedTurns());
  const selectionCount = computed(() => selection().length);
  const selectionSummary = computed(() =>
    selection()
      .slice(0, 2)
      .map((item) => item.preview)
      .filter(Boolean)
      .join(" · "),
  );
  const selectionThreads = computed(() => {
    const map = new Map<string, string>();
    for (const item of selection()) {
      if (!item.threadId || map.has(item.threadId)) continue;
      map.set(item.threadId, item.threadTitle || item.threadId);
    }
    return [...map.entries()].map(([threadId, threadTitle]) => ({
      threadId,
      threadTitle,
    }));
  });
  const currentThreadTarget = computed(() => {
    const threads = selectionThreads();
    return threads.length === 1 ? threads[0] ?? undefined : undefined;
  });
  const pageAllSelected = computed(
    () => hits().length > 0 && hits().every((hit) => isTurnSelected(hit.key)),
  );

  const threadsSource = computed(() =>
    sendOpen() ? `${threadFilter()}\u001f${threadRefreshVersion()}` : undefined,
  );
  const threadsResource = resource(threadsSource, async () => {
    const filter = threadFilter().trim();
    const result = await listThreads({
      query: filter || undefined,
      offset: 0,
      limit: 50,
    });
    return (result.threads ?? []).filter((thread) => !thread.deleted);
  });
  const candidateThreads = computed<ThreadSummary[]>(() => {
    const current = currentThreadTarget()?.threadId ?? "";
    return (threadsResource() ?? []).filter((thread) => thread.id && thread.id !== current);
  });

  const subtitle = computed(() => {
    if (loading()) return "Loading captured history…";
    const activeQuery = query();
    if (activeQuery) return `${plural(total(), "match", "matches")} for “${activeQuery}”`;
    return `${plural(total(), "captured command")} · newest first`;
  });

  effect(() => {
    const pages = totalPages();
    if (page() !== undefined && pageIndex() > pages) pageIndex.set(pages);
  });

  function refresh() {
    requestThreadRefresh();
  }

  function submitSearch() {
    const next = draftQuery().trim();
    const unchanged = next === query() && pageIndex() === 1;
    query.set(next);
    pageIndex.set(1);
    if (unchanged) pageResource.refetch();
  }

  function clearSearch() {
    draftQuery.set("");
    const unchanged = query() === "" && pageIndex() === 1;
    query.set("");
    pageIndex.set(1);
    if (unchanged) pageResource.refetch();
  }

  function goToPage(next: number) {
    const target = Math.min(Math.max(1, next), totalPages());
    if (target !== pageIndex()) pageIndex.set(target);
  }

  function toggleHit(hit: TerminalHistoryHit) {
    toggleTurnSelection(terminalHistorySelection(hit));
  }

  function ensureSelected(hit: TerminalHistoryHit) {
    if (!isTurnSelected(hit.key)) selectTurn(terminalHistorySelection(hit));
  }

  function togglePageSelection() {
    const items = hits();
    if (items.length === 0) return;
    if (pageAllSelected()) deselectTurns(items.map((hit) => hit.key));
    else selectTurns(items.map(terminalHistorySelection));
  }

  function openThread(threadId: string) {
    const id = threadId.trim();
    if (!id) return;
    sendOpen.set(false);
    navigate({ name: "threads", threadId: id, tab: "workline" });
  }

  function handoffTo(threadId: string) {
    if (selectionCount() === 0) return;
    const target = threadId.trim();
    if (!target) return;
    if (!handoffSelectionTo(target)) return;
    openThread(target);
    toast.info(
      "Pinned Turn references handed to the Thread composer — nothing runs automatically.",
    );
  }

  function openSendDialog(hit?: TerminalHistoryHit) {
    if (hit) ensureSelected(hit);
    if (selectionCount() === 0) return;
    threadFilter.set("");
    sendOpen.set(true);
  }

  return (
    <View
      class="flex-1 min-h-0 min-w-0 flex-col bg-background"
      testID="terminal-history-screen"
    >
      <RouteToolbar
        title="Terminal history"
        subtitle={subtitle()}
        actions={
          <IconButton
            icon="RefreshCw"
            label="Refresh terminal history"
            testID="terminal-history-refresh"
            class="h-7 w-7"
            onPress={refresh}
          />
        }
      />
      <View class="shrink-0 gap-2 border-b border-rule bg-background px-4 py-3">
        <View class="flex-row items-center gap-2">
          <View class="relative min-w-0 flex-1">
            <TextInput
              value={draftQuery()}
              onChange={draftQuery.set}
              onSubmit={() => submitSearch()}
              placeholder="Search captured commands and output"
              accessibilityLabel="Search terminal history"
              testID="terminal-history-search"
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
                  testID="terminal-history-search-clear"
                  variant="ghost"
                  class="h-7 w-7"
                  onPress={clearSearch}
                />
              </View>
            </If>
          </View>
          <Button
            variant="outline"
            size="sm"
            testID="terminal-history-search-submit"
            onPress={submitSearch}
          >
            <Text class="text-[12px] font-medium">Search</Text>
          </Button>
        </View>
        <View class="flex-row flex-wrap items-center gap-2">
          <Icon name="Terminal" size={12} tone="muted" />
          <Text class="text-[11px] text-muted">
            Captured PTY history · select a command to quote its pinned Turn reference
          </Text>
          <View class="flex-1" />
          <Button
            variant="ghost"
            size="sm"
            testID="terminal-history-select-page"
            disabled={hits().length === 0}
            onPress={togglePageSelection}
          >
            <Text class="text-[11px] font-medium">
              {pageAllSelected() ? "Clear page" : "Select page"}
            </Text>
          </Button>
        </View>
        <If when={selectionCount() > 0}>
          <View
            testID="terminal-history-selection"
            class="gap-2 rounded-md border border-rule bg-surface px-3 py-2"
          >
            <View class="flex-row flex-wrap items-center gap-2">
              <Icon name="Link2" size={12} tone="muted" />
              <Text
                testID="terminal-history-selection-count"
                class="text-[12px] font-medium text-ink"
              >
                {plural(selectionCount(), "Turn reference")} selected
              </Text>
              <Text class="min-w-0 flex-1 shrink truncate text-[11px] text-muted">
                {selectionSummary()}
              </Text>
              <Button
                variant="primary"
                size="sm"
                testID="terminal-send-current"
                disabled={!currentThreadTarget()}
                accessibilityLabel={
                  currentThreadTarget()
                    ? `Send selection to current Thread ${currentThreadTarget()?.threadTitle ?? ""}`
                    : "Send selection to current Thread"
                }
                onPress={() => handoffTo(currentThreadTarget()?.threadId ?? "")}
              >
                <Text class="text-[11px] font-medium">Send to current Thread</Text>
              </Button>
              <Button
                variant="outline"
                size="sm"
                testID="terminal-send-another"
                onPress={() => openSendDialog()}
              >
                <Text class="text-[11px] font-medium">Another Thread…</Text>
              </Button>
              <Button
                variant="ghost"
                size="sm"
                testID="terminal-clear-selection"
                onPress={clearSelection}
              >
                <Text class="text-[11px] font-medium">Clear</Text>
              </Button>
            </View>
            <Text class="text-[11px] leading-4 text-muted">
              Pinned references only — nothing executes automatically. The destination
              Thread still previews and confirms before sending.
            </Text>
            <If when={!currentThreadTarget()}>
              <Text class="text-[11px] leading-4 text-warn">
                Selection spans multiple Threads; choose Another Thread.
              </Text>
            </If>
          </View>
        </If>
      </View>

      <ScrollArea
        class="min-h-0 flex-1"
        contentClass="gap-0"
        testID="terminal-history-scroll"
      >
        <If when={loading()}>
          <View testID="terminal-history-loading" class="gap-2 p-4">
            <Skeleton class="h-16 w-full" />
            <Skeleton class="h-16 w-full" />
            <Skeleton class="h-16 w-full" />
          </View>
        </If>
        <If when={failed()}>
          <ErrorState
            title="Could not load terminal history"
            message={shortError(
              pageResource.error(),
              "Could not load terminal history",
            )}
            onRetry={refresh}
          />
        </If>
        <If when={staleError()}>
          <View
            testID="terminal-history-error"
            class="mx-4 mt-3 flex-row items-center gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2"
          >
            <Icon name="TriangleAlert" size={13} tone="danger" />
            <Text class="min-w-0 flex-1 shrink text-[12px] text-ink">
              {shortError(pageResource.error(), "Could not refresh terminal history")}
            </Text>
            <Button
              variant="outline"
              size="sm"
              testID="terminal-history-retry"
              onPress={refresh}
            >
              <Text class="text-[11px] font-medium">Retry</Text>
            </Button>
          </View>
        </If>
        <If when={page() !== undefined}>
          <View
            testID="terminal-history-list"
            role="listbox"
            accessibilityLabel="Captured terminal history"
          >
            <Each of={hits()} key={(hit) => hit.reference}>
              {(hit) => (
                <TerminalHitRow
                  hit={hit()}
                  onToggle={toggleHit}
                  onOpen={(target) => openThread(target.threadId)}
                  onSend={(target) => openSendDialog(target)}
                />
              )}
            </Each>
          </View>
          <If when={hits().length === 0}>
            <View testID="terminal-history-empty">
              <EmptyState
                icon="Terminal"
                title={
                  query()
                    ? "No captured commands match"
                    : "No terminal history yet"
                }
                description={
                  query()
                    ? "Try a different search, or clear the query to browse newest commands."
                    : "Captured PTY commands appear here once shell capture is installed and synced."
                }
                action={
                  query() ? (
                    <Button
                      variant="outline"
                      size="sm"
                      testID="terminal-history-empty-clear"
                      onPress={clearSearch}
                    >
                      <Text class="text-[12px] font-medium">Clear search</Text>
                    </Button>
                  ) : undefined
                }
              />
            </View>
          </If>
          <If when={hits().length > 0}>
            <View class="flex-row flex-wrap items-center justify-between gap-3 border-t border-rule px-4 py-2.5">
              <Text
                testID="terminal-history-range"
                class="text-[11px] tabular-nums text-muted"
              >
                Showing {pageStart()}–{pageEnd()} of {total()}
                {query() ? ` for “${query()}”` : ""}
              </Text>
              <View class="flex-row items-center gap-1.5">
                <IconButton
                  icon="ChevronLeft"
                  label="Previous commands page"
                  testID="terminal-history-page-prev"
                  class="h-7 w-7"
                  disabled={busy() || displayedPage() <= 1}
                  onPress={() => goToPage(displayedPage() - 1)}
                />
                <Text
                  testID="terminal-history-page-info"
                  class="text-[11px] tabular-nums text-muted"
                >
                  Page {Math.min(displayedPage(), totalPages())} of {totalPages()}
                </Text>
                <IconButton
                  icon="ChevronRight"
                  label="Next commands page"
                  testID="terminal-history-page-next"
                  class="h-7 w-7"
                  disabled={busy() || displayedPage() >= totalPages()}
                  onPress={() => goToPage(displayedPage() + 1)}
                />
              </View>
            </View>
          </If>
        </If>
      </ScrollArea>

      <Modal
        open={sendOpen()}
        title="Send Turn references to Thread"
        description="Choose a destination Thread. The selected commands stay pinned by Thread, Version and Turn; nothing runs automatically — preview and confirm in the Thread composer."
        onOpenChange={(open) => {
          if (!open) sendOpen.set(false);
        }}
        footer={
          <Button
            variant="outline"
            testID="terminal-send-cancel"
            onPress={() => sendOpen.set(false)}
          >
            <Text class="text-[13px] font-medium">Cancel</Text>
          </Button>
        }
      >
        <View class="gap-3">
          <View
            testID="terminal-send-selected"
            class="gap-1.5 rounded-md border border-rule bg-surface px-3 py-2"
          >
            <Text
              testID="terminal-send-selected-count"
              class="text-[12px] font-medium text-ink"
            >
              {plural(selectionCount(), "pinned Turn reference")}
            </Text>
            <ScrollArea class="max-h-28" contentClass="gap-1">
              <Each of={selection()} key={(item) => item.key}>
                {(item) => (
                  <View class="gap-0.5 py-0.5">
                    <Text class="min-w-0 truncate text-[11px] text-ink">
                      {item().preview}
                    </Text>
                    <Text class="min-w-0 truncate font-mono text-[10px] text-muted">
                      {turnReferenceAddress(item()) ?? item().key}
                    </Text>
                  </View>
                )}
              </Each>
            </ScrollArea>
          </View>
          <If when={currentThreadTarget() !== undefined}>
            <View class="gap-1">
              <Text class="text-[12px] font-medium text-ink">Current Thread</Text>
              <View
                testID="terminal-target-current"
                role="button"
                accessibilityLabel={`Send selection to current Thread ${currentThreadTarget()?.threadTitle ?? ""}`}
                onPress={() => handoffTo(currentThreadTarget()?.threadId ?? "")}
                class="flex-row items-center gap-2 rounded-md border border-rule bg-card px-3 py-2 hover:bg-surface active:opacity-85"
              >
                <Icon name="Terminal" size={14} tone="muted" />
                <View class="min-w-0 flex-1 gap-0.5">
                  <Text class="min-w-0 truncate text-[12px] font-medium text-ink">
                    {currentThreadTarget()?.threadTitle ?? ""}
                  </Text>
                  <Text class="font-mono text-[10px] text-muted">
                    {shortHash(currentThreadTarget()?.threadId ?? "", 10)}
                  </Text>
                </View>
                <Icon name="ChevronRight" size={12} tone="muted" />
              </View>
            </View>
          </If>
          <View class="gap-1.5">
            <Text class="text-[12px] font-medium text-ink">Another Thread</Text>
            <TextInput
              value={threadFilter()}
              onChange={threadFilter.set}
              placeholder="Search Threads"
              accessibilityLabel="Search destination Threads"
              testID="terminal-send-thread-search"
            />
            <If when={threadsResource.loading() && threadsResource() === undefined}>
              <View testID="terminal-targets-loading" class="gap-1.5 py-1">
                <Skeleton class="h-9 w-full" />
                <Skeleton class="h-9 w-full" />
              </View>
            </If>
            <If
              when={
                threadsResource.error() !== undefined && threadsResource() === undefined
              }
            >
              <Text testID="terminal-targets-error" class="text-[12px] text-danger">
                {shortError(threadsResource.error(), "Could not load Threads")}
              </Text>
            </If>
            <If when={threadsResource() !== undefined}>
              <ScrollArea
                class="max-h-52 rounded-md border border-rule"
                contentClass="gap-0"
              >
                <Each of={candidateThreads()} key={(thread) => thread.id}>
                  {(thread) => (
                    <View
                      testID={`terminal-target-${thread().id}`}
                      role="button"
                      accessibilityLabel={`Send selection to ${thread().title || thread().id}`}
                      onPress={() => handoffTo(thread().id)}
                      class="flex-row items-center gap-2 border-b border-rule/60 px-3 py-2 last:border-b-0 hover:bg-surface active:opacity-85"
                    >
                      <Icon name="Bot" size={13} tone="muted" />
                      <View class="min-w-0 flex-1 gap-0.5">
                        <Text class="min-w-0 truncate text-[12px] font-medium text-ink">
                          {thread().title || "Untitled Thread"}
                        </Text>
                        <Text class="min-w-0 truncate font-mono text-[10px] text-muted">
                          {shortHash(thread().id, 10)} ·{" "}
                          {plural(thread().turn_count ?? 0, "Turn")}
                        </Text>
                      </View>
                      <Icon name="ChevronRight" size={12} tone="muted" />
                    </View>
                  )}
                </Each>
              </ScrollArea>
              <If when={candidateThreads().length === 0}>
                <Text testID="terminal-targets-empty" class="py-1 text-[11px] text-muted">
                  {threadFilter().trim()
                    ? "No Threads match this search."
                    : "No other Thread to send to yet."}
                </Text>
              </If>
            </If>
          </View>
        </View>
      </Modal>
    </View>
  );
}
