import type { InputRef, ViewRef } from "nsh";
import {
  computed,
  effect,
  keymap,
  linkedSignal,
  resource,
  signal,
  Text,
  untracked,
  View,
  windowSize,
} from "nsh";
import { ContextMenu, MenuItem, MenuSeparator, ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { cloudState, refreshVersion } from "../app/cloud-state";
import {
  applyLibraryFilters,
  libraryDraftQuery,
  libraryFacets,
  libraryFocusedRowId,
  libraryQuery,
  libraryRestoringId,
  librarySearchFocusRequest,
  librarySelectedId,
  librarySort,
  libraryStateFilter,
  publishLibraryPage,
} from "../app/library-state";
import { navigate, replaceRoute, route } from "../app/router";
import { paletteOpen, sidebarOpen } from "../app/shell-state";
import { SyncStatus } from "../app/sync-status";
import { SidebarToggle } from "../app/toolbar";
import { copyText } from "../console/clipboard";
import { errorTextOr } from "../console/common";
import {
  LIBRARY_NAV_STATES,
  LIBRARY_SORTS,
  SESSION_PAGE_SIZE,
  activeFilterChips,
  clampPage,
  emptyLibraryCopy,
  libraryOffset,
  libraryQueryFromKey,
  libraryQueryKey,
  normalizeProviderParam,
  normalizeWorkspaceParam,
  pageCountFor,
  providerKeys,
  stateFromParam,
  workspaceFacets,
  type LibraryFilterChipKey,
  type LibrarySort,
} from "../console/library-model";
import { offloadLocalCopy, restoreLibrarySession } from "../console/session-actions";
import { offloadedNotice } from "../console/session-model";
import { getSessionPage, type SessionStateFilter } from "../lib/sivtr";
import { cloudStateIndex, sessionCloudState } from "../lib/session-state";
import type { Session } from "../lib/types";
import { cn, workspaceLabel } from "../lib/utils";
import { Button, IconButton } from "../ui/button";
import { ConfirmDialog } from "../ui/dialog";
import { EmptyState, Skeleton } from "../ui/empty-state";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";
import { Select } from "../ui/select";
import { SessionRow } from "../ui/session-row";
import { toast } from "../ui/toast";
import { SessionReader } from "./session";

function ContextMenuItem(props: {
  label: string;
  onSelect: () => void;
  danger?: boolean;
}) {
  return (
    <MenuItem
      onSelect={props.onSelect}
      destructive={props.danger === true}
      class="h-8 flex-row items-center gap-2 rounded-md px-2.5 hover:bg-selection focus:bg-selection active:opacity-80"
    >
      <Text class={cn("text-[13px]", props.danger ? "text-danger" : "text-ink")}>
        {props.label}
      </Text>
    </MenuItem>
  );
}

function MenuDivider() {
  return <MenuSeparator class="mx-1 my-1 h-px bg-rule" />;
}

function menuItemsFor(
  session: Session,
  actions: {
    onOpen: () => void;
    onOpenStudio: () => void;
    onCopyId: () => void;
    onCopyPath: () => void;
    onRestore: () => void;
    onOffload: () => void;
  },
) {
  const items = [
    <ContextMenuItem label="Open" onSelect={actions.onOpen} />,
    <ContextMenuItem label="Open in Studio" onSelect={actions.onOpenStudio} />,
    <MenuDivider />,
    <ContextMenuItem label="Copy session ID" onSelect={actions.onCopyId} />,
    <ContextMenuItem label="Copy source path" onSelect={actions.onCopyPath} />,
  ];
  if (session.libraryState !== "active") {
    items.push(<MenuDivider />, <ContextMenuItem label="Restore" onSelect={actions.onRestore} />);
  }
  items.push(
    <MenuDivider />,
    <ContextMenuItem label="Remove local copy" danger onSelect={actions.onOffload} />,
  );
  return items;
}

function stateTitle(state: SessionStateFilter): string {
  return LIBRARY_NAV_STATES.find((item) => item.value === state)?.label ?? "All sessions";
}

export function LibraryScreen() {
  let searchInput: InputRef | undefined;
  const rowRefs = new Map<string, ViewRef>();
  let handledFocusRequest = 0;
  const offloadTarget = signal<Session | null>(null);
  const offloadPending = signal(false);
  const listWidth = signal(320);

  const wide = () => windowSize().width >= 900;
  const sidebarVisible = () => wide() && sidebarOpen();
  const masterDetail = () => windowSize().width >= 1100;

  const routeSelection = computed(() => {
    const current = route();
    if (current.name === "library") {
      return {
        workspace: normalizeWorkspaceParam(current.workspace),
        provider: normalizeProviderParam(current.provider),
      };
    }
    return { workspace: "all", provider: "all" };
  });
  const selectedWorkspace = computed(() => routeSelection().workspace);
  const selectedProvider = computed(() => routeSelection().provider);

  // Any route-level workspace/provider or filter change starts again on the
  // first page; paging afterwards stays explicit.
  const page = linkedSignal(() => {
    selectedWorkspace();
    selectedProvider();
    libraryStateFilter();
    librarySort();
    libraryQuery();
    return 0;
  });

  const queryKey = computed(() =>
    libraryQueryKey({
      query: libraryQuery(),
      workspace: selectedWorkspace(),
      provider: selectedProvider(),
      state: libraryStateFilter(),
      sort: librarySort(),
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
    if (untracked(() => queryKey()) === key) publishLibraryPage(result);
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

  const workspaces = computed(() => workspaceFacets(libraryFacets().workspaces));
  const providers = computed(() => providerKeys(libraryFacets().providers));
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
  const selectedId = computed(() => {
    const explicit = librarySelectedId();
    const list = sessions();
    if (explicit && list.some((session) => session.id === explicit)) return explicit;
    return list[0]?.id ?? null;
  });

  const providerOptions = computed(() => {
    const names = providers();
    const selected = selectedProvider();
    const values = ["all", ...names];
    if (selected !== "all" && !names.includes(selected)) values.push(selected);
    return values.map((value) => ({
      value,
      title: value === "all" ? "All providers" : value,
    }));
  });
  const workspaceOptions = computed(() => {
    const items = workspaces();
    const selected = selectedWorkspace();
    const options = [
      { value: "all", title: "All workspaces" },
      ...items.map((item) => ({ value: item.key, title: item.label })),
    ];
    if (selected !== "all" && !items.some((item) => item.key === selected)) {
      options.push({ value: selected, title: workspaceLabel(selected) });
    }
    return options;
  });
  const stateOptions = LIBRARY_NAV_STATES.map((item) => ({
    value: item.value,
    title: item.label,
  }));
  const sortOptions = LIBRARY_SORTS.map((item) => ({ value: item.value, title: item.label }));

  const filterChips = computed(() =>
    activeFilterChips({
      workspace: selectedWorkspace(),
      workspaceLabel: workspaces().find((item) => item.key === selectedWorkspace())?.label,
      provider: selectedProvider(),
      state: libraryStateFilter(),
      query: libraryQuery(),
    }),
  );
  const emptyCopy = computed(() =>
    emptyLibraryCopy({
      query: libraryQuery(),
      state: libraryStateFilter(),
      hasFilters: filterChips().length > 0,
    }),
  );

  function chooseWorkspace(key: string) {
    applyLibraryFilters({
      workspace: key === "all" ? "all" : normalizeWorkspaceParam(key),
    });
  }

  function chooseProvider(key: string) {
    applyLibraryFilters({ provider: normalizeProviderParam(key) });
  }

  function submitSearch() {
    libraryFocusedRowId.set(null);
    libraryQuery.set(libraryDraftQuery());
  }

  function clearFilter(key: LibraryFilterChipKey) {
    libraryFocusedRowId.set(null);
    if (key === "workspace") {
      applyLibraryFilters({ workspace: "all" });
    } else if (key === "provider") {
      applyLibraryFilters({ provider: "all" });
    } else if (key === "state") {
      libraryStateFilter.set("active");
    } else {
      libraryDraftQuery.set("");
      libraryQuery.set("");
    }
  }

  function clearAllFilters() {
    libraryFocusedRowId.set(null);
    libraryStateFilter.set("active");
    libraryDraftQuery.set("");
    libraryQuery.set("");
    const target = { name: "library" as const };
    if (route().name === "library") replaceRoute(target);
    else navigate(target);
  }

  async function restoreRow(session: Session) {
    if (libraryRestoringId() !== null) return;
    libraryRestoringId.set(session.id);
    try {
      await restoreLibrarySession(session);
    } catch (error) {
      toast.error(errorTextOr(error, "Restore failed"));
    } finally {
      libraryRestoringId.set(null);
    }
  }

  async function confirmOffload() {
    const target = offloadTarget();
    if (!target || offloadPending()) return;
    offloadPending.set(true);
    try {
      const freed = await offloadLocalCopy(target);
      if (librarySelectedId() === target.id) librarySelectedId.set(null);
      offloadTarget.set(null);
      toast.success(offloadedNotice(freed));
      refreshVersion.update((version) => version + 1);
    } catch (error) {
      offloadTarget.set(null);
      toast.error(errorTextOr(error, "Offload failed"));
    } finally {
      offloadPending.set(false);
    }
  }

  function focusRow(id: string) {
    libraryFocusedRowId.set(id);
    queueMicrotask(() => rowRefs.get(id)?.focus());
  }

  function activateRow(session: Session, clickCount: number) {
    librarySelectedId.set(session.id);
    if (!masterDetail()) {
      navigate({ name: "session", id: session.id });
      return;
    }
    focusRow(session.id);
    if (clickCount === 0 || clickCount >= 2) {
      navigate({ name: "studio", source: session.id });
    }
  }

  function moveFocusedRow(delta: number) {
    const id = libraryFocusedRowId();
    if (!id || route().name !== "library" || paletteOpen()) return;
    const list = sessions();
    const index = list.findIndex((item) => item.id === id);
    if (index < 0) return;
    const next = list[index + delta];
    if (!next) return;
    librarySelectedId.set(next.id);
    focusRow(next.id);
  }

  // Keyboard selection for the focused Library row (Up/Down move; Enter activates).
  effect(() => {
    const dispose = keymap.bind(
      {
        up: () => moveFocusedRow(-1),
        down: () => moveFocusedRow(1),
      },
      { when: "notEditing" },
    );
    return dispose;
  });

  // Focus the search field when the shortcut or command palette asks for it.
  effect(() => {
    const request = librarySearchFocusRequest();
    if (request === 0 || request === handledFocusRequest) return;
    handledFocusRequest = request;
    queueMicrotask(() => searchInput?.focus());
  });

  function renderListPane() {
    return (
      <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="library-list">
        <View class="shrink-0 flex-row items-center justify-between gap-2 border-b border-rule px-3 py-2">
          <View class="min-w-0 flex-row items-center gap-2">
            <Text class="text-[13px] font-semibold text-ink">
              {stateTitle(libraryStateFilter())}
            </Text>
            <Text class="text-[12px] tabular-nums text-muted">
              {`${total()} ${total() === 1 ? "session" : "sessions"}`}
            </Text>
          </View>
          <If when={filterChips().length > 0}>
            <Button size="sm" variant="ghost" onPress={clearAllFilters}>
              <Text class="text-[12px] font-medium text-muted">Clear filters</Text>
            </Button>
          </If>
        </View>

        <If when={filterChips().length > 0}>
          <View class="shrink-0 flex-row flex-wrap items-center gap-1.5 border-b border-rule px-3 py-1.5">
            <Each of={filterChips()} key={(chip) => chip.key}>
              {(chip) => (
                <View
                  role="button"
                  accessibilityLabel={`Remove filter ${chip().label}`}
                  testID={`filter-chip-${chip().key}`}
                  onPress={() => clearFilter(chip().key)}
                  class="h-6 flex-row items-center gap-1 rounded-full border border-rule bg-surface px-2 hover:border-ink/30 active:opacity-80"
                >
                  <Text class="text-[11px] leading-4 text-muted">{chip().label}</Text>
                  <Icon name="X" size={11} tone="muted" />
                </View>
              )}
            </Each>
          </View>
        </If>

        <If when={showLoading()}>
          <View class="gap-2 p-3">
            <Skeleton class="h-12 w-full" />
            <Skeleton class="h-12 w-full" />
            <Skeleton class="h-12 w-full" />
          </View>
        </If>

        <If when={showError()}>
          <EmptyState
            icon="FileStack"
            title="Could not load sessions"
            description="The session list could not be read from the local archive."
            action={
              <Button size="sm" variant="outline" onPress={pageResource.refetch}>
                <Text class="text-[13px] font-medium">Retry</Text>
              </Button>
            }
          />
        </If>

        <If when={rawPage()}>
          <View class="flex-1 min-h-0 min-w-0 flex-col">
            <If
              when={sessions().length > 0}
              else={
                <EmptyState
                  icon="FileStack"
                  title={emptyCopy().title}
                  description={emptyCopy().description}
                  class="py-12"
                  action={
                    filterChips().length > 0 ? (
                      <Button size="sm" variant="outline" onPress={clearAllFilters}>
                        <Text class="text-[13px] font-medium">Clear filters</Text>
                      </Button>
                    ) : undefined
                  }
                />
              }
            >
              <ScrollArea class="min-h-0 flex-1" contentClass="py-1" testID="library-list-scroll">
                <View role="listbox" accessibilityLabel="Sessions" class="gap-0">
                  <Each of={sessions()} key={(session) => session.id}>
                    {(session) => (
                      <ContextMenu
                        popupClass="min-w-[200px] rounded-lg border border-rule bg-popover p-1 shadow-overlay"
                        offset={4}
                        onOpenChange={(event) => {
                          if (event.open) libraryFocusedRowId.set(null);
                        }}
                        trigger={
                          <SessionRow
                            session={session()}
                            selected={selectedId() === session().id}
                            onPress={(event) => activateRow(session(), event.clickCount)}
                            onFocus={() => libraryFocusedRowId.set(session().id)}
                            onBlur={() => {
                              if (libraryFocusedRowId() === session().id) {
                                libraryFocusedRowId.set(null);
                              }
                            }}
                            testID={`library-session-${session().id}`}
                            rowRef={(node) => {
                              rowRefs.set(session().id, node);
                            }}
                          />
                        }
                      >
                        {menuItemsFor(session(), {
                          onOpen: () => navigate({ name: "session", id: session().id }),
                          onOpenStudio: () =>
                            navigate({ name: "studio", source: session().id }),
                          onCopyId: () => {
                            void copyText(session().id, "Session ID copied");
                          },
                          onCopyPath: () => {
                            void copyText(session().sourcePath, "Source path copied");
                          },
                          onRestore: () => {
                            void restoreRow(session());
                          },
                          onOffload: () => {
                            libraryFocusedRowId.set(null);
                            offloadTarget.set(session());
                          },
                        })}
                      </ContextMenu>
                    )}
                  </Each>
                </View>
              </ScrollArea>
            </If>

            <If when={total() > SESSION_PAGE_SIZE}>
              <View class="shrink-0 flex-row items-center justify-between gap-3 border-t border-rule px-3 py-2">
                <Text class="text-[11px] tabular-nums text-muted">
                  {`${currentPage() + 1} / ${pageCount()} · ${total()} sessions`}
                </Text>
                <View class="flex-row gap-1.5">
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={currentPage() === 0}
                    onPress={() => page.set(currentPage() - 1)}
                  >
                    <Text class="text-[13px] font-medium">Previous</Text>
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={currentPage() >= pageCount() - 1}
                    onPress={() => page.set(currentPage() + 1)}
                  >
                    <Text class="text-[13px] font-medium">Next</Text>
                  </Button>
                </View>
              </View>
            </If>
          </View>
        </If>
      </View>
    );
  }

  return (
    <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="library-screen">
      <View class="h-12 shrink-0 flex-row items-center gap-2 border-b border-rule bg-background px-3">
        <If when={wide()}>
          <SidebarToggle />
        </If>
        <If when={!wide()}>
          <Text class="shrink-0 text-[13px] font-semibold text-ink">Library</Text>
        </If>
        <View class="relative min-w-0 max-w-[380px] flex-1">
          <TextInput
            ref={(node) => {
              searchInput = node;
            }}
            value={libraryDraftQuery()}
            onChange={libraryDraftQuery.set}
            onSubmit={() => submitSearch()}
            placeholder="Search sessions"
            accessibilityLabel="Search sessions"
            testID="library-search"
            class="pl-8 pr-8"
          />
          <View class="pointer-events-none absolute left-2.5 top-0 h-8 flex-row items-center">
            <Icon name="Search" size={14} tone="muted" />
          </View>
          <If when={libraryDraftQuery().length > 0 || libraryQuery().length > 0}>
            <View class="absolute right-1 top-0 h-8 flex-row items-center">
              <IconButton
                icon="X"
                label="Clear search"
                variant="ghost"
                class="h-6 w-6"
                iconSize={12}
                testID="library-search-clear"
                onPress={() => {
                  libraryDraftQuery.set("");
                  libraryQuery.set("");
                }}
              />
            </View>
          </If>
        </View>

        <If when={wide() && !sidebarVisible()}>
          <Select
            value={libraryStateFilter()}
            options={stateOptions}
            onChange={(value) => {
              libraryFocusedRowId.set(null);
              libraryStateFilter.set(stateFromParam(value));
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
            class="w-40"
          />
          <Select
            value={selectedProvider()}
            options={providerOptions()}
            onChange={(value) => chooseProvider(value ?? "all")}
            accessibilityLabel="Provider"
            testID="library-provider"
            class="w-32"
          />
        </If>

        <If when={wide()}>
          <Select
            value={librarySort()}
            options={sortOptions}
            onChange={(value) => {
              const next: LibrarySort =
                value === "title" || value === "records" || value === "tokens"
                  ? value
                  : "recent";
              librarySort.set(next);
            }}
            accessibilityLabel="Sort sessions"
            testID="library-sort"
            class="w-28"
          />
        </If>

        <View class="flex-1" />
        <SyncStatus />
      </View>

      <If when={!wide()}>
        <ScrollArea
          horizontal
          class="h-10 shrink-0 border-b border-rule bg-background"
          contentClass="h-10 flex-row items-center gap-2 px-3"
        >
          <Select
            value={libraryStateFilter()}
            options={stateOptions}
            onChange={(value) => {
              libraryFocusedRowId.set(null);
              libraryStateFilter.set(stateFromParam(value));
            }}
            accessibilityLabel="Library state"
            testID="library-state"
            class="w-32 shrink-0"
          />
          <Select
            value={selectedWorkspace()}
            options={workspaceOptions()}
            onChange={(value) => chooseWorkspace(value ?? "all")}
            accessibilityLabel="Workspace"
            testID="library-workspace"
            class="w-40 shrink-0"
          />
          <Select
            value={selectedProvider()}
            options={providerOptions()}
            onChange={(value) => chooseProvider(value ?? "all")}
            accessibilityLabel="Provider"
            testID="library-provider"
            class="w-32 shrink-0"
          />
          <Select
            value={librarySort()}
            options={sortOptions}
            onChange={(value) => {
              const next: LibrarySort =
                value === "title" || value === "records" || value === "tokens"
                  ? value
                  : "recent";
              librarySort.set(next);
            }}
            accessibilityLabel="Sort sessions"
            testID="library-sort"
            class="w-28 shrink-0"
          />
        </ScrollArea>
      </If>

      <If
        when={masterDetail()}
        else={<View class="flex-1 min-h-0 min-w-0">{renderListPane()}</View>}
      >
        <ResizablePanelGroup
          axis="horizontal"
          class="flex-1 min-h-0 min-w-0"
          handleClass="bg-rule"
          handleThumbClass="h-5 w-[3px] rounded-full bg-muted opacity-0 group-hover:opacity-40 transition"
          handleAccessibilityLabel="Resize session list"
        >
          <ResizablePanel
            size={listWidth()}
            minSize={260}
            maxSize={460}
            onResize={({ size }) => listWidth.set(size)}
          >
            {renderListPane()}
          </ResizablePanel>
          <ResizablePanel minSize={360}>
            <View class="flex-1 min-h-0 min-w-0 bg-background">
              <If
                when={selectedId()}
                else={
                  <EmptyState
                    icon="MessageSquare"
                    title="Select a session"
                    description="Choose a session from the list to read its conversation, provenance and sharing details."
                    class="py-16"
                  />
                }
              >
                {(id) => <SessionReader id={id()} variant="pane" />}
              </If>
            </View>
          </ResizablePanel>
        </ResizablePanelGroup>
      </If>

      <ConfirmDialog
        open={offloadTarget() !== null}
        onOpenChange={(open) => {
          if (!open && offloadPending()) return;
          if (!open) offloadTarget.set(null);
        }}
        title="Remove local copy?"
        description="This removes the session from the local archive. The native agent file and the encrypted cloud copy stay."
        confirmLabel="Remove local copy"
        pendingLabel="Removing…"
        destructive
        pending={offloadPending()}
        onConfirm={() => {
          void confirmOffload();
        }}
      />
    </View>
  );
}
