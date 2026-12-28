import { computed, effect, signal, Text, untracked, View } from "nsh";
import { errorTextOr } from "../console/common";
import { threadCall, type Run } from "../lib/thread";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Modal } from "../ui/dialog";
import { Icon } from "../ui/icon";
import { ScrollArea } from "../ui/scroll";

export type ChangesBranch = {
  name: string | null;
  detached: boolean;
  unborn: boolean;
  oid: string | null;
  upstream: string | null;
  ahead: number | null;
  behind: number | null;
};

export type ChangesEntry = {
  path: string;
  code: string;
  label: string;
};

export type ChangesDiff = {
  text: string;
  truncated: boolean;
};

export type RoomChangesData = {
  op?: string;
  thread?: string;
  run_id?: string;
  read_only?: boolean;
  branch?: ChangesBranch;
  staged?: ChangesEntry[];
  staged_total?: number;
  unstaged?: ChangesEntry[];
  unstaged_total?: number;
  untracked?: string[];
  untracked_total?: number;
  truncated?: {
    status?: boolean;
    staged?: boolean;
    unstaged?: boolean;
    untracked?: boolean;
    diff_staged?: boolean;
    diff_unstaged?: boolean;
  };
  diff?: {
    staged?: ChangesDiff;
    unstaged?: ChangesDiff;
  };
};

/** Pick the most recently updated Run of this Thread that has a cwd. */
export function runForChanges(threadId: string, runs: Run[]): Run | null {
  let best: Run | null = null;
  if (!Array.isArray(runs)) return best;
  for (const run of runs) {
    if (!run || run.thread_id !== threadId) continue;
    if (typeof run.cwd !== "string" || run.cwd.trim().length === 0) continue;
    if (!best) {
      best = run;
      continue;
    }
    if (run.updated_at > best.updated_at) {
      best = run;
      continue;
    }
    if (run.updated_at === best.updated_at && run.id > best.id) {
      best = run;
    }
  }
  return best;
}

export function branchLabel(branch: ChangesBranch | null): string {
  if (!branch) return "Unknown branch";
  if (branch.detached) {
    return branch.oid ? `Detached @ ${branch.oid.slice(0, 8)}` : "Detached HEAD";
  }
  if (branch.name) {
    return branch.unborn ? `${branch.name} (unborn)` : branch.name;
  }
  return branch.unborn ? "Unborn branch" : "Unknown branch";
}

export function branchDetail(branch: ChangesBranch | null): string {
  if (!branch) return "";
  const parts: string[] = [];
  if (!branch.detached && !branch.unborn && branch.oid) {
    parts.push(branch.oid.slice(0, 8));
  }
  if (branch.upstream) {
    let line = branch.upstream;
    if (typeof branch.ahead === "number" && typeof branch.behind === "number") {
      line += ` ↑${branch.ahead} ↓${branch.behind}`;
    }
    parts.push(line);
  } else if (!branch.detached && !branch.unborn) {
    parts.push("no upstream");
  }
  return parts.join(" · ");
}

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

function statusTone(code: string): string {
  switch (code) {
    case "A":
      return "text-verified";
    case "D":
    case "U":
      return "text-danger";
    case "M":
    case "T":
      return "text-warn";
    default:
      return "text-muted";
  }
}

function ChangesList(props: {
  title: string;
  testID: string;
  entries: ChangesEntry[];
  total: number;
  truncated: boolean;
}) {
  return (
    <View testID={props.testID} class="min-w-0 gap-1">
      <View class="flex-row items-center justify-between">
        <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
          {props.title}
        </Text>
        <Text class="text-[10px] tabular-nums text-muted">{props.total}</Text>
      </View>
      <If when={props.entries.length === 0}>
        <Text class="text-[10px] leading-4 text-muted">
          No complete entries returned.
        </Text>
      </If>
      <Each of={props.entries} key={(entry) => `${entry.code}:${entry.path}`}>
        {(entry) => (
          <View
            class="min-w-0 flex-row items-center gap-1.5"
            accessibilityLabel={`${entry().label} ${entry().path}`}
          >
            <Text
              class={cn(
                "w-3 shrink-0 text-center font-mono text-[10px] font-semibold",
                statusTone(entry().code),
              )}
            >
              {entry().code}
            </Text>
            <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-ink">
              {entry().path}
            </Text>
          </View>
        )}
      </Each>
      <If when={props.truncated}>
        <Text class="text-[10px] leading-4 text-warn">
          Truncated for safety · {props.entries.length} of {props.total} shown
        </Text>
      </If>
    </View>
  );
}

function UntrackedList(props: {
  paths: string[];
  total: number;
  truncated: boolean;
}) {
  return (
    <View testID="room-changes-untracked" class="min-w-0 gap-1">
      <View class="flex-row items-center justify-between">
        <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
          Untracked
        </Text>
        <Text class="text-[10px] tabular-nums text-muted">{props.total}</Text>
      </View>
      <Each of={props.paths} key={(path) => path}>
        {(path) => (
          <View class="min-w-0 flex-row items-center gap-1.5">
            <Text class="w-3 shrink-0 text-center font-mono text-[10px] text-muted">
              ?
            </Text>
            <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-ink">
              {path()}
            </Text>
          </View>
        )}
      </Each>
      <If when={props.truncated}>
        <Text class="text-[10px] leading-4 text-warn">
          Truncated for safety · {props.paths.length} of {props.total} shown
        </Text>
      </If>
    </View>
  );
}

function DiffBlock(props: {
  title: string;
  testID: string;
  section: ChangesDiff;
}) {
  return (
    <View class="min-w-0 gap-1.5">
      <View class="flex-row items-center justify-between gap-2">
        <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
          {props.title}
        </Text>
        <If when={props.section.truncated}>
          <Badge variant="warning" label="Truncated" />
        </If>
      </View>
      <View class="min-w-0 rounded-md border border-rule bg-surface p-2">
        <Text
          testID={props.testID}
          class="min-w-0 font-mono text-[10px] leading-4 text-ink"
        >
          {props.section.text}
        </Text>
      </View>
      <If when={props.section.truncated}>
        <Text class="text-[10px] leading-4 text-warn">
          Diff truncated for safety; first 32 KiB shown.
        </Text>
      </If>
    </View>
  );
}

/**
 * On-demand local Git working surface for the current Thread Run. Nothing is
 * read until the rail section is opened; changes are local state, never
 * attributed to an agent.
 */
export function RoomChanges(props: {
  threadId: string;
  runs: Run[];
  mode?: "rail" | "surface";
  onOpen?: () => void;
}) {
  const surface = () => props.mode === "surface";
  const open = signal(props.mode === "surface");
  const reloadVersion = signal(0);
  const loading = signal(false);
  const error = signal("");
  const data = signal<RoomChangesData | null>(null);
  const diffOpen = signal(false);

  // Freeze the chosen directory while inspecting it: a different participant
  // finishing in the background must not replace the diff under the cursor.
  const chosenId = signal("");
  const candidates = computed(() => props.runs.filter(run => run.thread_id === props.threadId && !!run.cwd?.trim()));
  const activeRun = computed(() => chosenId()
    ? candidates().find(run => run.id === chosenId()) ?? null
    : runForChanges(props.threadId, candidates()));
  const activeRunId = computed(() => activeRun()?.id ?? "");
  const requestKey = computed(() => {
    const runId = activeRunId();
    if ((!open() && !surface()) || !runId) return "";
    return `${props.threadId}\n${runId}\n${reloadVersion()}`;
  });

  const branch = computed(() => data()?.branch ?? null);
  const staged = computed(() => data()?.staged ?? []);
  const unstaged = computed(() => data()?.unstaged ?? []);
  const untrackedFiles = computed(() => data()?.untracked ?? []);
  const stagedTotal = computed(() => data()?.staged_total ?? staged().length);
  const unstagedTotal = computed(
    () => data()?.unstaged_total ?? unstaged().length,
  );
  const untrackedTotal = computed(
    () => data()?.untracked_total ?? untrackedFiles().length,
  );
  const totalChanges = computed<number | null>(() => {
    if (data() === null) return null;
    return stagedTotal() + unstagedTotal() + untrackedTotal();
  });
  const stagedTruncated = computed(
    () => data()?.truncated?.staged === true,
  );
  const unstagedTruncated = computed(
    () => data()?.truncated?.unstaged === true,
  );
  const untrackedTruncated = computed(
    () => data()?.truncated?.untracked === true,
  );
  const stagedDiff = computed<ChangesDiff>(
    () => data()?.diff?.staged ?? { text: "", truncated: false },
  );
  const unstagedDiff = computed<ChangesDiff>(
    () => data()?.diff?.unstaged ?? { text: "", truncated: false },
  );
  const hasDiff = computed(
    () => stagedDiff().text.length > 0 || unstagedDiff().text.length > 0,
  );

  let generation = 0;
  effect(() => {
    const key = requestKey();
    const current = ++generation;
    const threadId = untracked(() => props.threadId);
    const runId = untracked(() => activeRunId());
    untracked(() => {
      data.set(null);
      error.set("");
      loading.set(false);
      diffOpen.set(false);
      if (key.length > 0) loading.set(true);
    });
    if (key.length === 0 || threadId.length === 0 || runId.length === 0) {
      return () => {
        generation += 1;
      };
    }
    void (async () => {
      try {
        const result = await threadCall<RoomChangesData>({
          op: "attention_changes",
          thread: threadId,
          run_id: runId,
        });
        if (current !== generation) return;
        untracked(() => {
          data.set(result);
          loading.set(false);
        });
      } catch (cause) {
        if (current !== generation) return;
        untracked(() => {
          error.set(shortError(cause, "Could not read local Git state"));
          loading.set(false);
        });
      }
    })();
    return () => {
      generation += 1;
    };
  });

  const refresh = () => {
    reloadVersion.update((value) => value + 1);
  };

  return (
    <View
      testID={surface() ? "surface-changes" : "room-changes"}
      class={cn("min-w-0 w-full flex-col", surface() ? "min-h-0 flex-1" : "shrink-0 border-t border-rule")}
    >
      <View
        testID="room-changes-toggle"
        role="button"
        accessibilityLabel={open() ? "Collapse Changes" : "Expand Changes"}
        accessibilityState={{ expanded: open() }}
        onPress={() => {
          if (surface()) return;
          chosenId.set(open() ? "" : (activeRun()?.id ?? ""));
          open.set(!open());
        }}
        class="flex-row items-center justify-between px-3 py-2 active:opacity-80"
      >
        <View class="flex-row items-center gap-1.5">
          <Icon
            name={open() ? "ChevronDown" : "ChevronRight"}
            size={12}
            tone="muted"
          />
          <Text class="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">
            Changes
          </Text>
        </View>
        <View class="flex-row items-center gap-1.5">
          <If when={totalChanges() !== null}>
            <Text
              testID="room-changes-count"
              class="text-[10px] tabular-nums text-muted"
            >
              {totalChanges() === 0 ? "clean" : `${totalChanges()}`}
            </Text>
          </If>
          <Icon name="GitBranch" size={11} tone="muted" />
        </View>
      </View>

      <If when={open() || surface()}>
        <View
          testID="room-changes-body"
          class={surface() ? "min-h-0 flex-1 min-w-0 flex-col" : "min-w-0 flex-col border-t border-rule/70"}
        >
          <ScrollArea
            testID="room-changes-scroll"
            class={surface() ? "min-h-0 flex-1" : "max-h-[240px] w-full"}
            contentClass="gap-2 px-3 py-2"
          >
            <View class="min-w-0 flex-row items-center justify-between gap-2">
              <Text class="min-w-0 flex-1 truncate text-[10px] text-muted">
                Local Git state · read-only
              </Text>
              <Button
                variant="ghost"
                size="sm"
                class="h-6 px-1.5"
                accessibilityLabel="Refresh local Git state"
                testID={surface() ? "surface-changes-refresh" : "room-changes-refresh"}
                disabled={loading() || activeRun() === null}
                onPress={refresh}
              >
                <Icon name="RefreshCw" size={11} tone="muted" />
              </Button>
              <If when={!surface() && props.onOpen !== undefined}>
                <Button
                  variant="ghost"
                  size="sm"
                  class="h-6 px-1.5"
                  accessibilityLabel="Open Changes in the main view"
                  testID="room-changes-open"
                  onPress={() => props.onOpen?.()}
                >
                  <Icon name="ArrowUpRight" size={11} tone="muted" />
                  <Text class="text-[11px] text-muted">Open</Text>
                </Button>
              </If>
            </View>

            <If when={candidates().length > 1}>
              <Each of={candidates()} key={run => run.id}>
                {run => <View role="button" testID={`changes-run-${run().id}`}
                  accessibilityLabel={`Inspect ${run().participant} in ${run().cwd}`}
                  accessibilityState={{ selected: run().id === activeRunId() }}
                  onPress={() => chosenId.set(run().id)}
                  class={cn("px-2 py-1 rounded-sm hover:bg-surface", run().id === activeRunId() && "bg-selection")}>
                  <Text class="text-[11px] text-ink truncate">{run().participant} · {run().cwd}</Text>
                </View>}
              </Each>
            </If>
            <If when={activeRun() === null}>
              <Text
                testID="room-changes-no-run"
                class="text-[11px] leading-4 text-muted"
              >
                No local Run with a working directory is recorded for this
                Thread.
              </Text>
            </If>
            <If when={activeRun() !== null}>
              <Text testID="room-changes-run" class="truncate text-[10px] text-muted">
                Run {activeRun()?.provider ?? "local"} ·{" "}
                {(activeRun()?.id ?? "").slice(0, 8)} · not attributed to an
                agent
              </Text>
            </If>

            <If when={activeRun() !== null && loading()}>
              <Text
                testID="room-changes-loading"
                class="text-[11px] leading-4 text-muted"
              >
                Reading local Git state…
              </Text>
            </If>

            <If when={error().length > 0}>
              <View class="min-w-0 gap-1.5">
                <Text
                  testID={surface() ? "surface-changes-error" : "room-changes-error"}
                  class="text-[10px] leading-4 text-danger"
                >
                  {error()}
                </Text>
                <Button
                  variant="outline"
                  size="sm"
                  class="h-6 px-2"
                  testID="room-changes-retry"
                  onPress={refresh}
                >
                  <Text class="text-[10px] font-medium">Retry</Text>
                </Button>
              </View>
            </If>

            <If when={data() !== null}>
              <View class="min-w-0 gap-1 rounded-md border border-rule bg-card px-2 py-1.5">
                <View class="min-w-0 flex-row items-center gap-1.5">
                  <Icon name="GitBranch" size={11} tone="muted" />
                  <Text
                    testID={surface() ? "surface-changes-branch" : "room-changes-branch"}
                    class="min-w-0 flex-1 truncate font-mono text-[11px] font-medium text-ink"
                  >
                    {branchLabel(branch())}
                  </Text>
                </View>
                <If when={branchDetail(branch()).length > 0}>
                  <Text
                    testID="room-changes-branch-detail"
                    class="min-w-0 truncate text-[10px] text-muted"
                  >
                    {branchDetail(branch())}
                  </Text>
                </If>
              </View>

              <If when={totalChanges() === 0}>
                <Text
                  testID={surface() ? "surface-changes-empty" : "room-changes-clean"}
                  class="text-[10px] leading-4 text-muted"
                >
                  Working tree clean.
                </Text>
              </If>

              <If when={stagedTotal() > 0 || staged().length > 0}>
                <ChangesList
                  title="Staged"
                  testID="room-changes-staged"
                  entries={staged()}
                  total={stagedTotal()}
                  truncated={stagedTruncated()}
                />
              </If>
              <If when={unstagedTotal() > 0 || unstaged().length > 0}>
                <ChangesList
                  title="Working tree"
                  testID="room-changes-unstaged"
                  entries={unstaged()}
                  total={unstagedTotal()}
                  truncated={unstagedTruncated()}
                />
              </If>
              <If when={untrackedTotal() > 0 || untrackedFiles().length > 0}>
                <UntrackedList
                  paths={untrackedFiles()}
                  total={untrackedTotal()}
                  truncated={untrackedTruncated()}
                />
              </If>

              <If when={surface() && hasDiff()}>
                <View testID="surface-changes-diffs" class="min-w-0 gap-2">
                  <If when={stagedDiff().text.length > 0}>
                    <DiffBlock title="Staged diff" testID="surface-changes-diff-staged" section={stagedDiff()} />
                  </If>
                  <If when={unstagedDiff().text.length > 0}>
                    <DiffBlock title="Working tree diff" testID="surface-changes-diff-unstaged" section={unstagedDiff()} />
                  </If>
                </View>
              </If>
              <View class="min-w-0 flex-row items-center gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  class="h-6 px-2"
                  testID={surface() ? "surface-changes-diff-open" : "room-changes-diff-open"}
                  disabled={!hasDiff()}
                  onPress={() => diffOpen.set(true)}
                >
                  <Icon name="GitCompare" size={11} tone="muted" />
                  <Text class="text-[10px] font-medium">Inspect diff</Text>
                </Button>
                <If when={!hasDiff()}>
                  <Text class="min-w-0 flex-1 truncate text-[10px] text-muted">
                    No tracked diff
                  </Text>
                </If>
              </View>
            </If>
          </ScrollArea>
        </View>
      </If>

      <Modal
        open={diffOpen()}
        title="Local changes diff"
        description="Read-only Git diff from the Run working directory. Local changes are not attributed to an agent."
        onOpenChange={(next) => {
          if (!next) diffOpen.set(false);
        }}
        footer={
          <Button variant="outline" onPress={() => diffOpen.set(false)}>
            <Text class="text-[13px] font-medium">Close</Text>
          </Button>
        }
      >
        <ScrollArea class="max-h-[420px]" contentClass="gap-3">
          <If when={stagedDiff().text.length > 0}>
            <DiffBlock
              title="Staged diff"
              testID="room-changes-staged-diff"
              section={stagedDiff()}
            />
          </If>
          <If when={unstagedDiff().text.length > 0}>
            <DiffBlock
              title="Working tree diff"
              testID="room-changes-unstaged-diff"
              section={unstagedDiff()}
            />
          </If>
          <If when={!hasDiff()}>
            <Text class="text-[11px] leading-4 text-muted">
              No tracked diff to inspect. Untracked files are listed in Changes.
            </Text>
          </If>
        </ScrollArea>
      </Modal>
    </View>
  );
}


/** Full-width Changes Surface for the foreground Thread. */
export function ChangesSurface(props: { threadId: string; runs: Run[] }) {
  return <RoomChanges threadId={props.threadId} runs={props.runs} mode="surface" />;
}
