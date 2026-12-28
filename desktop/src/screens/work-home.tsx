import { computed, resource, Text, View } from "nsh";
import { desk, interrupt } from "../app/attention-state";
import { focusThread } from "../app/attention-controller";
import { navigate } from "../app/router";
import { SidebarToggle } from "../app/toolbar";
import { requestNewThread, threadRefreshVersion } from "../app/thread-state";
import { listThreads, type ThreadSummary } from "../lib/thread";
import { cn } from "../lib/utils";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { ScrollArea } from "../ui/scroll";

function ThreadCard(props: { thread: ThreadSummary; testID: string; recent?: boolean }) {
  const thread = () => props.thread;
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={thread().title}
      onPress={() => focusThread(thread().id)}
      class={cn(
        "min-w-0 flex-row items-center gap-3 rounded-lg border border-rule bg-card px-3 py-2.5 hover:bg-surface active:opacity-85",
        props.recent && "rounded-none border-x-0 border-t-0 border-b-rule px-1.5 bg-transparent",
      )}
    >
      <View class="min-w-0 flex-1 gap-0.5">
        <Text class="truncate text-[13px] font-medium text-ink">{thread().title || "Untitled Thread"}</Text>
        <Text class="truncate text-[11px] text-muted">
          {thread().project?.trim() || thread().workspace_key?.trim() || "No project"}
          {thread().active_run?.status === "running" ? " · working" : ""}
        </Text>
      </View>
      <Icon name={thread().active_run?.status === "running" ? "LoaderCircle" : "ChevronRight"} size={13} tone="muted" />
    </View>
  );
}

/** Focused chooser shown at /home; work structure lives in the persistent Navigator. */
export function WorkHome() {
  const activeResource = resource(
    () => threadRefreshVersion(),
    async () => {
      try {
        const page = await listThreads({ active: true, offset: 0, limit: 6 });
        return page.threads ?? [];
      } catch {
        return [] as ThreadSummary[];
      }
    },
  );
  const recentResource = resource(
    () => threadRefreshVersion(),
    async () => {
      try {
        const page = await listThreads({ active: false, offset: 0, limit: 8 });
        return page.threads ?? [];
      } catch {
        return [] as ThreadSummary[];
      }
    },
  );
  const active = computed(() => activeResource() ?? []);
  const recent = computed(() => recentResource() ?? []);
  const needs = computed(() =>
    desk().requests.filter(request => desk().policies[request.thread] !== "quiet"),
  );
  const working = computed(() =>
    desk().activities.filter(activity => !activity.parent && ["running", "waiting"].includes(activity.state)),
  );

  return (
    <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="home-screen">
      <View class="h-12 shrink-0 flex-row items-center gap-3 border-b border-rule px-5">
        <SidebarToggle />
        <Text class="min-w-0 flex-1 truncate text-[13px] font-semibold text-ink">Work</Text>
        <Button variant="outline" size="sm" testID="home-inbox" onPress={() => interrupt({ name: "inbox" })}>
          <Text class="text-[12px]">Inbox{needs().length > 0 ? ` · ${needs().length}` : ""}</Text>
        </Button>
        <Button variant="primary" size="sm" testID="home-new-thread" onPress={requestNewThread}>
          <Icon name="Plus" size={12} tone="accent-ink" />
          <Text class="text-[12px]">New work</Text>
        </Button>
      </View>
      <ScrollArea class="min-h-0 flex-1" contentClass="gap-7 px-6 py-6" testID="home-scroll">
        <View class="gap-2">
          <Text class="text-[22px] font-semibold leading-8 text-ink">Pick up where you left off</Text>
          <Text class="max-w-[620px] text-[13px] leading-5 text-muted">
            One foreground at a time. Background agents and checks stay out of the way until you choose to look.
          </Text>
        </View>

        <If when={needs().length > 0}>
          <View testID="home-needs" class="gap-1.5">
            <Text class="text-[11px] font-medium uppercase tracking-[0.09em] text-muted">Needs you</Text>
            <View class="rounded-lg border border-rule bg-card">
              <Each of={needs().slice(0, 5)} key={(request) => request.id}>
                {(request) => (
                  <View
                    testID={`home-needs-${request().id}`}
                    role="button"
                    accessibilityLabel={request().question}
                    onPress={() => interrupt({ name: "inbox" }, request().activity)}
                    class="min-h-[42px] flex-row items-center gap-2.5 border-b border-rule px-3 py-2 last:border-b-0 hover:bg-surface"
                  >
                    <View class="h-1.5 w-1.5 rounded-full bg-warn" />
                    <Text class="min-w-0 flex-1 truncate text-[12px] text-ink">{request().question}</Text>
                    <Icon name="ChevronRight" size={12} tone="muted" />
                  </View>
                )}
              </Each>
            </View>
          </View>
        </If>

        <View class="gap-2.5">
          <Text class="text-[11px] font-medium uppercase tracking-[0.09em] text-muted">In progress</Text>
          <If when={active().length === 0}>
            <View testID="home-shelf-empty" class="rounded-lg border border-rule bg-surface px-4 py-5">
              <Text class="text-[12px] text-muted">No active work. Start a Thread or pick one from the navigator.</Text>
            </View>
          </If>
          <View testID="home-shelf" class="grid grid-cols-1 gap-2 lg:grid-cols-2">
            <Each of={active()} key={(thread) => thread.id}>
              {(thread) => <ThreadCard thread={thread()} testID={`home-thread-${thread().id}`} />}
            </Each>
          </View>
        </View>

        <If when={working().length > 0}>
          <View testID="home-working" class="gap-1.5">
            <Text class="text-[11px] font-medium uppercase tracking-[0.09em] text-muted">Quietly working</Text>
            <View class="rounded-lg border border-rule bg-surface px-3 py-2">
              <Each of={working().slice(0, 6)} key={(activity) => activity.id}>
                {(activity) => (
                  <Text class="py-0.5 text-[12px] text-muted">
                    {activity().title}
                    {activity().participant ? ` · ${activity().participant}` : ""}
                  </Text>
                )}
              </Each>
            </View>
          </View>
        </If>

        <View class="gap-2">
          <View class="flex-row items-center justify-between">
            <Text class="text-[11px] font-medium uppercase tracking-[0.09em] text-muted">Recent work</Text>
            <View role="button" accessibilityLabel="Open history" onPress={() => navigate({ name: "threads" })}>
              <Text class="text-[11px] text-muted">History</Text>
            </View>
          </View>
          <View testID="home-recent" class="rounded-lg border border-rule bg-card">
            <If when={recent().length === 0}>
              <Text class="px-3 py-4 text-[12px] text-muted">Your recent Threads will appear here.</Text>
            </If>
            <Each of={recent()} key={(thread) => thread.id}>
              {(thread) => <ThreadCard thread={thread()} testID={`home-recent-${thread().id}`} recent />}
            </Each>
          </View>
        </View>
      </ScrollArea>
    </View>
  );
}
