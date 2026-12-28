import { computed, resource, signal, Text, View } from "nsh";
import { desk, interrupt } from "../app/attention-state";
import { focusThread, peek } from "../app/attention-controller";
import { currentThreadId, navigate, route } from "../app/router";
import { openPalette } from "../app/shell-state";
import { requestNewThread, threadRefreshVersion } from "../app/thread-state";
import { listThreads, type ThreadSummary } from "../lib/thread";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";

type ProjectGroup = {
  key: string;
  label: string;
  threads: ThreadSummary[];
};

function projectKey(thread: ThreadSummary): string {
  return thread.workspace_key?.trim() || thread.project?.trim() || "none";
}

function projectLabel(thread: ThreadSummary): string {
  return thread.project?.trim() || thread.workspace_key?.trim() || "No project";
}

function SidebarRow(props: {
  label: string;
  testID?: string;
  icon?: IconName;
  selected?: boolean;
  count?: number;
  meta?: string;
  dot?: string;
  onPress: () => void;
}) {
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={props.label}
      accessibilityState={{ selected: Boolean(props.selected) }}
      onPress={props.onPress}
      class={cn(
        "h-[30px] shrink-0 flex-row items-center gap-2 rounded-md px-2 active:opacity-80",
        props.selected
          ? "bg-selection text-ink"
          : "text-sidebar-foreground/80 hover:bg-sidebar-accent hover:text-ink",
      )}
    >
      <If when={Boolean(props.dot)}>
        <View class={cn("h-1.5 w-1.5 shrink-0 rounded-full", props.dot)} />
      </If>
      <If when={Boolean(props.icon) && !props.dot}>
        <Icon name={props.icon ?? "Activity"} size={14} tone={props.selected ? "ink" : "muted"} />
      </If>
      <Text class={cn("min-w-0 flex-1 truncate text-[13px]", props.selected && "font-medium text-ink")}>
        {props.label}
      </Text>
      <If when={props.count !== undefined}>
        <Text class="shrink-0 text-[11px] tabular-nums text-muted">{String(props.count)}</Text>
      </If>
      <If when={Boolean(props.meta)}>
        <Text class="shrink-0 text-[11px] text-muted">{props.meta}</Text>
      </If>
    </View>
  );
}

function SectionLabel(props: { children: string; right?: string }) {
  return (
    <View class="flex-row items-center justify-between px-2 pb-1 pt-3">
      <Text class="text-[10px] font-medium uppercase tracking-[0.09em] text-muted">{props.children}</Text>
      <If when={Boolean(props.right)}>
        <Text class="text-[10px] tabular-nums text-muted">{props.right}</Text>
      </If>
    </View>
  );
}

/** Persistent Navigator: Needs you, stable project work tree, quiet Working summary. */
export function WorkSidebar() {
  const query = signal("");
  const collapsedGroups = signal<Record<string, boolean>>({});
  const workingOpen = signal(false);

  const listResource = resource(
    () => `${threadRefreshVersion()}:${query().trim()}`,
    async () => {
      try {
        const page = await listThreads({
          query: query().trim() || undefined,
          offset: 0,
          limit: 200,
        });
        return { threads: page.threads ?? [], error: "" };
      } catch (error) {
        return {
          threads: [] as ThreadSummary[],
          error: error instanceof Error ? error.message : String(error),
        };
      }
    },
  );
  const threads = computed(() => listResource()?.threads ?? []);
  const listError = computed(() => listResource()?.error ?? "");

  const groups = computed<ProjectGroup[]>(() => {
    const byKey = new Map<string, ProjectGroup>();
    for (const thread of threads()) {
      const key = projectKey(thread);
      let group = byKey.get(key);
      if (!group) {
        group = { key, label: projectLabel(thread), threads: [] };
        byKey.set(key, group);
      }
      group.threads.push(thread);
    }
    return [...byKey.values()]
      .sort((left, right) => left.label.localeCompare(right.label))
      .map(group => ({
        ...group,
        threads: [...group.threads].sort(
          (left, right) =>
            Number(Boolean(right.pinned)) - Number(Boolean(left.pinned)) ||
            right.updated_at.localeCompare(left.updated_at),
        ),
      }));
  });

  const activeId = computed(() => currentThreadId() ?? "");
  const activeGroupKey = computed(() => projectKey(threads().find(t => t.id === activeId()) ?? ({ workspace_key: "", project: "" } as ThreadSummary)));
  const needs = computed(() =>
    desk().requests.filter(request => desk().policies[request.thread] !== "quiet"),
  );
  const working = computed(() =>
    desk().activities.filter(activity => !activity.parent && ["running", "waiting"].includes(activity.state)),
  );

  function isCollapsed(key: string): boolean {
    return collapsedGroups()[key] === true && key !== activeGroupKey();
  }
  function toggleGroup(key: string) {
    collapsedGroups.update(current => ({ ...current, [key]: !current[key] }));
  }
  function openNeeds(activity: string) {
    interrupt({ name: "inbox" }, activity);
  }
  function openWorking(activityId: string, threadId: string) {
    focusThread(threadId);
    peek(activityId);
  }

  const navActive = (key: "home" | "threads" | "terminal" | "tasks" | "replica" | "settings" | "inbox") => {
    const current = route();
    if (key === "inbox") return current.name === "inbox";
    if (key === "threads") return current.name === "threads" && !current.threadId;
    return current.name === key;
  };

  return (
    <View
      class="flex-1 min-h-0 min-w-0 flex-col bg-sidebar border-r border-sidebar-border"
      accessibilityLabel="Work navigator"
      role="navigation"
      testID="app-sidebar"
    >
      <View class="h-11 shrink-0 flex-row items-center gap-1 px-2">
        <View
          role="button"
          accessibilityLabel="Open command palette"
          testID="command-palette-trigger"
          class="h-8 min-w-0 flex-1 flex-row items-center gap-2 rounded-md border border-sidebar-border bg-background px-2 hover:bg-sidebar-accent active:opacity-80"
          onPress={() => openPalette()}
        >
          <Text class="min-w-0 flex-1 truncate text-[12px] text-muted">Search work</Text>
        </View>
        <View
          role="button"
          accessibilityLabel="New work"
          testID="new-work"
          class="h-8 w-8 shrink-0 items-center justify-center rounded-md hover:bg-sidebar-accent active:opacity-80"
          onPress={requestNewThread}
        >
          <Icon name="Plus" size={15} tone="ink" />
        </View>
      </View>

      <View class="shrink-0 flex-row items-center gap-1 px-2 pb-1">
        <TextInput
          value={query()}
          onChange={query.set}
          placeholder="Filter work…"
          testID="work-filter"
          class="h-7 flex-1 text-[12px]"
          accessibilityLabel="Filter work"
        />
        <If when={query().length > 0}>
          <View
            testID="work-filter-clear"
            role="button"
            accessibilityLabel="Clear work filter"
            onPress={() => query.set("")}
            class="h-7 w-7 items-center justify-center rounded-md hover:bg-sidebar-accent"
          >
            <Icon name="X" size={12} tone="muted" />
          </View>
        </If>
      </View>

      <ScrollArea class="min-h-0 flex-1" contentClass="px-2 pb-3 gap-0.5">
        <View testID="needs-section" class="shrink-0">
          <View class="flex-row items-center justify-between px-2 pb-1 pt-2">
            <Text class="text-[10px] font-medium uppercase tracking-[0.09em] text-muted">Needs you</Text>
            <View
              testID="nav-inbox"
              role="button"
              accessibilityLabel={`Inbox, ${needs().length} waiting`}
              onPress={() => interrupt({ name: "inbox" })}
              class="flex-row items-center gap-1 rounded px-1.5 py-0.5 hover:bg-sidebar-accent"
            >
              <Text class="text-[11px] tabular-nums text-muted">{needs().length}</Text>
            </View>
          </View>
          <If when={needs().length === 0}>
            <Text class="px-2 py-1 text-[11px] text-muted">Nothing needs you.</Text>
          </If>
          <Each of={needs().slice(0, 4)} key={(request) => request.id}>
            {(request) => (
              <View
                testID={`needs-request-${request().id}`}
                role="button"
                accessibilityLabel={`Needs you: ${request().question}`}
                onPress={() => openNeeds(request().activity)}
                class="min-h-[30px] flex-row items-center gap-2 rounded-md px-2 py-1 hover:bg-sidebar-accent active:opacity-80"
              >
                <View class="h-1.5 w-1.5 shrink-0 rounded-full bg-warn" />
                <Text class="min-w-0 flex-1 truncate text-[12px] text-ink">{request().question}</Text>
              </View>
            )}
          </Each>
        </View>

        <Each of={groups()} key={(group) => group.key}>
          {(group) => (
            <View testID={`project-group-${group().key}`} class="shrink-0">
              <View
                testID={`project-toggle-${group().key}`}
                role="button"
                accessibilityLabel={`Toggle project ${group().label}`}
                accessibilityState={{ expanded: !isCollapsed(group().key) }}
                onPress={() => toggleGroup(group().key)}
                class="h-8 flex-row items-center gap-1.5 px-2 pt-2 active:opacity-70"
              >
                <Icon name={isCollapsed(group().key) ? "ChevronRight" : "ChevronDown"} size={11} tone="muted" />
                <Text class="min-w-0 flex-1 truncate text-[11px] font-medium text-muted">{group().label}</Text>
                <Text class="text-[10px] tabular-nums text-muted">{group().threads.length}</Text>
              </View>
              <If when={!isCollapsed(group().key)}>
                <Each of={group().threads} key={(thread) => thread.id}>
                  {(thread) => {
                    const state = () =>
                      desk().activities.some(a => a.thread === thread().id && ["running", "waiting"].includes(a.state))
                        ? "running"
                        : desk().requests.some(r => r.thread === thread().id && desk().policies[r.thread] !== "quiet")
                          ? "waiting"
                          : thread().active_run?.status === "running"
                            ? "running"
                            : "idle";
                    return (
                      <View
                        testID={`work-thread-${thread().id}`}
                        role="button"
                        accessibilityLabel={thread().title}
                        accessibilityState={{ selected: activeId() === thread().id }}
                        onPress={() => focusThread(thread().id)}
                        class={cn(
                          "h-[30px] flex-row items-center gap-2 rounded-md pl-5 pr-2 active:opacity-80",
                          activeId() === thread().id ? "bg-selection text-ink" : "hover:bg-sidebar-accent",
                        )}
                      >
                        <View
                          class={cn(
                            "h-1.5 w-1.5 shrink-0 rounded-full",
                            state() === "running" ? "bg-verified" : state() === "waiting" ? "bg-warn" : "bg-muted/40",
                          )}
                        />
                        <Text class={cn("min-w-0 flex-1 truncate text-[12px]", activeId() === thread().id ? "font-medium text-ink" : "text-ink/85")}>
                          {thread().title || "Untitled Thread"}
                        </Text>
                      </View>
                    );
                  }}
                </Each>
              </If>
            </View>
          )}
        </Each>
        <If when={Boolean(listError())}>
          <Text class="px-2 py-2 text-[11px] text-danger">{listError()}</Text>
        </If>
        <If when={groups().length === 0 && !listError()}>
          <Text class="px-2 py-2 text-[11px] text-muted">No Threads yet.</Text>
        </If>
      </ScrollArea>

      <View class="shrink-0 border-t border-sidebar-border">
        <View
          testID="working-toggle"
          role="button"
          accessibilityLabel="Toggle working"
          accessibilityState={{ expanded: workingOpen() }}
          onPress={() => workingOpen.update(value => !value)}
          class="h-8 flex-row items-center gap-2 px-3 hover:bg-sidebar-accent active:opacity-80"
        >
          <Icon name={workingOpen() ? "ChevronDown" : "ChevronRight"} size={11} tone="muted" />
          <Text class="min-w-0 flex-1 text-[12px] text-muted">Working</Text>
          <Text class="text-[11px] tabular-nums text-muted">{working().length}</Text>
        </View>
        <If when={workingOpen()}>
          <View testID="working-list" class="max-h-[150px] gap-0.5 px-2 pb-1">
            <If when={working().length === 0}>
              <Text class="px-2 py-1 text-[11px] text-muted">No background work.</Text>
            </If>
            <Each of={working().slice(0, 8)} key={(activity) => activity.id}>
              {(activity) => (
                <View
                  testID={`working-activity-${activity().id}`}
                  role="button"
                  accessibilityLabel={activity().title}
                  onPress={() => openWorking(activity().id, activity().thread)}
                  class="h-[26px] flex-row items-center gap-2 rounded-md px-2 hover:bg-sidebar-accent active:opacity-80"
                >
                  <View class="h-1.5 w-1.5 rounded-full bg-verified" />
                  <Text class="min-w-0 flex-1 truncate text-[11px] text-ink/85">{activity().title}</Text>
                </View>
              )}
            </Each>
          </View>
        </If>
        <View class="gap-0.5 px-1.5 py-1.5">
          <SidebarRow label="History" testID="nav-threads" icon="History" selected={navActive("threads")} onPress={() => navigate({ name: "threads" })} />
          <SidebarRow label="Terminal" testID="nav-terminal" icon="Terminal" selected={navActive("terminal")} onPress={() => navigate({ name: "terminal" })} />
          <SidebarRow label="Tasks" testID="nav-tasks" icon="CheckCircle2" selected={navActive("tasks")} onPress={() => navigate({ name: "tasks" })} />
          <SidebarRow label="Home" testID="nav-home" icon="Focus" selected={navActive("home")} onPress={() => navigate({ name: "home" })} />
          <SidebarRow label="Replica" testID="nav-replica" icon="Cloud" selected={navActive("replica")} onPress={() => navigate({ name: "replica" })} />
          <SidebarRow label="Settings" testID="nav-settings" icon="Settings" selected={navActive("settings")} onPress={() => navigate({ name: "settings" })} />
        </View>
      </View>
    </View>
  );
}
