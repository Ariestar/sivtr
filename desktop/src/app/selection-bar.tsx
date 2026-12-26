import { computed, signal, Text, View } from "nsh";
import { errorTextOr } from "../console/common";
import { threadCall, type Thread } from "../lib/thread";
import { navigate, route } from "./router";
import {
  clearSelection,
  selectedTurns,
  selectionSources,
} from "./selection-state";
import {
  refreshSpaces,
  requestThreadRefresh,
  requestThreadShare,
} from "./thread-state";
import { Button, IconButton } from "../ui/button";
import { Modal } from "../ui/dialog";
import { Icon } from "../ui/icon";
import { TextInput } from "../ui/input";
import { ScrollArea } from "../ui/scroll";
import { toast } from "../ui/toast";

function shortError(error: unknown, fallback: string): string {
  return errorTextOr(error, fallback).replace(/^Request failed \(\d+\):?\s*/, "");
}

/** Cross-Thread Turn selection actions shared by the workbench shell. */
export function ThreadSelectionBar() {
  const count = computed(() => selectedTurns().length);
  const threadCount = computed(
    () => new Set(selectedTurns().map((item) => item.threadId)).size,
  );
  const summarised = computed(() =>
    selectedTurns()
      .slice(0, 2)
      .map((item) => item.preview)
      .filter(Boolean)
      .join(" · "),
  );
  const composeMode = signal<"thread" | "share" | null>(null);
  const composeTitle = signal("");
  const mergeOpen = signal(false);
  const mergeTarget = signal("");
  const busy = signal(false);

  function currentSpace(): string {
    const current = route();
    return current.name === "space" ? current.spaceId : "personal";
  }

  function openCompose(mode: "thread" | "share") {
    if (count() === 0) return;
    composeMode.set(mode);
    composeTitle.set("");
  }

  function openMerge() {
    if (count() === 0) return;
    const current = route();
    mergeTarget.set(
      current.name === "space" && current.threadId ? current.threadId : "",
    );
    mergeOpen.set(true);
  }

  async function submitCompose() {
    const mode = composeMode();
    const sources = selectionSources();
    if (!mode || sources.length === 0 || busy()) return;
    busy.set(true);
    try {
      const result = await threadCall<{ thread?: Thread }>({
        op: "thread_compose",
        title:
          composeTitle().trim() ||
          (mode === "share" ? "Selection snapshot" : "Composed Thread"),
        message: "composed from selection",
        sources,
      });
      const created = result.thread;
      clearSelection();
      composeMode.set(null);
      toast.success(
        mode === "share"
          ? "Snapshot Thread created — review Share to publish it"
          : "Thread created from selected Turns",
      );
      requestThreadRefresh();
      void refreshSpaces();
      if (created?.id) {
        navigate({
          name: "space",
          spaceId: created.space_id || currentSpace(),
          view: "threads",
          threadId: created.id,
          tab: "workline",
        });
        if (mode === "share") requestThreadShare();
      }
    } catch (error) {
      toast.error(shortError(error, "Could not compose selected Turns"));
    } finally {
      busy.set(false);
    }
  }

  async function submitMerge() {
    const target = mergeTarget().trim();
    if (!target) {
      toast.info("Enter the target Thread id");
      return;
    }
    const sources = selectionSources().filter((source) => source.thread !== target);
    if (sources.length === 0) {
      toast.info("Select Turns from a different Thread to merge");
      return;
    }
    if (busy()) return;
    busy.set(true);
    try {
      const result = await threadCall<{ thread?: Thread }>({
        op: "thread_merge",
        thread: target,
        message: "merged selection",
        sources,
      });
      clearSelection();
      mergeOpen.set(false);
      toast.success("Merged selected Turns into a new Version");
      requestThreadRefresh();
      void refreshSpaces();
      navigate({
        name: "space",
        spaceId: result.thread?.space_id || currentSpace(),
        view: "threads",
        threadId: target,
        tab: "workline",
      });
    } catch (error) {
      toast.error(shortError(error, "Could not merge selected Turns"));
    } finally {
      busy.set(false);
    }
  }

  return (
    <View class="shrink-0">
      <If when={count() > 0}>
        <View
          testID="selection-bar"
          class="h-11 shrink-0 flex-row items-center gap-2 border-t border-rule bg-surface px-3"
        >
          <Icon name="Check" size={13} tone="ink" />
          <Text
            class="shrink-0 text-[12px] font-medium text-ink"
            testID="selection-count"
          >
            {count()} Turn(s) · {threadCount()} Thread(s)
          </Text>
          <Text class="min-w-0 flex-1 shrink truncate text-[11px] text-muted">
            {summarised()}
          </Text>
          <Button
            variant="outline"
            size="sm"
            testID="selection-compose"
            disabled={busy()}
            onPress={() => openCompose("thread")}
          >
            <Text class="text-[12px] font-medium">Compose Thread</Text>
          </Button>
          <Button
            variant="outline"
            size="sm"
            testID="selection-merge"
            disabled={busy()}
            onPress={openMerge}
          >
            <Text class="text-[12px] font-medium">Merge into…</Text>
          </Button>
          <Button
            variant="primary"
            size="sm"
            testID="selection-share"
            disabled={busy()}
            onPress={() => openCompose("share")}
          >
            <Text class="text-[12px] font-medium">Share Selection</Text>
          </Button>
          <IconButton
            icon="X"
            label="Clear Turn selection"
            testID="selection-clear"
            class="h-7 w-7"
            onPress={clearSelection}
          />
        </View>
      </If>

      <Modal
        open={composeMode() !== null}
        title={
          composeMode() === "share"
            ? "Snapshot & share selection"
            : "Compose Thread from selection"
        }
        description={
          composeMode() === "share"
            ? "Creates an immutable Version snapshot Thread from the selected Turns, then opens Share to review the disclosure."
            : "Creates a new Thread whose initial multi-parent Version contains the selected Turns in order."
        }
        onOpenChange={(open) => {
          if (!open && !busy()) composeMode.set(null);
        }}
        footer={
          <View class="flex-row gap-2">
            <Button
              variant="outline"
              disabled={busy()}
              onPress={() => composeMode.set(null)}
            >
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="selection-compose-confirm"
              disabled={busy()}
              busy={busy()}
              onPress={() => {
                void submitCompose();
              }}
            >
              <Text class="text-[13px] font-medium">
                {composeMode() === "share"
                  ? "Create snapshot & open Share"
                  : "Create Thread"}
              </Text>
            </Button>
          </View>
        }
      >
        <View class="gap-2.5">
          <View class="gap-1">
            <Text class="text-[12px] font-medium text-ink">Title</Text>
            <TextInput
              testID="selection-compose-title"
              accessibilityLabel="Composed Thread title"
              placeholder={
                composeMode() === "share" ? "Selection snapshot" : "Composed Thread"
              }
              value={composeTitle()}
              onChange={composeTitle.set}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[11px] text-muted">
              {count()} Turn(s) from {threadCount()} Thread(s), in selection order
            </Text>
            <ScrollArea class="max-h-44" contentClass="gap-1">
              <Each of={selectedTurns()} key={(item) => item.key}>
                {(item) => (
                  <View class="flex-row items-center gap-2 border-b border-rule/60 py-1">
                    <Text class="min-w-0 shrink truncate text-[11px] text-muted">
                      {item().threadTitle}
                    </Text>
                    <Text class="font-mono text-[10px] text-muted">
                      #{item().number ?? "?"}
                    </Text>
                    <Text class="min-w-0 flex-1 shrink truncate text-[11px] text-ink">
                      {item().preview}
                    </Text>
                  </View>
                )}
              </Each>
            </ScrollArea>
          </View>
        </View>
      </Modal>

      <Modal
        open={mergeOpen()}
        title="Merge selection into Thread"
        description="Creates a new Version on the target Thread from the selected Turns. Prefix-breaking edits start a new agent session."
        onOpenChange={(open) => {
          if (!open && !busy()) mergeOpen.set(false);
        }}
        footer={
          <View class="flex-row gap-2">
            <Button
              variant="outline"
              disabled={busy()}
              onPress={() => mergeOpen.set(false)}
            >
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              testID="selection-merge-confirm"
              disabled={busy()}
              busy={busy()}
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
            <Text class="text-[12px] font-medium text-ink">Target Thread id</Text>
            <TextInput
              testID="selection-merge-target"
              accessibilityLabel="Merge target Thread"
              placeholder="Thread id"
              value={mergeTarget()}
              onChange={mergeTarget.set}
            />
          </View>
          <Text class="text-[11px] text-muted">
            Turns selected from the target Thread itself are skipped.
          </Text>
        </View>
      </Modal>
    </View>
  );
}
