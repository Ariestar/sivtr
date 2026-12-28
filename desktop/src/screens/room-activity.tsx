import { RoomChanges } from "./room-changes";
import { glanceActivities } from "../console/activity-layout";
import { computed, effect, signal, Text, untracked, View, windowSize } from "nsh";
import { desk, inspectId, refreshDesk, interrupt } from "../app/attention-state";
import {
  closePeek,
  peek,
  peekActivity,
  peekOpen,
  promotePeek,
  showSurface,
  surfaceActivityId,
} from "../app/attention-controller";
import {
  cancelThreadStream,
  streamJobs,
  type ThreadStreamState,
} from "../app/thread-state";
import { errorTextOr } from "../console/common";
import { ActivityGraph } from "../console/activity-graph";
import {
  shortHash,
  versionParentsText,
  versionRelationLabel,
} from "../console/thread-model";
import {
  setPolicy,
  type Activity,
  type Policy,
} from "../lib/attention";
import {
  threadCall,
  type TerminalReadResult,
  type Run,
  type ThreadVersion,
} from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button, IconButton } from "../ui/button";
import { Icon, type IconName } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

const POLICY_OPTIONS: Policy[] = ["background", "quiet", "watch"];

function policyLabel(policy: Policy): string {
  switch (policy) {
    case "quiet":
      return "Quiet";
    case "watch":
      return "Watch";
    default:
      return "Background";
  }
}

function kindIcon(kind: string): IconName {
  switch (kind) {
    case "agent":
      return "Bot";
    case "subagent":
      return "GitFork";
    case "terminal":
      return "Terminal";
    case "tool":
      return "Cpu";
    case "check":
      return "CheckCircle2";
    default:
      return "Activity";
  }
}

function stateVariant(state: string): "default" | "verified" | "warning" | "danger" {
  switch (state) {
    case "failed":
      return "danger";
    case "waiting":
    case "cancelled":
      return "warning";
    case "running":
    case "completed":
      return "verified";
    default:
      return "default";
  }
}

function sortedActivities(activities: Activity[]): Activity[] {
  return [...activities].sort((left, right) => (left.seq ?? 0) - (right.seq ?? 0));
}

function descendantRows(
  rootId: string,
  activities: Activity[],
): { activity: Activity; depth: number }[] {
  const ordered = sortedActivities(activities);
  const byParent = new Map<string, Activity[]>();
  for (const activity of ordered) {
    if (!activity.parent) continue;
    const list = byParent.get(activity.parent);
    if (list) list.push(activity);
    else byParent.set(activity.parent, [activity]);
  }
  const seen = new Set<string>([rootId]);
  const rows: { activity: Activity; depth: number }[] = [];
  const walk = (id: string, depth: number) => {
    for (const child of byParent.get(id) ?? []) {
      if (seen.has(child.id)) continue;
      seen.add(child.id);
      rows.push({ activity: child, depth });
      walk(child.id, depth + 1);
    }
  };
  walk(rootId, 0);
  return rows;
}

function headLineage(headId: string, versions: ThreadVersion[]): Set<string> {
  const byId = new Map(versions.map((version) => [version.id, version]));
  const seen = new Set<string>();
  const stack = [headId];
  while (stack.length > 0) {
    const id = stack.pop();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const version = byId.get(id);
    if (!version) continue;
    for (const parent of version.parents ?? []) {
      if (parent && !seen.has(parent)) stack.push(parent);
    }
  }
  return seen;
}

function versionRole(
  version: ThreadVersion,
  headId: string,
  lineage: Set<string>,
): { label: string; variant: "verified" | "warning" | "default" } {
  if (version.is_head === true || version.id === headId) {
    return { label: "Head", variant: "verified" };
  }
  if (!lineage.has(version.id)) {
    return { label: "Parallel fork", variant: "warning" };
  }
  return { label: "History", variant: "default" };
}

function TerminalConsole(props: {
  threadId: string;
  id: string;
  kind: string;
  state: string;
  parent?: string;
}) {
  const eligible = () =>
    Boolean(props.threadId) && props.kind === "terminal" && !props.parent;

  const output = signal("");
  const done = signal(false);
  const readError = signal("");
  const actionError = signal("");
  const input = signal("");
  const sending = signal(false);
  const stopping = signal(false);
  let generation = 0;

  effect(() => {
    const id = props.id;
    const kind = props.kind;
    const parent = props.parent ?? "";
    const threadId = props.threadId;
    const isEligible = Boolean(threadId && kind === "terminal" && !parent);
    const current = ++generation;
    untracked(() => {
      output.set("");
      done.set(false);
      readError.set("");
      actionError.set("");
    });
    if (!id || !isEligible) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      if (current !== generation) return;
      try {
        const result = await threadCall<TerminalReadResult>({
          op: "terminal_read",
          id,
        });
        if (current !== generation) return;
        untracked(() => {
          output.set(typeof result.text === "string" ? result.text : "");
          done.set(Boolean(result.done));
          readError.set("");
        });
        if (!result.done) {
          timer = setTimeout(() => {
            void tick();
          }, 400);
        }
      } catch (error) {
        if (current !== generation) return;
        untracked(() => {
          readError.set(shortError(error, "Could not read terminal output"));
        });
        timer = setTimeout(() => {
          void tick();
        }, 500);
      }
    };
    void tick();
    return () => {
      generation += 1;
      if (timer !== undefined) clearTimeout(timer);
    };
  });

  const canStop = () =>
    eligible() &&
    !done() &&
    props.state !== "completed" &&
    props.state !== "failed" &&
    props.state !== "cancelled";

  const canControl = () => canStop() && readError().length === 0;

  async function sendInput(withNewline: boolean) {
    if (!eligible() || !canControl() || sending()) return;
    const submitted = input();
    const text =
      withNewline && !/[\r\n]$/.test(submitted) ? `${submitted}\n` : submitted;
    if (text.length === 0) {
      actionError.set("Enter terminal input");
      return;
    }
    sending.set(true);
    actionError.set("");
    try {
      await threadCall({
        op: "terminal_input",
        id: props.id,
        text,
        consent: true,
      });
      untracked(() => {
        if (input() === submitted) input.set("");
      });
      void refreshDesk();
    } catch (error) {
      actionError.set(shortError(error, "Terminal input failed"));
    } finally {
      sending.set(false);
    }
  }

  async function stopSession() {
    if (!eligible() || stopping()) return;
    stopping.set(true);
    actionError.set("");
    try {
      await threadCall({ op: "terminal_stop", id: props.id });
      untracked(() => done.set(true));
      void refreshDesk();
    } catch (error) {
      actionError.set(shortError(error, "Could not stop terminal"));
    } finally {
      stopping.set(false);
    }
  }

  if (props.kind !== "terminal") return null;

  return (
    <View testID="room-inspect-terminal" class="gap-2 rounded-md border border-rule bg-card p-2.5">
      <View class="flex-row items-center gap-2">
        <Icon name="Terminal" size={12} tone="muted" />
        <Text class="text-[12px] font-semibold text-ink">Terminal</Text>
        <Badge
          variant={done() ? "default" : stateVariant(props.state)}
          label={done() ? "done" : props.state || "running"}
        />
        <View class="flex-1" />
        <If when={canStop()}>
          <Button
            variant="danger-outline"
            size="sm"
            class="h-6 px-2"
            testID="room-terminal-stop"
            disabled={stopping()}
            busy={stopping()}
            onPress={() => {
              void stopSession();
            }}
          >
            <Text class="text-[11px] font-medium">Stop</Text>
          </Button>
        </If>
      </View>
      <If
        when={eligible()}
        else={
          <Text class="text-[11px] leading-4 text-muted">
            Child terminal call — only root terminal activities owned by this Thread
            can be read, given input, or stopped.
          </Text>
        }
      >
        <View class="gap-1.5">
          <View class="rounded-md border border-rule bg-background px-2 py-1.5">
            <ScrollArea class="max-h-56" contentClass="gap-0">
              <Text
                testID="room-terminal-output"
                class="font-mono text-[10px] leading-4 text-ink"
              >
                {output() || (done() ? "(no output)" : "Waiting for output…")}
              </Text>
            </ScrollArea>
          </View>
          <If when={readError().length > 0}>
            <Text testID="room-terminal-read-error" class="text-[10px] leading-4 text-danger">
              {readError()}
            </Text>
          </If>
          <If when={canControl()}>
            <View class="flex-row items-center gap-1.5">
              <TextInput
                testID="room-terminal-input"
                accessibilityLabel="Terminal input"
                placeholder="Terminal input (Enter sends with newline)"
                value={input()}
                onChange={input.set}
                onSubmit={() => {
                  void sendInput(true);
                }}
              />
              <Button
                variant="primary"
                size="sm"
                testID="room-terminal-send"
                disabled={sending() || input().length === 0}
                busy={sending()}
                onPress={() => {
                  void sendInput(false);
                }}
              >
                <Text class="text-[11px] font-medium">Send</Text>
              </Button>
            </View>
          </If>
          <If when={!canControl() && done()}>
            <Text class="text-[10px] text-muted">Terminal session ended.</Text>
          </If>
          <If when={actionError().length > 0}>
            <Text testID="room-terminal-error" class="text-[10px] leading-4 text-danger">
              {actionError()}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}

function RoomInspector(props: {
  activity: Activity;
  threadId: string;
  versions: ThreadVersion[];
  headVersion: string;
  onViewVersion: (version: ThreadVersion) => void;
  onSelectActivity?: (id: string) => void;
}) {
  const activity = () => props.activity;
  const threadActivities = computed(() =>
    desk().activities.filter((item) => item.thread === props.threadId),
  );
  const children = computed(() => descendantRows(activity().id, threadActivities()));
  const parentActivity = computed(() => {
    const parent = activity().parent;
    if (!parent) return undefined;
    return threadActivities().find((item) => item.id === parent);
  });

  const related = computed(() => {
    const versions = props.versions;
    const a = activity();
    const direct: ThreadVersion[] = [];
    const directIds = new Set<string>();
    const add = (version: ThreadVersion | undefined) => {
      if (!version || directIds.has(version.id)) return;
      directIds.add(version.id);
      direct.push(version);
    };
    if (a.version) add(versions.find((version) => version.id === a.version));
    for (const version of versions) {
      if ((a.job && version.run_id === a.job) || version.run_id === a.id) {
        add(version);
      }
    }
    const lineage = headLineage(props.headVersion, versions);
    const parallel = versions.filter(
      (version) => !lineage.has(version.id) && !directIds.has(version.id),
    );
    const missingReported = Boolean(
      a.version && !versions.some((version) => version.id === a.version),
    );
    return { direct, parallel, lineage, missingReported };
  });

  const jobState = computed<ThreadStreamState | undefined>(() => {
    const job = activity().job;
    if (!job) return undefined;
    return streamJobs()[job];
  });
  const cancelBusy = signal(false);
  const cancelError = signal("");

  const edges = computed(() => activity().edges ?? []);
  const detail = computed(() => activity().detail?.trim() ?? "");

  function inspect(id: string) {
    if (!id) return;
    if (props.onSelectActivity) props.onSelectActivity(id);
    else inspectId.set(id);
  }

  async function cancelJob(job: string) {
    if (!job || cancelBusy()) return;
    cancelBusy.set(true);
    cancelError.set("");
    try {
      await cancelThreadStream(job);
      await refreshDesk();
    } catch (error) {
      cancelError.set(shortError(error, "Could not cancel activity"));
    } finally {
      cancelBusy.set(false);
    }
  }

  return (
    <ScrollArea
      testID="room-inspect-scroll"
      class="min-h-0 flex-1"
      contentClass="gap-3 p-3"
    >
      <View testID="room-inspector" class="min-w-0 gap-3">
        <View class="gap-1">
          <View class="flex-row items-start gap-2">
            <Icon name={kindIcon(activity().kind)} size={14} tone="ink" />
            <Text class="min-w-0 flex-1 shrink text-[13px] font-semibold leading-5 text-ink">
              {activity().title || activity().id}
            </Text>
            <Badge variant={stateVariant(activity().state)} label={activity().state} />
          </View>
          <View class="flex-row flex-wrap items-center gap-1.5">
            <Badge variant="default" label={activity().kind} />
            <If when={Boolean(activity().participant)}>
              <Text class="font-mono text-[10px] text-muted">
                {activity().participant}
              </Text>
            </If>
            <Text class="font-mono text-[10px] text-muted">#{activity().seq}</Text>
            <Text class="font-mono text-[10px] text-muted">
              {shortHash(activity().id, 12)}
            </Text>
          </View>
        </View>

        <If when={activity().kind === "terminal"}>
          <Each of={[activity()]} key={(item) => `terminal:${item.id}`}>
            {(item) => (
              <TerminalConsole
                threadId={props.threadId}
                id={item().id}
                kind={item().kind}
                state={item().state}
                parent={item().parent}
              />
            )}
          </Each>
        </If>

        <View testID="room-inspect-source" class="gap-1.5">
          <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
            Source
          </Text>
          <View class="gap-1 rounded-md border border-rule bg-card px-2.5 py-2">
            <View class="flex-row items-center gap-2">
              <Text class="w-16 shrink-0 text-[10px] text-muted">Thread</Text>
              <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-ink">
                {activity().thread || props.threadId}
              </Text>
            </View>
            <View class="flex-row items-center gap-2">
              <Text class="w-16 shrink-0 text-[10px] text-muted">Origin</Text>
              <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-ink">
                {activity().kind}
                {activity().participant ? ` · ${activity().participant}` : ""}
                {activity().parent ? " · child call" : " · root activity"}
              </Text>
            </View>
            <If when={Boolean(activity().parent)}>
              <View class="flex-row items-center gap-2">
                <Text class="w-16 shrink-0 text-[10px] text-muted">Parent</Text>
                <If
                  when={parentActivity() !== undefined}
                  else={
                    <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-muted">
                      {shortHash(activity().parent, 12)}
                    </Text>
                  }
                >
                  <View
                    testID="room-parent-link"
                    role="button"
                    accessibilityLabel="Inspect parent call"
                    onPress={() => inspect(activity().parent ?? "")}
                    class="min-w-0 flex-1 flex-row items-center gap-1 active:opacity-70"
                  >
                    <Text class="min-w-0 shrink truncate font-mono text-[10px] text-ink">
                      {parentActivity()?.title || shortHash(activity().parent, 12)}
                    </Text>
                    <Icon name="ChevronRight" size={10} tone="muted" />
                  </View>
                </If>
              </View>
            </If>
            <If when={Boolean(activity().job)}>
              <View class="flex-row items-center gap-2">
                <Text class="w-16 shrink-0 text-[10px] text-muted">Job</Text>
                <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-ink">
                  {shortHash(activity().job, 12)}
                  {jobState() ? ` · ${jobState()?.status}` : ` · ${activity().state}`}
                </Text>
                <If
                  when={
                    Boolean(activity().job) &&
                    (activity().state === "running" || activity().state === "waiting")
                  }
                >
                  <Button
                    variant="outline"
                    size="sm"
                    class="h-6 px-2"
                    testID="room-inspect-cancel-job"
                    disabled={cancelBusy()}
                    busy={cancelBusy()}
                    onPress={() => {
                      const job = activity().job;
                      if (job) void cancelJob(job);
                    }}
                  >
                    <Text class="text-[10px] font-medium">Cancel run</Text>
                  </Button>
                  <If when={!!cancelError()}><Text class="text-[12px] text-danger">{cancelError()}</Text></If>
                </If>
                <If when={Boolean(jobState()?.error)}>
                  <Text testID="room-inspect-job-error" class="min-w-0 shrink text-[10px] leading-4 text-danger">
                    {jobState()?.error}
                  </Text>
                </If>
              </View>
            </If>
            <If when={Boolean(activity().version)}>
              <View class="flex-row items-center gap-2">
                <Text class="w-16 shrink-0 text-[10px] text-muted">Result</Text>
                <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-ink">
                  Version {shortHash(activity().version, 12)}
                </Text>
              </View>
            </If>
            <Each of={edges()} key={(edge, index) => `${edge.kind}:${edge.target}:${index}`}>
              {(edge) => (
                <View class="flex-row items-center gap-2">
                  <Text class="w-16 shrink-0 text-[10px] text-muted">{edge().kind}</Text>
                  <View
                    role="button"
                    accessibilityLabel={`Inspect ${edge().kind} target`}
                    onPress={() => inspect(edge().target)}
                    class="min-w-0 flex-1 flex-row items-center gap-1 active:opacity-70"
                  >
                    <Text class="min-w-0 shrink truncate font-mono text-[10px] text-ink">
                      {shortHash(edge().target, 12)}
                    </Text>
                    <Icon name="ChevronRight" size={10} tone="muted" />
                  </View>
                </View>
              )}
            </Each>
          </View>
        </View>

        <View testID="room-inspect-detail" class="gap-1.5">
          <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
            Detail
          </Text>
          <View class="rounded-md border border-rule bg-surface px-2.5 py-2">
            <ScrollArea class="max-h-44" contentClass="gap-0">
              <Text class="font-mono text-[10px] leading-4 text-ink">
                {detail() || "No detail recorded."}
              </Text>
            </ScrollArea>
          </View>
        </View>

        <View testID="room-inspect-children" class="gap-1.5">
          <View class="flex-row items-center justify-between">
            <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
              Child calls
            </Text>
            <Text class="text-[10px] tabular-nums text-muted">{children().length}</Text>
          </View>
          <If
            when={children().length > 0}
            else={
              <Text class="text-[11px] text-muted">No child calls recorded.</Text>
            }
          >
            <View class="gap-1.5">
              <Each of={children()} key={(row) => row.activity.id}>
                {(row) => (
                  <View
                    testID={`room-child-${row().activity.id}`}
                    role="button"
                    accessibilityLabel={`Inspect ${row().activity.title}`}
                    onPress={() => inspect(row().activity.id)}
                    class="gap-1 rounded-md border border-rule bg-card px-2 py-1.5 active:opacity-80"
                    style={{ marginLeft: row().depth * 10 }}
                  >
                    <View class="flex-row items-center gap-1.5">
                      <Icon
                        name={kindIcon(row().activity.kind)}
                        size={11}
                        tone="muted"
                      />
                      <Text class="min-w-0 flex-1 shrink truncate text-[11px] font-medium text-ink">
                        {row().activity.title || row().activity.id}
                      </Text>
                      <Badge
                        variant={stateVariant(row().activity.state)}
                        label={row().activity.state}
                      />
                    </View>
                    <Text class="font-mono text-[10px] text-muted">
                      {row().activity.kind}
                      {row().activity.participant
                        ? ` · ${row().activity.participant}`
                        : ""}{" "}
                      · {shortHash(row().activity.id, 10)}
                    </Text>
                  </View>
                )}
              </Each>
            </View>
          </If>
        </View>

        <View testID="room-inspect-versions" class="gap-1.5">
          <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
            Version results
          </Text>
          <If when={related().missingReported}>
            <View class="gap-1 rounded-md border border-rule bg-card px-2.5 py-2">
              <Text class="font-mono text-[11px] text-ink">
                Version {shortHash(activity().version, 12)}
              </Text>
              <Text class="text-[10px] leading-4 text-muted">
                Result Version recorded on this activity; Version metadata is not
                loaded yet.
              </Text>
            </View>
          </If>
          <If
            when={related().direct.length > 0}
            else={
              <If when={!related().missingReported}>
                <Text class="text-[11px] text-muted">
                  No Version result linked to this activity yet.
                </Text>
              </If>
            }
          >
            <View class="gap-1.5">
              <Each of={related().direct} key={(version) => `direct:${version.id}`}>
                {(version) => {
                  const role = () =>
                    versionRole(version(), props.headVersion, related().lineage);
                  return (
                    <View
                      testID={`room-result-version-${shortHash(version().id)}`}
                      class="gap-1 rounded-md border border-verified/30 bg-verified/10 px-2.5 py-2"
                    >
                      <View class="flex-row flex-wrap items-center gap-1.5">
                        <Text class="font-mono text-[11px] font-semibold text-ink">
                          {shortHash(version().id, 10)}
                        </Text>
                        <Badge variant="default" label="Activity result" />
                        <Badge variant={role().variant} label={role().label} />
                        <Badge
                          variant="default"
                          label={versionRelationLabel(version().relation)}
                        />
                      </View>
                      <Text class="text-[11px] leading-4 text-ink">
                        {version().message || version().created_by}
                      </Text>
                      <View class="flex-row flex-wrap items-center gap-2">
                        <Text class="font-mono text-[10px] text-muted">
                          {versionParentsText(version().parents ?? [])} ·{" "}
                          {(version().turns ?? []).length} Turn(s)
                        </Text>
                        <View class="flex-1" />
                        <Button
                          variant="outline"
                          size="sm"
                          class="h-6 px-2"
                          testID={`room-result-view-${shortHash(version().id)}`}
                          onPress={() => props.onViewVersion(version())}
                        >
                          <Text class="text-[10px] font-medium">View version</Text>
                        </Button>
                      </View>
                    </View>
                  );
                }}
              </Each>
            </View>
          </If>
          <If when={related().parallel.length > 0}>
            <View class="gap-1.5">
              <View class="flex-row items-center justify-between">
                <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
                  Parallel forks
                </Text>
                <Text class="text-[10px] tabular-nums text-muted">
                  {related().parallel.length}
                </Text>
              </View>
              <Each of={related().parallel} key={(version) => `parallel:${version.id}`}>
                {(version) => {
                  const role = () =>
                    versionRole(version(), props.headVersion, related().lineage);
                  return (
                    <View
                      testID={`room-parallel-version-${shortHash(version().id)}`}
                      class="gap-1 rounded-md border border-warn/30 bg-warn/10 px-2.5 py-2"
                    >
                      <View class="flex-row flex-wrap items-center gap-1.5">
                        <Text class="font-mono text-[11px] font-semibold text-ink">
                          {shortHash(version().id, 10)}
                        </Text>
                        <Badge variant={role().variant} label={role().label} />
                        <Badge
                          variant="default"
                          label={versionRelationLabel(version().relation)}
                        />
                      </View>
                      <Text class="text-[11px] leading-4 text-ink">
                        {version().message || version().created_by}
                      </Text>
                      <View class="flex-row flex-wrap items-center gap-2">
                        <Text class="font-mono text-[10px] text-muted">
                          {versionParentsText(version().parents ?? [])} · head
                          unchanged
                        </Text>
                        <View class="flex-1" />
                        <Button
                          variant="outline"
                          size="sm"
                          class="h-6 px-2"
                          testID={`room-parallel-view-${shortHash(version().id)}`}
                          onPress={() => props.onViewVersion(version())}
                        >
                          <Text class="text-[10px] font-medium">View fork</Text>
                        </Button>
                      </View>
                    </View>
                  );
                }}
              </Each>
            </View>
          </If>
        </View>
      </View>
    </ScrollArea>
  );
}

export function ActivityDetail(props: {
  threadId: string;
  activityId: string;
  versions: ThreadVersion[];
  headVersion: string;
  onViewVersion: (version: ThreadVersion) => void;
}) {
  const rows = computed(() => {
    const activity = desk().activities.find(
      item => item.thread === props.threadId && item.id === props.activityId,
    );
    return activity ? [activity] : [];
  });
  return (
    <View testID="activity-surface" class="min-h-0 flex-1 flex-col">
      <If
        when={rows().length > 0}
        else={
          <View testID="activity-surface-empty" class="flex-1 items-center justify-center gap-2 p-6">
            <Text class="text-[13px] font-medium text-ink">Activity not available</Text>
            <Text class="max-w-[360px] text-center text-[12px] leading-5 text-muted">
              This activity is not in the local snapshot. Open Live graph to choose another activity.
            </Text>
          </View>
        }
      >
        <View testID="activity-surface-detail" class="min-h-0 flex-1 flex-col">
          <Each of={rows()} key={activity => activity.id}>
            {activity => (
              <RoomInspector
                activity={activity()}
                threadId={props.threadId}
                versions={props.versions}
                headVersion={props.headVersion}
                onViewVersion={props.onViewVersion}
                onSelectActivity={id => surfaceActivityId.set(id)}
              />
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

/** Full topology for the Thread's single live graph: agents, subagents, terminals and tools. */
export function ActivityGraphSurface(props: { threadId: string }) {
  const threadActivities = computed(() =>
    desk().activities.filter(activity => activity.thread === props.threadId),
  );
  const compact = signal(false);
  return (
    <View testID="live-graph-surface" class="min-h-0 flex-1 flex-col">
      <View class="shrink-0 flex-row flex-wrap items-center gap-2 border-b border-rule px-4 py-2">
        <Icon name="Layers3" size={13} tone="muted" />
        <Text class="text-[12px] font-medium text-ink">Live graph</Text>
        <Text class="text-[11px] text-muted">
          {threadActivities().length} agent, terminal and tool activities in one topology
        </Text>
        <View class="flex-1" />
        <Button
          testID="live-graph-surface-toggle"
          size="sm"
          variant="ghost"
          onPress={() => compact.set(!compact())}
        >
          <Text class="text-[11px] text-muted">{compact() ? "Show lanes" : "Show tree"}</Text>
        </Button>
      </View>
      <ScrollArea testID="live-graph-surface-scroll" class="min-h-0 flex-1" contentClass="gap-0 py-2">
        <ActivityGraph
          activities={threadActivities()}
          selected={inspectId() || undefined}
          onSelect={id => peek(id)}
          compact={compact()}
        />
      </ScrollArea>
      <Text class="shrink-0 border-t border-rule px-4 py-2 text-[10px] leading-4 text-muted">
        Select any node to Peek at it in the side rail without leaving this topology.
      </Text>
    </View>
  );
}

export function TerminalSurface(props: {
  threadId: string;
  activityId: string;
}) {
  const selected = computed(() => {
    const terminals = desk().activities.filter(
      activity => activity.thread === props.threadId && activity.kind === "terminal" && !activity.parent,
    );
    const id = props.activityId || terminals[0]?.id || "";
    return terminals.find(activity => activity.id === id);
  });
  return (
    <View testID="terminal-surface" class="min-h-0 flex-1 flex-col">
      <If
        when={selected() !== undefined}
        else={
          <View testID="terminal-surface-empty" class="flex-1 items-center justify-center gap-2 p-6">
            <Icon name="Terminal" size={20} tone="muted" />
            <Text class="text-[13px] font-medium text-ink">No terminal selected</Text>
            <Text class="max-w-[360px] text-center text-[12px] leading-5 text-muted">
              Start a terminal from the composer, then choose its node in the Live graph to read output and send input.
            </Text>
          </View>
        }
      >
        <Each of={selected() ? [selected()!] : []} key={activity => activity.id}>
          {activity => (
            <View class="min-h-0 flex-1 flex-col p-4">
              <TerminalConsole
                threadId={props.threadId}
                id={activity().id}
                kind={activity().kind}
                state={activity().state}
                parent={activity().parent}
              />
            </View>
          )}
        </Each>
      </If>
    </View>
  );
}

export type RoomRailProps = {
  runs: Run[];
  threadId: string;
  versions: ThreadVersion[];
  versionsLoading: boolean;
  versionsError: string;
  headVersion: string;
  viewingVersion?: string;
  actionBusy: string | null;
  onRetryVersions: () => void;
  onViewVersion: (version: ThreadVersion) => void;
  onRestoreVersion: (version: ThreadVersion) => void;
  onForkVersion: (version: ThreadVersion) => void;
};

/** Live graph by default; Peek shows one activity beside the foreground without changing it. */
export function RoomRail(props: RoomRailProps) {
  const threadActivities = computed(() =>
    desk().activities.filter(activity => activity.thread === props.threadId),
  );
  const selected = computed<Activity | undefined>(() => {
    const activity = peekActivity();
    return activity && activity.thread === props.threadId ? activity : undefined;
  });
  const policy = computed<Policy>(() => desk().policies[props.threadId] ?? "background");
  const requestCount = computed(() =>
    policy() === "quiet"
      ? 0
      : desk().requests.filter(request => request.thread === props.threadId).length,
  );
  const compact = signal(false);
  const expanded = signal(false);
  const summary = computed(() =>
    glanceActivities(
      threadActivities(),
      desk().requests.filter(request => request.thread === props.threadId).map(request => request.activity),
    ),
  );
  const policyBusy = signal("");
  const policyError = signal("");

  function peekBack() {
    const current = selected();
    const parent = current?.parent;
    if (parent && threadActivities().some(activity => activity.id === parent)) {
      peek(parent);
    } else {
      closePeek();
    }
  }

  async function choosePolicy(next: Policy) {
    if (policyBusy()) return;
    policyBusy.set(next);
    policyError.set("");
    try {
      await setPolicy(props.threadId, next);
      await refreshDesk();
    } catch (error) {
      policyError.set(shortError(error, "Could not set background policy"));
    } finally {
      policyBusy.set("");
    }
  }

  function renderPeekBody() {
    const activity = selected();
    if (!activity) {
      return (
        <View testID="room-inspector" class="gap-2 p-3">
          <Text class="text-[12px] font-medium text-ink">Activity not found</Text>
          <Text class="text-[11px] leading-4 text-muted">
            This activity is not part of the Thread's local snapshot.
          </Text>
          <Button variant="outline" size="sm" testID="room-peek-not-found-back" onPress={() => closePeek()}>
            <Text class="text-[11px] font-medium">Back to Live graph</Text>
          </Button>
        </View>
      );
    }
    return (
      <Each of={[activity]} key={item => item.thread + ":" + item.id}>
        {item => (
          <RoomInspector
            activity={item()}
            threadId={props.threadId}
            versions={props.versions}
            headVersion={props.headVersion}
            onViewVersion={props.onViewVersion}
          />
        )}
      </Each>
    );
  }

  return (
    <View
      testID="room-rail"
      class={cn("flex-col border-l border-rule bg-background", windowSize().width < 820 ? "flex-1 min-w-0" : "w-[290px] shrink-0")}
    >
      <View class="h-10 shrink-0 flex-row items-center gap-1.5 border-b border-rule px-3">
        <If
          when={peekOpen()}
          else={
            <>
              <Icon name="Activity" size={13} tone="muted" />
              <Text testID="room-mode-label" class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
                Live graph
              </Text>
              <Text class="text-[10px] tabular-nums text-muted">{threadActivities().length}</Text>
              <View class="flex-1" />
              <If when={requestCount() > 0}>
                <View role="button" testID="room-radar-inbox" onPress={() => interrupt({ name: "inbox" })}>
                  <Badge variant="warning" label={String(requestCount()) + " waiting"} />
                </View>
              </If>
              <IconButton
                icon="Layers3"
                label="Expand live graph"
                testID="room-graph-expand"
                class="h-7 w-7"
                iconSize={13}
                onPress={() => showSurface("graph")}
              />
            </>
          }
        >
          <IconButton
            icon="ArrowLeft"
            label="Back to parent or Live graph"
            testID="room-peek-back"
            class="h-7 w-7"
            iconSize={13}
            onPress={peekBack}
          />
          <Icon name="Eye" size={13} tone="muted" />
          <Text testID="room-mode-label" class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
            Peek
          </Text>
          <View class="flex-1" />
          <IconButton
            icon="ArrowUpRight"
            label="Open in Surface"
            testID="room-peek-promote"
            class="h-7 w-7"
            iconSize={13}
            onPress={() => promotePeek()}
          />
          <IconButton
            icon="X"
            label="Close peek"
            testID="room-peek-close"
            class="h-7 w-7"
            iconSize={13}
            onPress={() => closePeek()}
          />
        </If>
      </View>

      <View class="min-h-0 flex-1 flex-col">
        <If when={peekOpen()}>{renderPeekBody()}</If>
        <If when={!peekOpen()}>
          <View testID="room-glance" class="min-h-0 flex-1 flex-col">
            <View class="min-h-0 flex-1 flex-col">
              <View class="flex-row items-center justify-between border-b border-rule px-3 py-2">
                <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">Activity</Text>
                <Button testID="activity-view-toggle" size="sm" variant="ghost" onPress={() => compact.set(!compact())}>
                  <Text class="text-[11px] text-muted">{compact() ? "Show lanes" : "Show tree"}</Text>
                </Button>
              </View>
              <Text class="border-b border-rule/70 px-3 py-1.5 text-[10px] leading-4 text-muted">
                Agents, subagents, terminals and tool calls share one graph. Select a node to Peek.
              </Text>
              <ScrollArea testID="room-rail-scroll" class="min-h-0 flex-1" contentClass="gap-0">
                <ActivityGraph
                  activities={expanded() ? threadActivities() : summary()}
                  selected={inspectId() || undefined}
                  onSelect={id => peek(id)}
                  compact={compact()}
                />
              </ScrollArea>
              <If when={summary().length < threadActivities().length}>
                <Button size="sm" variant="ghost" testID="activity-show-resolved" onPress={() => expanded.set(!expanded())}>
                  <Text class="text-[11px] text-muted">
                    {expanded() ? "Collapse finished paths" : "Show " + (threadActivities().length - summary().length) + " finished calls"}
                  </Text>
                </Button>
              </If>
            </View>
            <RoomChanges
              threadId={props.threadId}
              runs={props.runs}
              onOpen={() => showSurface("changes")}
            />
            <View testID="room-policy" class="shrink-0 gap-1 border-t border-rule px-3 py-2">
              <View class="flex-row items-center justify-between">
                <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">Background policy</Text>
                <If when={policyBusy().length > 0}><Text class="text-[10px] text-muted">saving…</Text></If>
              </View>
              <View class="flex-row items-center gap-1">
                <Each of={POLICY_OPTIONS} key={item => item}>
                  {item => (
                    <View
                      testID={"room-policy-" + item()}
                      role="button"
                      accessibilityLabel={"Background policy " + policyLabel(item())}
                      accessibilityState={{ selected: policy() === item() }}
                      onPress={() => { void choosePolicy(item()); }}
                      class={cn(
                        "h-6 flex-1 flex-row items-center justify-center rounded-sm border active:opacity-80",
                        policy() === item() ? "border-rule bg-selection text-ink" : "border-rule bg-card text-muted hover:bg-surface",
                      )}
                    >
                      <Text class={cn("text-[11px]", policy() === item() ? "font-medium text-ink" : "text-muted")}>
                        {policyLabel(item())}
                      </Text>
                    </View>
                  )}
                </Each>
              </View>
              <If when={policyError().length > 0}>
                <Text testID="room-policy-error" class="text-[10px] leading-4 text-danger">{policyError()}</Text>
              </If>
            </View>
          </View>
        </If>
      </View>
    </View>
  );
}
