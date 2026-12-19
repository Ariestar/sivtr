import { computed, linkedSignal, resource, signal, Text, View, windowSize } from "nsh";
import { cloudState, refreshVersion } from "../app/cloud-state";
import { navigate, replaceRoute, route } from "../app/router";
import { updatedLabel } from "../console/common";
import { tooltipBubble } from "../console/controls";
import {
  LIBRARY_SORTS,
  LIBRARY_STATES,
  SESSION_PAGE_SIZE,
  WORKSPACE_PAGE_SIZE,
  activeFilterChips,
  clampPage,
  emptyLibraryCopy,
  filterWorkspaceFacets,
  libraryOffset,
  libraryQueryFromKey,
  libraryQueryKey,
  libraryRouteTarget,
  normalizeProviderParam,
  normalizeWorkspaceParam,
  pageCountFor,
  pageWindow,
  providerKeys,
  sessionRowMobileMeta,
  stateFromParam,
  workspaceFacets,
  type LibraryFilterChipKey,
  type LibrarySort,
} from "../console/library-model";
import { getSessionPage, type SessionStateFilter } from "../lib/sivtr";
import { cloudStateIndex, sessionCloudState } from "../lib/session-state";
import { restoreLibrarySessions } from "../lib/studio";
import type { Session } from "../lib/types";
import { cn, durationLabel, tokenLabel, workspaceLabel } from "../lib/utils";
import { Button } from "../ui/button";
import { EmptyState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";
import { PanelHeader } from "../ui/panel";
import { PageScroll, ScrollArea } from "../ui/scroll";
import { Select } from "../ui/select";
import { StatusStamp } from "../ui/status-stamp";
import { toast } from "../ui/toast";

const FULL_COLUMNS =
  "lg:grid-cols-[68px_minmax(220px,1fr)_minmax(56px,0.2fr)_52px_46px_52px_42px_60px_78px_14px]";
const HEADER_LABEL = "font-mono text-[10px] uppercase tracking-[0.04em] text-muted";
const CELL_META = "font-mono text-[11px] tabular-nums text-muted";

function SummaryStat(props: { label: string; value: string }) {
  return (
    <Text class="text-xs text-muted">
      <Text class="font-mono text-[11px] tabular-nums text-ink">{props.value}</Text>
      {" "}
      {props.label}
    </Text>
  );
}

function LibraryStateChip(props: { state: Session["libraryState"] }) {
  return (
    <View class="shrink-0 rounded-sm border border-rule bg-surface px-1.5 py-0.5">
      <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-muted">
        {props.state}
      </Text>
    </View>
  );
}

function LibraryRows(props: {
  sessions: Session[];
  query: string;
  state: SessionStateFilter;
  hasFilters: boolean;
  onClearFilters: () => void;
  onRestore: (session: Session) => void;
  restoringId: string | null;
}) {
  const emptyCopy = () =>
    emptyLibraryCopy({
      query: props.query,
      state: props.state,
      hasFilters: props.hasFilters,
    });

  return (
    <If
      when={props.sessions.length === 0}
      else={
        <View class="overflow-clip">
          <View
            class={cn(
              "sticky top-0 z-10 hidden items-center gap-x-2 border-b border-rule bg-card px-4 py-2 lg:grid",
              FULL_COLUMNS,
            )}
          >
            <Text class={HEADER_LABEL}>ID</Text>
            <Text class={HEADER_LABEL}>Session</Text>
            <Text class={HEADER_LABEL}>Workspace</Text>
            <Text class={HEADER_LABEL}>Source</Text>
            <Text class={HEADER_LABEL}>Records</Text>
            <Text class={HEADER_LABEL}>Duration</Text>
            <Text class={HEADER_LABEL}>Tokens</Text>
            <Text
              class={HEADER_LABEL}
              tooltip={tooltipBubble(
                "BOTH: local and cloud. BOTH*: local changes pending. LOCAL: local only. N/A: cloud state unknown",
              )}
            >
              Cloud
            </Text>
            <Text class={HEADER_LABEL}>Updated</Text>
            <View />
          </View>
          <Each of={props.sessions} key={(session) => session.id}>
            {(session) => (
              <View class="flex-row items-center border-b border-rule/70 last:border-b-0 hover:bg-surface">
                <View
                  testID={`library-session-${session().id}`}
                  role="link"
                  accessibilityLabel={session().title}
                  onPress={() => navigate({ name: "session", id: session().id })}
                  class={cn(
                    "grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-start gap-2 px-4 py-2.5 active:opacity-90 lg:items-center lg:gap-x-2",
                    FULL_COLUMNS,
                  )}
                >
                  <Text class="hidden whitespace-nowrap font-mono text-[11px] tabular-nums text-muted lg:block">
                    {session().callNumber}
                  </Text>
                  <View class="min-w-0">
                    <View class="flex-row items-start gap-1.5">
                      <If when={session().starred}>
                        <Icon
                          name="Star"
                          size={12}
                          tone="ink"
                          class="mt-0.5"
                          accessibilityLabel="Starred"
                        />
                      </If>
                      <Text class="min-w-0 flex-1 shrink line-clamp-2 text-[13px] font-medium leading-5 text-ink">
                        {session().title}
                      </Text>
                      <If when={session().libraryState !== "active"}>
                        <LibraryStateChip state={session().libraryState} />
                      </If>
                    </View>
                    <Text class="mt-1 truncate font-mono text-[11px] text-muted lg:hidden">
                      {sessionRowMobileMeta(session())}
                    </Text>
                  </View>
                  <Text
                    class="hidden min-w-0 truncate font-mono text-[11px] text-muted lg:block"
                    tooltip={tooltipBubble(session().workspace)}
                  >
                    {workspaceLabel(session().workspace)}
                  </Text>
                  <Text
                    class="hidden min-w-0 truncate font-mono text-[11px] text-muted lg:block"
                    tooltip={tooltipBubble(session().provider)}
                  >
                    {session().provider}
                  </Text>
                  <Text class={cn("hidden lg:block", CELL_META)}>{session().records}</Text>
                  <Text class={cn("hidden lg:block", CELL_META)}>
                    {durationLabel(session().duration)}
                  </Text>
                  <Text
                    class={cn(
                      "hidden lg:block",
                      CELL_META,
                      session().inputTokens +
                        session().outputTokens +
                        session().cacheReadTokens >
                        0
                        ? "text-ink"
                        : "",
                    )}
                    tooltip={tooltipBubble(
                      session().inputTokens +
                        session().outputTokens +
                        session().cacheReadTokens >
                        0
                        ? `${session().inputTokens} input, ${session().outputTokens} output, ${session().cacheReadTokens} cache read`
                        : "No token usage recorded",
                    )}
                  >
                    {tokenLabel(
                      session().inputTokens +
                        session().outputTokens +
                        session().cacheReadTokens,
                    )}
                  </Text>
                  <View class="justify-self-end lg:justify-self-start">
                    <StatusStamp state={session().state} />
                  </View>
                  <Text
                    class={cn("hidden whitespace-nowrap lg:block", CELL_META)}
                    tooltip={tooltipBubble(session().updatedAt)}
                  >
                    {updatedLabel(session().updatedAt)}
                  </Text>
                  <Icon
                    name="ArrowUpRight"
                    size={14}
                    tone="muted"
                    class="hidden justify-self-end lg:block"
                  />
                </View>
                <If when={session().libraryState !== "active"}>
                  <Button
                    size="sm"
                    variant="outline"
                    class="mr-4 shrink-0"
                    disabled={props.restoringId === session().id}
                    accessibilityLabel={`Restore ${session().title}`}
                    onPress={() => props.onRestore(session())}
                  >
                    <Text class="text-xs font-medium">
                      {props.restoringId === session().id ? "Restoring…" : "Restore"}
                    </Text>
                  </Button>
                </If>
              </View>
            )}
          </Each>
        </View>
      }
    >
      <EmptyState
        icon="FileStack"
        title={emptyCopy().title}
        description={emptyCopy().description}
        class="py-12"
        action={
          props.hasFilters ? (
            <Button size="sm" variant="outline" onPress={props.onClearFilters}>
              <Text class="text-xs font-medium">Clear filters</Text>
            </Button>
          ) : undefined
        }
      />
    </If>
  );
}

export function LibraryScreen(props: { workspace?: string; provider?: string }) {
  const draftQuery = signal("");
  const query = signal("");
  const state = signal<SessionStateFilter>("active");
  const sort = signal<LibrarySort>("recent");
  const workspaceFilter = signal("");
  const workspacePage = signal(0);
  const restoringId = signal<string | null>(null);

  function routeSelection(): { workspace?: string; provider?: string } {
    const current = route();
    if (current.name === "library") {
      return { workspace: current.workspace, provider: current.provider };
    }
    return { workspace: props.workspace, provider: props.provider };
  }

  const selectedWorkspace = computed(() => normalizeWorkspaceParam(routeSelection().workspace));
  const selectedProvider = computed(() => normalizeProviderParam(routeSelection().provider));
  // Any route-level workspace/provider change (rail, toolbar, links, back/forward)
  // starts again on the first page while keeping user paging explicit afterwards.
  const page = linkedSignal(() => {
    selectedWorkspace();
    selectedProvider();
    return 0;
  });

  function setRouteSelection(workspace: string, provider: string) {
    replaceRoute(libraryRouteTarget({ workspace, provider }));
  }

  function chooseWorkspace(key: string) {
    const next = key === "all" ? "all" : normalizeWorkspaceParam(key);
    page.set(0);
    setRouteSelection(next, selectedProvider());
  }

  function chooseProvider(key: string) {
    page.set(0);
    setRouteSelection(selectedWorkspace(), normalizeProviderParam(key));
  }

  const queryKey = computed(() =>
    libraryQueryKey({
      query: query(),
      workspace: selectedWorkspace(),
      provider: selectedProvider(),
      state: state(),
      sort: sort(),
      page: page(),
      version: refreshVersion(),
    }),
  );

  const pageResource = resource(queryKey, async (key) => {
    const parsed = libraryQueryFromKey(key);
    const result = await getSessionPage({
      query: parsed.query || undefined,
      workspace: parsed.workspace !== "all" ? parsed.workspace : undefined,
      provider: parsed.provider !== "all" ? parsed.provider : undefined,
      state: parsed.state,
      sort: parsed.sort,
      offset: libraryOffset(parsed),
      limit: SESSION_PAGE_SIZE,
    });
    return { key, page: result };
  });

  const rawPage = computed(() => {
    const value = pageResource();
    return value && value.key === queryKey() ? value.page : undefined;
  });
  const currentError = computed(() => {
    if (rawPage() !== undefined) return undefined;
    if (pageResource.error() === undefined) return undefined;
    if (pageResource.loading()) return undefined;
    return pageResource.error();
  });
  const showLoading = () => rawPage() === undefined && currentError() === undefined;
  const showError = () => rawPage() === undefined && currentError() !== undefined;

  const workspaces = computed(() => workspaceFacets(rawPage()?.workspaces ?? []));
  const providers = computed(() => providerKeys(rawPage()?.providers ?? []));
  const total = computed(() => rawPage()?.total ?? 0);
  const pageCount = computed(() => pageCountFor(total(), SESSION_PAGE_SIZE));
  const currentPage = computed(() => clampPage(page(), total(), SESSION_PAGE_SIZE));

  const stateIndex = computed(() => cloudStateIndex(cloudState()));
  const sessions = computed(() =>
    (rawPage()?.sessions ?? []).map((session) => ({
      ...session,
      state: sessionCloudState(session.id, stateIndex()),
    })),
  );
  const cloudReady = computed(() => sessions().filter((session) => session.state === "synced").length);

  const providerOptions = computed(() => {
    const names = providers();
    const selected = selectedProvider();
    const values = ["all", ...names];
    if (selected !== "all" && !names.includes(selected)) values.push(selected);
    return values.map((value) => ({
      value,
      title: value === "all" ? "All sources" : value,
    }));
  });
  const stateOptions = LIBRARY_STATES.map((item) => ({ value: item.value, title: item.label }));
  const sortOptions = LIBRARY_SORTS.map((item) => ({ value: item.value, title: item.label }));
  const workspaceOptions = computed(() => [
    { value: "all", title: "All workspaces" },
    ...workspaces().map((item) => ({ value: item.key, title: item.label })),
  ]);

  const filteredWorkspaces = computed(() =>
    filterWorkspaceFacets(workspaces(), workspaceFilter()),
  );
  const workspaceWindow = computed(() =>
    pageWindow(filteredWorkspaces(), workspacePage(), WORKSPACE_PAGE_SIZE),
  );

  const selectedWorkspaceLabel = computed(
    () => workspaces().find((item) => item.key === selectedWorkspace())?.label,
  );
  const filterChips = computed(() =>
    activeFilterChips({
      workspace: selectedWorkspace(),
      workspaceLabel: selectedWorkspaceLabel(),
      provider: selectedProvider(),
      state: state(),
      query: query(),
    }),
  );

  function submitSearch() {
    page.set(0);
    query.set(draftQuery());
  }

  function clearFilter(key: LibraryFilterChipKey) {
    if (key === "workspace") {
      page.set(0);
      setRouteSelection("all", selectedProvider());
    } else if (key === "provider") {
      page.set(0);
      setRouteSelection(selectedWorkspace(), "all");
    } else if (key === "state") {
      state.set("active");
      page.set(0);
    } else {
      draftQuery.set("");
      query.set("");
      page.set(0);
    }
  }

  function clearAllFilters() {
    state.set("active");
    draftQuery.set("");
    query.set("");
    page.set(0);
    setRouteSelection("all", "all");
  }

  async function restoreRow(session: Session) {
    if (restoringId() !== null) return;
    restoringId.set(session.id);
    try {
      await restoreLibrarySessions([session.id]);
      toast.success(`Restored ${session.title}`);
      pageResource.refetch();
    } catch (error) {
      toast.error(error instanceof Error && error.message ? error.message : "Restore failed");
    } finally {
      restoringId.set(null);
    }
  }

  const wide = () => windowSize().width >= 1280;

  return (
    <PageScroll testID="library-screen">
      <View class="mx-auto w-full max-w-[1500px]">
        <View
          testID="library-panel"
          class="grid grid-cols-1 overflow-hidden border border-rule bg-card xl:grid-cols-[240px_minmax(0,1fr)]"
          style={wide() ? { height: Math.max(520, windowSize().height - 80) } : undefined}
        >
          <View class="hidden min-h-0 min-w-0 flex-col border-r border-rule xl:flex">
            <PanelHeader
              icon="FolderGit2"
              title="Workspaces"
              meta={
                filteredWorkspaces().length === workspaces().length
                  ? String(workspaces().length)
                  : `${filteredWorkspaces().length}/${workspaces().length}`
              }
            />
            <View class="border-b border-rule p-2">
              <TextInput
                value={workspaceFilter()}
                onChange={(value) => {
                  workspaceFilter.set(value);
                  workspacePage.set(0);
                }}
                placeholder="Filter workspaces"
                accessibilityLabel="Filter workspaces"
                class="h-7 text-xs"
              />
            </View>
            <ScrollArea class="min-h-0 flex-1" contentClass="p-2">
              <View class="gap-0.5">
                <View
                  role="button"
                  accessibilityLabel="All sessions"
                  accessibilityState={{ selected: selectedWorkspace() === "all" }}
                  onPress={() => chooseWorkspace("all")}
                  class={cn(
                    "h-8 flex-row items-center gap-2 rounded-md px-2 transition-colors active:opacity-80",
                    selectedWorkspace() === "all"
                      ? "bg-surface text-ink"
                      : "text-muted hover:bg-surface hover:text-ink",
                  )}
                >
                  <Icon
                    name="FileStack"
                    size={14}
                    tone={selectedWorkspace() === "all" ? "ink" : "muted"}
                  />
                  <Text class="min-w-0 flex-1 shrink truncate text-xs">All sessions</Text>
                  <Text class="ml-auto shrink-0 font-mono text-[11px] tabular-nums">
                    {total()}
                  </Text>
                </View>
                <Each of={workspaceWindow().items} key={(item) => item.key}>
                  {(item) => (
                    <View
                      testID={`workspace-${item().key}`}
                      role="button"
                      accessibilityLabel={item().label}
                      accessibilityState={{ selected: selectedWorkspace() === item().key }}
                      onPress={() => chooseWorkspace(item().key)}
                      class={cn(
                        "h-8 flex-row items-center gap-2 rounded-md px-2 transition-colors active:opacity-80",
                        selectedWorkspace() === item().key
                          ? "bg-surface text-ink"
                          : "text-muted hover:bg-surface hover:text-ink",
                      )}
                    >
                      <Icon
                        name="FolderGit2"
                        size={14}
                        tone={selectedWorkspace() === item().key ? "ink" : "muted"}
                      />
                      <Text
                        class="min-w-0 flex-1 shrink truncate text-xs"
                        tooltip={tooltipBubble(item().label)}
                      >
                        {item().label}
                      </Text>
                      <Text class="ml-auto shrink-0 font-mono text-[11px] tabular-nums">
                        {item().count}
                      </Text>
                    </View>
                  )}
                </Each>
                <If when={workspaceWindow().items.length === 0}>
                  <Text class="px-2 py-4 text-xs text-muted">No workspace matches.</Text>
                </If>
              </View>
            </ScrollArea>
            <If when={workspaceWindow().pageCount > 1}>
              <View class="flex-row items-center justify-between border-t border-rule px-2 py-1.5">
                <Button
                  size="icon"
                  variant="ghost"
                  class="h-7 w-7"
                  accessibilityLabel="Previous workspace page"
                  disabled={workspaceWindow().page === 0}
                  onPress={() => workspacePage.set(workspaceWindow().page - 1)}
                >
                  <Icon name="ChevronLeft" size={14} tone="ink" />
                </Button>
                <Text class="font-mono text-[11px] tabular-nums text-muted">
                  {`${workspaceWindow().page + 1} / ${workspaceWindow().pageCount}`}
                </Text>
                <Button
                  size="icon"
                  variant="ghost"
                  class="h-7 w-7"
                  accessibilityLabel="Next workspace page"
                  disabled={workspaceWindow().page >= workspaceWindow().pageCount - 1}
                  onPress={() => workspacePage.set(workspaceWindow().page + 1)}
                >
                  <Icon name="ChevronRight" size={14} tone="ink" />
                </Button>
              </View>
            </If>
          </View>

          <View class="flex min-h-0 min-w-0 flex-col">
            <View class="shrink-0 border-b border-rule">
              <View class="flex-row flex-wrap items-center gap-2 px-4 py-2.5">
                <View class="flex min-w-[200px] flex-1 flex-row items-center gap-1.5">
                  <View class="relative min-w-0 flex-1">
                    <TextInput
                      value={draftQuery()}
                      onChange={draftQuery.set}
                      onSubmit={() => submitSearch()}
                      placeholder="Search titles and workspaces"
                      accessibilityLabel="Search titles and workspaces"
                      testID="library-search"
                      class="pl-8"
                    />
                    <View class="pointer-events-none absolute left-2.5 top-0 z-10 h-8 flex-row items-center">
                      <Icon name="Search" size={14} tone="muted" />
                    </View>
                  </View>
                  <Button
                    variant="primary"
                    size="icon"
                    accessibilityLabel="Search"
                    onPress={submitSearch}
                  >
                    <Icon name="Search" size={14} tone="accent-ink" />
                  </Button>
                </View>
                <Select
                  value={selectedProvider()}
                  options={providerOptions()}
                  onChange={(value) => chooseProvider(value ?? "all")}
                  accessibilityLabel="Provider"
                  testID="library-provider"
                  class="w-32"
                />
                <Select
                  value={state()}
                  options={stateOptions}
                  onChange={(value) => {
                    state.set(stateFromParam(value));
                    page.set(0);
                  }}
                  accessibilityLabel="Library state"
                  testID="library-state"
                  class="w-32"
                />
                <Select
                  value={selectedWorkspace()}
                  options={workspaceOptions()}
                  onChange={(value) => chooseWorkspace(value ?? "all")}
                  accessibilityLabel="Workspace"
                  testID="library-workspace"
                  class="w-40 xl:hidden"
                />
                <Select
                  value={sort()}
                  options={sortOptions}
                  onChange={(value) => {
                    const next: LibrarySort =
                      value === "title" || value === "records" || value === "tokens"
                        ? value
                        : "recent";
                    sort.set(next);
                    page.set(0);
                  }}
                  accessibilityLabel="Sort sessions"
                  testID="library-sort"
                  class="w-28"
                />
              </View>

              <View class="flex-row flex-wrap items-center gap-x-4 gap-y-1.5 border-t border-rule bg-surface/50 px-4 py-2">
                <SummaryStat label="sessions" value={String(total())} />
                <SummaryStat label="workspaces" value={String(workspaces().length)} />
                <SummaryStat label="sources" value={String(providers().length)} />
                <View class="flex-row items-center gap-1">
                  <Icon name="Bot" size={14} tone="muted" />
                  <SummaryStat label="in cloud" value={String(cloudReady())} />
                </View>
                <If when={filterChips().length > 0}>
                  <View class="flex-row flex-wrap items-center gap-1.5">
                    <Each of={filterChips()} key={(chip) => chip.key}>
                      {(chip) => (
                        <View
                          role="button"
                          accessibilityLabel={`Remove filter ${chip().label}`}
                          onPress={() => clearFilter(chip().key)}
                          class="h-6 flex-row items-center gap-1 rounded-sm border border-rule bg-card px-1.5 hover:border-ink/30 hover:text-ink active:opacity-70"
                        >
                          <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-muted">
                            {chip().label}
                          </Text>
                          <Icon name="X" size={12} tone="muted" />
                        </View>
                      )}
                    </Each>
                  </View>
                </If>
              </View>
            </View>

            <If when={showLoading()}>
              <View class="p-4">
                <Skeleton class="h-96 w-full" />
              </View>
            </If>

            <If when={showError()}>
              <EmptyState
                icon="FileStack"
                title="Could not load sessions"
                description="The session list could not be read from the local archive."
                action={
                  <Button size="sm" variant="outline" onPress={pageResource.refetch}>
                    <Text class="text-xs font-medium">Retry</Text>
                  </Button>
                }
              />
            </If>

            <If when={rawPage()}>
              <View class="flex min-h-0 flex-1 flex-col">
                <If
                  when={wide()}
                  else={
                    <View class="min-h-0 flex-1">
                      <LibraryRows
                        sessions={sessions()}
                        query={query()}
                        state={state()}
                        hasFilters={filterChips().length > 0}
                        onClearFilters={clearAllFilters}
                        onRestore={restoreRow}
                        restoringId={restoringId()}
                      />
                    </View>
                  }
                >
                  <ScrollArea class="min-h-0 flex-1" contentClass="grow">
                    <LibraryRows
                      sessions={sessions()}
                      query={query()}
                      state={state()}
                      hasFilters={filterChips().length > 0}
                      onClearFilters={clearAllFilters}
                      onRestore={restoreRow}
                      restoringId={restoringId()}
                    />
                  </ScrollArea>
                </If>

                <If when={total() > SESSION_PAGE_SIZE}>
                  <View class="flex-row items-center justify-between gap-3 border-t border-rule px-4 py-2.5">
                    <Text class="font-mono text-[11px] tabular-nums text-muted">
                      {`${currentPage() + 1} / ${pageCount()} (${total()} sessions, ${SESSION_PAGE_SIZE} per page)`}
                    </Text>
                    <View class="flex-row gap-1.5">
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={currentPage() === 0}
                        onPress={() => page.set(currentPage() - 1)}
                      >
                        <Text class="text-xs font-medium">Previous</Text>
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={currentPage() >= pageCount() - 1}
                        onPress={() => page.set(currentPage() + 1)}
                      >
                        <Text class="text-xs font-medium">Next</Text>
                      </Button>
                    </View>
                  </View>
                </If>
              </View>
            </If>
          </View>
        </View>
      </View>
    </PageScroll>
  );
}
