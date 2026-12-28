import { computed, effect, resource, signal, Text, untracked, View } from 'nsh';
import { desk, deskError, interrupt, refreshDesk, returnStack, returnToFocus } from '../app/attention-state';
import { focusThread } from '../app/attention-controller';
import { route } from '../app/router';
import { requestContinueThread, requestThreadRefresh, streamJobs, threadRefreshVersion, updateRoomDraft } from '../app/thread-state';
import { RouteToolbar } from '../app/toolbar';
import { errorTextOr } from '../console/common';
import { shortHash } from '../console/thread-model';
import { answer, editTask, type Activity, type AttentionRequest, type Task } from '../lib/attention';
import { listThreads, showThread, threadCall, type ThreadSummary } from '../lib/thread';
import { Badge } from '../ui/badge';
import { Button } from '../ui/button';
import { Icon, type IconName } from '../ui/icon';
import { TextInput } from '../ui/input';
import { ScrollArea } from '../ui/scroll';
import { toast } from '../ui/toast';

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, '');
}

function activityIcon(kind: string): IconName {
  switch (kind) {
    case 'agent':
      return 'Bot';
    case 'subagent':
      return 'GitFork';
    case 'terminal':
      return 'Terminal';
    case 'tool':
      return 'Cpu';
    case 'check':
      return 'CheckCircle2';
    default:
      return 'Activity';
  }
}

function activityStateVariant(state: string): 'default' | 'verified' | 'warning' | 'danger' {
  switch (state) {
    case 'failed':
      return 'danger';
    case 'waiting':
    case 'cancelled':
      return 'warning';
    case 'running':
    case 'completed':
      return 'verified';
    default:
      return 'default';
  }
}

function sortedActivities(activities: Activity[]): Activity[] {
  return [...activities].sort((left, right) => (left.seq ?? 0) - (right.seq ?? 0));
}

export function ReturnButton() {
  return <If when={returnStack().length > 0}>
    <Button testID="attention-return" variant="ghost" size="sm" onPress={returnToFocus}>
      <Icon name="Undo2" size={13} tone="muted" />
      <Text class="text-[12px] font-medium">Return to focus</Text>
    </Button>
  </If>;
}

function RequestRow(props: {item: AttentionRequest; title: string}) {
  const busy = signal(false);
  const expanded = signal(false);
  const permission = () => props.item.kind === 'permission';
  async function choose(option: string) {
    if (busy()) return;
    busy.set(true);
    try {
      await answer(props.item.id, option);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      busy.set(false);
      await refreshDesk();
    }
  }
  return <View testID={`request-${props.item.id}`} class="gap-2 border-b border-rule py-4">
    <View class="flex-row gap-2 items-center">
      <Icon name={permission() ? 'Shield' : 'Activity'} tone="warn" size={15} />
      <Text class="min-w-0 flex-1 truncate text-[12px] text-muted">{props.title}</Text>
      <Text class="text-[11px] text-muted">{props.item.kind}</Text>
    </View>
    <Text class="text-[15px] font-semibold text-ink">{props.item.question}</Text>
    <If when={expanded() && !!props.item.detail}>
      <Text class="bg-surface p-3 font-mono text-[12px] leading-5 text-ink">{props.item.detail}</Text>
    </If>
    <View class="flex-row flex-wrap items-center gap-2">
      <If when={!!props.item.detail}>
        <Button testID={`request-details-${props.item.id}`} size="sm" variant="outline" onPress={() => expanded.set(!expanded())}>
          <Text class="text-[12px]">{expanded() ? 'Hide details' : 'Review details'}</Text>
        </Button>
      </If>
      <Button size="sm" variant="ghost" testID={`request-open-${props.item.id}`} onPress={() => interrupt({name:'threads', threadId:props.item.thread}, props.item.activity)}>
        <Text class="text-[12px]">Inspect activity</Text>
      </Button>
      <Each of={props.item.options} key={(option) => option.id}>
        {(option) => <Button size="sm" testID={`answer-${props.item.id}-${option().id}`}
          disabled={busy() || (option().kind.startsWith('allow') && !expanded())}
          variant={option().kind.startsWith('allow') ? 'outline' : 'ghost'}
          onPress={() => { void choose(option().id); }}>
          <Text class="text-[12px] font-medium">{permission() ? option().kind.replaceAll('_', ' ') : option().name}</Text>
        </Button>}
      </Each>
    </View>
  </View>;
}

function TaskActivityRow(props: {
  activity: Activity;
  threadTitle: string;
  onInspect: () => void;
}) {
  const activity = () => props.activity;
  const detail = () => activity().detail?.trim() ?? '';
  const running = () => activity().state === 'running';
  const jobStatus = () => {
    const job = activity().job;
    if (!job) return '';
    return streamJobs()[job]?.status ?? activity().state;
  };
  return <View
    testID={`task-activity-${activity().id}`}
    role="button"
    accessibilityLabel={`Inspect ${activity().title || activity().id}`}
    onPress={props.onInspect}
    class="gap-1.5 border-t border-rule py-2 active:opacity-85"
  >
    <View class="flex-row items-center gap-2">
      <Icon
        name={running() ? 'LoaderCircle' : activityIcon(activity().kind)}
        size={13}
        tone={running() ? 'verified' : 'muted'}
        class={running() ? 'animate-spin' : undefined}
      />
      <Text class="min-w-0 flex-1 shrink truncate text-[12px] font-medium text-ink">
        {activity().title || activity().id}
      </Text>
      <Badge variant={activityStateVariant(activity().state)} label={activity().state} />
    </View>
    <View class="flex-row flex-wrap items-center gap-2">
      <Badge variant="default" label={activity().kind} />
      <Text class="min-w-0 shrink truncate text-[10px] text-muted">{props.threadTitle}</Text>
      <If when={Boolean(activity().participant)}>
        <Text class="font-mono text-[10px] text-muted">{activity().participant}</Text>
      </If>
      <Text class="font-mono text-[10px] text-muted">#{activity().seq}</Text>
      <If when={Boolean(activity().job)}>
        <Text class="font-mono text-[10px] text-muted">
          Job {shortHash(activity().job ?? '', 10)}{jobStatus() ? ` · ${jobStatus()}` : ''}
        </Text>
      </If>
      <If when={Boolean(activity().version)}>
        <Text class="font-mono text-[10px] text-muted">
          Result Version {shortHash(activity().version ?? '', 10)}
        </Text>
      </If>
    </View>
    <If when={detail().length > 0}>
      <View class="rounded-md border border-rule bg-surface px-2.5 py-1.5">
        <Text testID={`task-activity-detail-${activity().id}`} class="font-mono text-[10px] leading-4 text-ink">
          {detail()}
        </Text>
      </View>
    </If>
    <View class="flex-row items-center">
      <Button size="sm" variant="ghost" testID={`task-inspect-${activity().id}`} onPress={props.onInspect}>
        <Text class="text-[11px]">Inspect</Text>
      </Button>
    </View>
  </View>;
}

/** Selected task and its activity survive screen unmounts so Inspect Return resumes the same task. */
const selectedTaskId = signal('');
const titles = signal<Record<string, string>>({});
const activityList = signal<Activity[]>([]);
const activityTaskId = signal('');
const activityError = signal('');
const activityLoading = signal(false);
const activityRefresh = signal(0);
let activityTicket = 0;
const pendingTitles = new Set<string>();

export function AttentionScreen() {
  const inbox = () => route().name === 'inbox';
  const title = signal('');
  const linkFor = signal('');
  const linkQuery = signal('');
  const newThreadPrompt = signal('');
  const newThreadError = signal('');
  const pending = signal<Record<string, boolean>>({});

  function mergeThreadTitles(entries: { id?: string; title?: string }[]) {
    const current = untracked(() => titles());
    const next = { ...current };
    let changed = false;
    for (const entry of entries) {
      const id = entry.id ?? '';
      const name = (entry.title ?? '').trim();
      if (!id || !name || next[id] === name) continue;
      next[id] = name;
      changed = true;
    }
    if (changed) titles.set(next);
  }

  function rememberThreadTitle(id: string, title: string) {
    mergeThreadTitles([{ id, title }]);
  }

  function threadTitle(id: string): string {
    const known = titles()[id];
    return known && known.trim() ? known : id;
  }

  const page = resource(
    () => `${threadRefreshVersion()}:${linkQuery()}`,
    async () => {
      const result = await listThreads({
        query: linkQuery().trim() || undefined,
        offset: 0,
        limit: 50,
      });
      mergeThreadTitles(result.threads ?? []);
      return result;
    },
  );
  const threads = computed(() => page()?.threads ?? []);

  const neededThreadIds = computed<string[]>(() => {
    const ids = new Set<string>();
    for (const request of desk().requests) {
      if (request.thread) ids.add(request.thread);
    }
    for (const task of desk().tasks) {
      for (const id of task.threads) {
        if (id) ids.add(id);
      }
    }
    for (const activity of activityList()) {
      if (activity.thread) ids.add(activity.thread);
    }
    return [...ids];
  });

  effect(() => {
    const ids = neededThreadIds();
    void untracked(() => {
      const known = titles();
      for (const id of ids) {
        if (!id || known[id] || pendingTitles.has(id)) continue;
        pendingTitles.add(id);
        void showThread({ thread: id, include_items: false, turn_limit: 1 })
          .then((result) => {
            rememberThreadTitle(id, result?.thread?.title ?? '');
          })
          .catch((error) => {
            console.warn('Could not resolve Thread title', id, error);
          })
          .finally(() => {
            pendingTitles.delete(id);
          });
      }
    });
  });

  function isPending(key: string): boolean {
    return Boolean(pending()[key]);
  }

  async function withPending(
    key: string,
    action: () => Promise<void>,
    fallback: string,
  ): Promise<void> {
    if (isPending(key)) return;
    pending.update((current) => ({ ...current, [key]: true }));
    try {
      await action();
    } catch (error) {
      toast.error(shortError(error, fallback));
    } finally {
      pending.update((current) => {
        const next = { ...current };
        delete next[key];
        return next;
      });
    }
  }

  const activitySource = computed(() => {
    const id = selectedTaskId();
    if (!id) return '';
    const task = desk().tasks.find((item) => item.id === id);
    const linked = task?.threads ?? [];
    const snapshot = desk().activities
      .filter((item) => linked.includes(item.thread))
      .map((item) => {
        const revision = (item as Activity & { revision?: number }).revision ?? '';
        return `${item.id}:${item.kind}:${item.state}:${item.seq}:${item.title}:${item.detail?.length ?? 0}:${item.job ?? ''}:${item.version ?? ''}:${revision}`;
      })
      .join('|');
    return `${id}\u001f${linked.join(',')}\u001f${threadRefreshVersion()}\u001f${activityRefresh()}\u001f${snapshot}`;
  });

  async function loadTaskActivities(id: string) {
    const ticket = ++activityTicket;
    const switching = untracked(() => activityTaskId()) !== id;
    if (switching) {
      activityTaskId.set(id);
      activityList.set([]);
      activityError.set('');
    }
    activityLoading.set(true);
    activityError.set('');
    try {
      const response = await threadCall<{ activities: Activity[] }>({
        op: 'attention_task_activity',
        id,
      });
      if (ticket !== activityTicket || untracked(() => selectedTaskId()) !== id) return;
      const list = Array.isArray(response?.activities) ? response.activities : [];
      activityTaskId.set(id);
      activityList.set(list);
      activityError.set('');
    } catch (error) {
      if (ticket !== activityTicket || untracked(() => selectedTaskId()) !== id) return;
      activityTaskId.set(id);
      activityError.set(shortError(error, 'Could not load task activity'));
    } finally {
      if (ticket === activityTicket && untracked(() => selectedTaskId()) === id) {
        activityLoading.set(false);
      }
    }
  }

  effect(() => {
    const id = selectedTaskId();
    const source = activitySource();
    if (!id || !source) {
      activityTicket += 1;
      untracked(() => {
        activityLoading.set(false);
        activityError.set('');
        activityList.set([]);
        activityTaskId.set('');
      });
      return;
    }
    void untracked(() => loadTaskActivities(id));
  });

  const taskActivities = computed<Activity[]>(() => {
    if (!activityTaskId() || activityTaskId() !== selectedTaskId()) return [];
    return sortedActivities(activityList());
  });

  const runningActivities = computed<Activity[]>(() =>
    taskActivities().filter((item) => item.state === 'running' || item.state === 'waiting'),
  );

  function toggleTask(id: string) {
    if (selectedTaskId() === id) {
      selectedTaskId.set('');
      linkFor.set('');
      linkQuery.set('');
      newThreadPrompt.set('');
      newThreadError.set('');
      return;
    }
    activityTicket += 1;
    selectedTaskId.set(id);
    activityTaskId.set(id);
    activityList.set([]);
    activityError.set('');
    activityLoading.set(true);
    linkFor.set('');
    linkQuery.set('');
    newThreadPrompt.set('');
    newThreadError.set('');
  }

  function taskRunning(task: Task): number {
    return desk().activities.filter(
      (item) =>
        task.threads.includes(item.thread) &&
        (item.state === 'running' || item.state === 'waiting'),
    ).length;
  }

  function linkOptions(task: Task): ThreadSummary[] {
    return threads()
      .filter((item) => !task.threads.includes(item.id))
      .slice(0, 10);
  }

  function openLink(taskId: string) {
    if (linkFor() === taskId) {
      linkFor.set('');
      linkQuery.set('');
      return;
    }
    linkFor.set(taskId);
    linkQuery.set('');
  }

  async function change(fields: Parameters<typeof editTask>[0], key: string) {
    await withPending(key, async () => {
      const draftTitle = title();
      const draftQuery = linkQuery();
      await editTask(fields);
      if (!fields.id && title() === draftTitle) {
        title.set('');
      }
      if (fields.thread && fields.unlink !== true && linkFor() === fields.id) {
        linkFor.set('');
        if (linkQuery() === draftQuery) linkQuery.set('');
      }
      await refreshDesk();
    }, 'Could not update task');
  }

  function createTask() {
    const text = title().trim();
    if (!text) return;
    void change({ title: text }, 'create');
  }

  function inspectActivity(activity: Activity) {
    const threadId = activity.thread;
    if (!threadId) return;
    interrupt({ name: 'threads', threadId }, activity.id);
  }

  async function createThreadForTask(taskId: string) {
    const key = `new:${taskId}`;
    await withPending(key, async () => {
      newThreadError.set('');
      const draftPrompt = newThreadPrompt();
      const prompt = draftPrompt.trim();
      const task = desk().tasks.find((item) => item.id === taskId);
      const titleText = task?.title?.trim() || prompt || 'Untitled Thread';
      const result = await threadCall<{ thread: ThreadSummary }>({
        op: 'thread_create',
        title: titleText,
        text: titleText,
      });
      const created = result.thread;
      if (!created?.id) throw new Error('Thread creation returned no Thread');
      updateRoomDraft(created.id, { prompt: prompt || titleText });
      requestThreadRefresh();
      await editTask({ id: taskId, thread: created.id });
      rememberThreadTitle(created.id, created.title || titleText);
      if (selectedTaskId() === taskId && newThreadPrompt() === draftPrompt) {
        newThreadPrompt.set('');
      }
      await refreshDesk();
      if (route().name !== 'tasks' || selectedTaskId() !== taskId) return;
      interrupt({ name: 'threads', threadId: created.id });
      const focusComposer = () => {
        const current = route();
        if (current.name === 'threads' && current.threadId === created.id) {
          requestContinueThread();
        }
      };
      queueMicrotask(focusComposer);
      setTimeout(focusComposer, 0);
    }, 'Could not create Thread');
  }

  function refreshTasks() {
    activityRefresh.update((value) => value + 1);
    page.refetch();
    void refreshDesk();
  }

  return <View class="flex-1 min-h-0 flex-col bg-background" testID="attention-screen">
    <RouteToolbar title={inbox() ? 'Inbox' : 'Tasks'} subtitle={inbox() ? 'Decisions and follow-ups' : 'Local to this device'} />
    <ScrollArea class="min-h-0 flex-1" contentClass="px-5 py-3 gap-2">
      <View class="flex-row items-center"><ReturnButton /><View class="flex-1" />
        <Button variant="ghost" size="sm" testID="tasks-refresh" onPress={refreshTasks}><Text class="text-[12px]">Refresh</Text></Button>
      </View>
      <If when={!!deskError()}><Text class="text-danger text-[13px]">{deskError()}</Text></If>
      <If when={inbox()}>
        <If when={!deskError() && desk().requests.length === 0}>
          <View class="py-10 items-center gap-2" testID="inbox-empty"><Icon name="CheckCircle2" tone="muted" size={22}/><Text class="text-[14px] text-muted">Nothing needs your attention.</Text></View>
        </If>
        <Each of={desk().requests} key={(item) => item.id}>
          {(item) => <RequestRow item={item()} title={threadTitle(item().thread)} />}
        </Each>
      </If>
      <If when={!inbox()}>
        <View class="flex-row gap-2 items-center pb-2">
          <TextInput
            class="flex-1"
            placeholder="What needs doing?"
            testID="task-title"
            value={title()}
            onChange={title.set}
            onSubmit={() => { createTask(); }}
          />
          <Button
            testID="task-create"
            disabled={isPending('create') || !title().trim()}
            busy={isPending('create')}
            onPress={createTask}
          >
            <Text class="text-[13px]">Add task</Text>
          </Button>
        </View>
        <If when={desk().tasks.length === 0}>
          <View class="py-10 items-center gap-2" testID="tasks-empty">
            <Icon name="CheckCircle2" tone="muted" size={22} />
            <Text class="text-[14px] text-muted">No tasks yet. Group Threads around a goal to keep it moving.</Text>
          </View>
        </If>
        <Each of={desk().tasks} key={(task) => task.id}>
          {(task) => <View testID={`task-${task().id}`} class="gap-2 py-3 border-t border-rule">
            <View class="flex-row gap-2 items-center">
              <Button
                variant="ghost"
                size="sm"
                accessibilityLabel={task().done ? 'Reopen task' : 'Finish task'}
                testID={`task-toggle-${task().id}`}
                disabled={isPending(`toggle:${task().id}`)}
                onPress={() => { void change({ id: task().id, done: !task().done }, `toggle:${task().id}`); }}
              >
                <Icon name={task().done ? 'CheckCircle2' : 'CalendarClock'} size={16} tone={task().done ? 'verified' : 'muted'} />
              </Button>
              <View
                testID={`task-open-${task().id}`}
                role="button"
                accessibilityLabel={selectedTaskId() === task().id ? `Close task ${task().title}` : `Open task ${task().title}`}
                accessibilityState={{ expanded: selectedTaskId() === task().id }}
                onPress={() => toggleTask(task().id)}
                class="min-w-0 flex-1 flex-row items-center gap-1.5 active:opacity-80"
              >
                <Icon name={selectedTaskId() === task().id ? 'ChevronDown' : 'ChevronRight'} size={13} tone="muted" />
                <Text class={task().done ? 'min-w-0 shrink truncate text-muted flex-1 text-[14px]' : 'min-w-0 shrink truncate text-ink font-medium flex-1 text-[14px]'}>
                  {task().title}
                </Text>
                <If when={taskRunning(task()) > 0}>
                  <Icon name="LoaderCircle" size={12} tone="verified" class="animate-spin" accessibilityLabel="Running activity" />
                  <Text class="text-[10px] text-muted">{`${taskRunning(task())} running`}</Text>
                </If>
              </View>
              <Button
                size="sm"
                variant="ghost"
                testID={`task-add-${task().id}`}
                onPress={() => openLink(task().id)}
              >
                <Text class="text-[12px]">{linkFor() === task().id ? 'Cancel' : 'Link thread'}</Text>
              </Button>
            </View>
            <Each of={task().threads} key={(id) => id}>
              {(id) => <View class="flex-row items-center gap-2 pl-8">
                <View
                  testID={`task-thread-${task().id}-${id()}`}
                  role="button"
                  accessibilityLabel={threadTitle(id())}
                  onPress={() => focusThread(id())}
                  class="min-w-0 flex-1 flex-row items-center gap-1.5 active:opacity-80"
                >
                  <Icon name="Layers" size={12} tone="muted" />
                  <Text class="min-w-0 flex-1 shrink truncate text-[13px] text-ink">{threadTitle(id())}</Text>
                </View>
                <Button
                  size="sm"
                  variant="ghost"
                  testID={`task-unlink-${task().id}-${id()}`}
                  disabled={isPending(`unlink:${task().id}:${id()}`)}
                  onPress={() => { void change({ id: task().id, thread: id(), unlink: true }, `unlink:${task().id}:${id()}`); }}
                >
                  <Text class="text-[12px]">Unlink</Text>
                </Button>
              </View>}
            </Each>
            <If when={linkFor() === task().id}>
              <View testID={`task-link-panel-${task().id}`} class="gap-2 pl-8 pr-1">
                <View class="flex-row items-center gap-2">
                  <TextInput
                    class="flex-1"
                    value={linkQuery()}
                    onChange={linkQuery.set}
                    placeholder="Find a thread"
                    accessibilityLabel="Find a thread"
                    testID={`task-link-search-${task().id}`}
                  />
                  <If when={linkQuery().length > 0}>
                    <Button size="sm" variant="ghost" testID={`task-link-clear-${task().id}`} onPress={() => linkQuery.set('')}>
                      <Text class="text-[12px]">Clear</Text>
                    </Button>
                  </If>
                </View>
                <Each of={linkOptions(task())} key={(item) => item.id}>
                  {(item) => <Button
                    size="sm"
                    variant="ghost"
                    testID={`task-link-${task().id}-${item().id}`}
                    disabled={isPending(`link:${task().id}`)}
                    onPress={() => { void change({ id: task().id, thread: item().id }, `link:${task().id}`); }}
                  >
                    <Text class="min-w-0 truncate text-[12px]">{item().title || 'Untitled Thread'}</Text>
                  </Button>}
                </Each>
                <If when={linkOptions(task()).length === 0}>
                  <Text class="text-[11px] text-muted">No Threads match.</Text>
                </If>
              </View>
            </If>
            <If when={selectedTaskId() === task().id}>
              <View testID={`task-detail-${task().id}`} class="gap-3 pl-8 pr-1 pt-1">
                <View class="gap-1.5">
                  <View class="flex-row flex-wrap items-center gap-2">
                    <Text class="text-[11px] font-medium text-muted">Activity</Text>
                    <Text testID={`task-activity-summary-${task().id}`} class="text-[11px] text-muted">
                      {activityLoading() && taskActivities().length === 0
                        ? 'Loading…'
                        : `${taskActivities().length} recorded · ${runningActivities().length} running`}
                    </Text>
                  </View>
                  <If when={activityError().length > 0}>
                    <View class="flex-row items-center gap-2">
                      <Text testID={`task-activity-error-${task().id}`} class="min-w-0 flex-1 text-[12px] text-danger">
                        {activityError()}
                      </Text>
                      <Button
                        size="sm"
                        variant="ghost"
                        testID={`task-activity-retry-${task().id}`}
                        onPress={() => { activityRefresh.update((value) => value + 1); }}
                      >
                        <Text class="text-[12px]">Retry</Text>
                      </Button>
                    </View>
                  </If>
                  <If when={activityLoading() && activityTaskId() === task().id}>
                    <View testID={`task-activity-loading-${task().id}`} class="flex-row items-center gap-2">
                      <Icon name="LoaderCircle" size={13} class="animate-spin" tone="muted" />
                      <Text class="text-[12px] text-muted">Loading activity…</Text>
                    </View>
                  </If>
                  <If when={!activityLoading() && activityError().length === 0 && activityTaskId() === task().id && taskActivities().length === 0}>
                    <Text testID={`task-activity-empty-${task().id}`} class="text-[12px] text-muted">
                      {task().threads.length === 0
                        ? 'Link a Thread or start one below to advance this task.'
                        : 'No activity recorded for the linked Threads yet.'}
                    </Text>
                  </If>
                  <View class="gap-0">
                    <Each of={taskActivities()} key={(activity) => `${activity.thread}:${activity.id}`}>
                      {(activity) => <TaskActivityRow
                        activity={activity()}
                        threadTitle={threadTitle(activity().thread)}
                        onInspect={() => inspectActivity(activity())}
                      />}
                    </Each>
                  </View>
                </View>
                <View testID={`task-new-thread-panel-${task().id}`} class="gap-2 border-t border-rule pt-2">
                  <Text class="text-[11px] font-medium text-muted">Start work</Text>
                  <View class="flex-row items-center gap-2">
                    <TextInput
                      class="flex-1"
                      value={newThreadPrompt()}
                      onChange={newThreadPrompt.set}
                      placeholder="Describe the work for a new Thread"
                      accessibilityLabel="New Thread prompt"
                      testID={`task-new-thread-prompt-${task().id}`}
                      onSubmit={() => { void createThreadForTask(task().id); }}
                    />
                    <Button
                      size="sm"
                      variant="outline"
                      testID={`task-new-thread-${task().id}`}
                      disabled={isPending(`new:${task().id}`)}
                      busy={isPending(`new:${task().id}`)}
                      onPress={() => { void createThreadForTask(task().id); }}
                    >
                      <Icon name="Plus" size={12} tone="ink" />
                      <Text class="text-[12px] font-medium">New Thread</Text>
                    </Button>
                  </View>
                  <Text class="text-[10px] leading-4 text-muted">
                    Creates a Thread linked to this task and opens its composer ready to send.
                  </Text>
                  <If when={newThreadError().length > 0}>
                    <Text testID={`task-new-thread-error-${task().id}`} class="text-[11px] text-danger">
                      {newThreadError()}
                    </Text>
                  </If>
                </View>
              </View>
            </If>
          </View>}
        </Each>
      </If>
    </ScrollArea>
  </View>;
}
