import { Text, View } from "nsh";
import {
  revisionLabel,
  type StudioCheckpoint,
  type StudioDiff,
  type StudioHistoryEntry,
  type StudioView,
} from "../lib/studio";
import { Button } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon } from "../ui/icon";
import { PanelLabel } from "../ui/panel";
import { ErrorNote, Tip } from "./studio-parts";
import { historyDetail } from "./studio-workbench-state";
import { StudioDiffView } from "./studio-diff-view";

export type StudioVersionsPanelProps = {
  views: StudioView[];
  viewsError: string | null;
  history: StudioHistoryEntry[];
  historyName: string | null;
  historyError: string | null;
  checkpoints: StudioCheckpoint[];
  checkpointsError: string | null;
  checkpointName: string;
  onCheckpointNameChange: (value: string) => void;
  onSaveCheckpoint: () => void;
  onRefreshHistory: () => void;
  onRefreshCheckpoints: () => void;
  onLoadView: (view: StudioView) => void;
  onLoadRevision: (entry: StudioHistoryEntry) => void;
  onLoadCheckpoint: (checkpoint: StudioCheckpoint) => void;
  diffResult: {
    left: string;
    right: string;
    changes: StudioDiff["changes"];
  } | null;
  diffStale: boolean;
  canDiff: boolean;
  diffDisabledTitle: string;
  onPreviewDiff: () => void;
  busy: boolean;
};

export function StudioVersionsPanel(props: StudioVersionsPanelProps) {
  return (
    <View class="gap-4" testID="studio-versions-panel">
      <View class="gap-2">
        <View class="flex-row items-center justify-between gap-2">
          <PanelLabel>Saved views</PanelLabel>
        </View>
        <If when={props.viewsError}>
          <ErrorNote message={props.viewsError ?? ""} class="border-0 bg-transparent px-0 py-0" />
        </If>
        <If
          when={props.views.length > 0}
          else={
            <Text class="text-xs leading-5 text-muted">
              No saved views yet. Save the active draft to create one.
            </Text>
          }
        >
          <View class="border-y border-rule">
            <Each of={props.views} key={(view) => view.name}>
              {(view) => (
                <View class="flex-row items-center gap-2 border-b border-rule py-2 last:border-b-0">
                  <Tip
                    text={`Load ${view().name} into the active draft`}
                    class="min-w-0 flex-1 shrink flex-row"
                  >
                    <View
                      class="min-w-0 flex-1 shrink gap-0.5 active:opacity-80"
                      role="button"
                      accessibilityLabel={`Load ${view().name} into the active draft`}
                      onPress={() => {
                        if (!props.busy) props.onLoadView(view());
                      }}
                    >
                      <Text class="truncate text-xs font-medium text-ink">{view().name}</Text>
                      <Text class="font-mono text-[11px] text-muted">{revisionLabel(view().revision)}</Text>
                    </View>
                  </Tip>
                  <Button
                    size="sm"
                    variant="outline"
                    class="h-7"
                    disabled={props.busy}
                    onPress={() => props.onLoadView(view())}
                  >
                    <Text class="text-xs font-medium">Load</Text>
                  </Button>
                </View>
              )}
            </Each>
          </View>
        </If>
      </View>

      <View class="gap-2 border-t border-rule pt-3">
        <View class="flex-row flex-wrap items-center gap-2">
          <PanelLabel>History</PanelLabel>
          <If when={props.historyName}>
            <Text class="min-w-0 flex-1 shrink truncate font-mono text-[11px] text-muted">
              {props.historyName}
            </Text>
          </If>
          <Button
            size="sm"
            variant="ghost"
            class="ml-auto h-7"
            disabled={props.busy}
            onPress={props.onRefreshHistory}
            accessibilityLabel="Refresh history"
          >
            <Icon name="RefreshCw" size={12} tone="muted" />
            <Text class="text-xs font-medium">History</Text>
          </Button>
        </View>
        <If when={props.historyError}>
          <ErrorNote message={props.historyError ?? ""} class="border-0 bg-transparent px-0 py-0" />
        </If>
        <If
          when={props.history.length > 0}
          else={
            <Text class="text-xs leading-5 text-muted">
              Save a named view or load one to see its revisions.
            </Text>
          }
        >
          <View class="border-y border-rule">
            <Each of={props.history} key={(entry, index) => `${entry.revision}-${index}`}>
              {(entry) => (
                <View
                  class="border-b border-rule px-2 py-2 last:border-b-0 hover:bg-surface active:opacity-80"
                  role="button"
                  accessibilityLabel={`Load revision ${revisionLabel(entry().revision)}`}
                  onPress={() => {
                    if (!props.busy) props.onLoadRevision(entry());
                  }}
                >
                  <Text class="font-mono text-[11px] tabular-nums text-ink">
                    {revisionLabel(entry().revision)}
                  </Text>
                  <If when={historyDetail(entry())}>
                    <Text class="truncate font-mono text-[11px] text-muted">{historyDetail(entry())}</Text>
                  </If>
                </View>
              )}
            </Each>
          </View>
        </If>
        <Text class="text-[11px] leading-5 text-muted">
          Loading a historical revision produces an unsaved draft. Save under a new name to fork instead of moving the
          existing view head.
        </Text>
      </View>

      <View class="gap-2 border-t border-rule pt-3">
        <View class="flex-row items-center gap-2">
          <PanelLabel>Checkpoints</PanelLabel>
          <Button
            size="sm"
            variant="ghost"
            class="ml-auto h-7"
            disabled={props.busy}
            onPress={props.onRefreshCheckpoints}
            accessibilityLabel="Refresh checkpoints"
          >
            <Icon name="RefreshCw" size={12} tone="muted" />
            <Text class="text-xs font-medium">Refresh</Text>
          </Button>
        </View>
        <If when={props.checkpointsError}>
          <ErrorNote message={props.checkpointsError ?? ""} class="border-0 bg-transparent px-0 py-0" />
        </If>
        <View class="flex-row items-center gap-1.5">
          <TextInput
            value={props.checkpointName}
            onChange={props.onCheckpointNameChange}
            onSubmit={() => props.onSaveCheckpoint()}
            placeholder="Checkpoint name"
            accessibilityLabel="Checkpoint name"
            maxLength={256}
            class="min-w-0 flex-1"
          />
          <Button
            variant="outline"
            disabled={props.busy || !props.checkpointName.trim()}
            onPress={props.onSaveCheckpoint}
          >
            <Text class="text-xs font-medium">Save</Text>
          </Button>
        </View>
        <If
          when={props.checkpoints.length > 0}
          else={
            <Text class="text-xs leading-5 text-muted">
              No checkpoints yet. Save one to pin the working revision.
            </Text>
          }
        >
          <View class="border-y border-rule">
            <Each of={props.checkpoints} key={(checkpoint) => checkpoint.name}>
              {(checkpoint) => (
                <View class="flex-row items-center gap-2 border-b border-rule py-2 last:border-b-0">
                  <View class="min-w-0 flex-1 shrink gap-0.5">
                    <Text class="truncate text-xs font-medium text-ink">{checkpoint().name}</Text>
                    <Text class="font-mono text-[11px] text-muted">
                      {revisionLabel(checkpoint().revision)}
                    </Text>
                  </View>
                  <Button
                    size="sm"
                    variant="outline"
                    class="h-7"
                    disabled={props.busy}
                    onPress={() => props.onLoadCheckpoint(checkpoint())}
                  >
                    <Text class="text-xs font-medium">Load</Text>
                  </Button>
                </View>
              )}
            </Each>
          </View>
        </If>
        <Text class="text-[11px] leading-5 text-muted">
          Checkpoints pin a revision. Loading one produces an unsaved draft and never moves a view head.
        </Text>
      </View>

      <View class="gap-2 border-t border-rule pt-3">
        <View class="flex-row flex-wrap items-center gap-2">
          <PanelLabel>Diff</PanelLabel>
          <Tip text={props.diffDisabledTitle} class="ml-auto shrink-0 flex-row">
            <Button
              variant="outline"
              disabled={props.busy || !props.canDiff}
              onPress={props.onPreviewDiff}
              accessibilityLabel="Diff vs saved head"
            >
              <Text class="text-xs font-medium">Diff vs saved head</Text>
            </Button>
          </Tip>
        </View>
        <If when={props.diffResult}>
          {(diff) => (
            <StudioDiffView
              left={diff().left}
              right={diff().right}
              changes={diff().changes}
              stale={props.diffStale}
            />
          )}
        </If>
      </View>
    </View>
  );
}
