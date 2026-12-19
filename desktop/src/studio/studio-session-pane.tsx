import { computed, Scroll, Text, View } from "nsh";
import {
  revisionLabel,
  studioItemBody,
  type StudioItem,
} from "../lib/studio";
import {
  allPositions,
  buildToolPairMap,
  invertSelection,
  itemDisplayTitle,
  normalizeSelection,
} from "../lib/studio-editor";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { StudioItemList } from "./studio-item-list";
import { Tip } from "./studio-parts";
import type { StudioSourcePane } from "./studio-workbench-state";

export type { StudioSourcePane };

const PANE_PREVIEW_LIMIT = 1_600;

function panePreviewText(item: StudioItem): string {
  const body = studioItemBody(item);
  if (!body) return "No text projection for this item; add it to the draft to inspect its raw value.";
  return body.length > PANE_PREVIEW_LIMIT
    ? `${body.slice(0, PANE_PREVIEW_LIMIT)}\n… [truncated for preview]`
    : body;
}

export function StudioPanePreview(props: { item: StudioItem | null }) {
  return (
    <If
      when={props.item}
      else={
        <View class="border-t border-rule px-3 py-3">
          <Text class="text-[11px] leading-5 text-muted">
            Select or focus an item in this pane to preview its text beside the other sessions.
          </Text>
        </View>
      }
    >
      {(item) => (
        <View class="border-t border-rule">
          <View class="flex-row flex-wrap items-center gap-2 border-b border-rule/70 bg-surface/40 px-3 py-1.5">
            <Icon name="Eye" size={12} tone="muted" />
            <Text class="min-w-0 flex-1 shrink truncate text-xs font-medium text-ink">
              {itemDisplayTitle(item())}
            </Text>
            <Text class="shrink-0 font-mono text-[11px] text-muted">
              {`${item().kind} · origin #${item().index}`}
            </Text>
          </View>
          <Scroll class="max-h-40 shrink-0 bg-surface/30" contentClass="px-3 py-2">
            <Text class="font-mono text-[11px] leading-5 text-ink/85">
              {panePreviewText(item())}
            </Text>
          </Scroll>
        </View>
      )}
    </If>
  );
}

export type StudioSourcePaneCardProps = {
  pane: StudioSourcePane;
  linkPairs: boolean;
  busy: boolean;
  className?: string;
  onSelectionChange: (selected: number[], focus: number) => void;
  onRemove: () => void;
  onCopy: () => void;
  onAddToCompose: () => void;
};

export function StudioSourcePaneCard(props: StudioSourcePaneCardProps) {
  const pairMap = computed(() => buildToolPairMap(props.pane.items));
  const focusedItem = computed<StudioItem | null>(() =>
    props.pane.focus >= 0 && props.pane.focus < props.pane.items.length
      ? props.pane.items[props.pane.focus]
      : null,
  );
  const selected = computed(() => normalizeSelection(props.pane.selected, props.pane.items.length));

  function setSelection(next: number[]) {
    props.onSelectionChange(normalizeSelection(next, props.pane.items.length), props.pane.focus);
  }

  return (
    <View
      class={cn("min-w-0 bg-card", props.className)}
      accessibilityLabel={`Session pane ${props.pane.source}`}
      testID={`studio-pane-${props.pane.source}`}
    >
      <View class="flex-row flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
        <Badge label="Session" />
        <Tip text={props.pane.source} class="min-w-0 flex-1 shrink flex-row">
          <Text class="min-w-0 flex-1 shrink truncate font-mono text-[11px] text-ink">
            {props.pane.source}
          </Text>
        </Tip>
        <Text class="font-mono text-[11px] tabular-nums text-muted">
          {revisionLabel(props.pane.revision)}
        </Text>
        <Tip text="Close this session pane; captured revisions stay untouched">
          <View
            class="h-6 w-6 shrink-0 flex-row items-center justify-center rounded-sm active:opacity-70"
            role="button"
            accessibilityLabel={`Close session pane ${props.pane.source}`}
            disabled={props.busy}
            onPress={() => {
              if (!props.busy) props.onRemove();
            }}
          >
            <Icon name="X" size={14} tone="muted" />
          </View>
        </Tip>
      </View>
      <View class="flex-row flex-wrap items-center gap-1 border-b border-rule bg-surface/40 px-3 py-1.5">
        <Text class="font-mono text-[11px] tabular-nums text-muted">
          {`${props.pane.items.length} item(s) · ${selected().length} selected`}
        </Text>
        <View class="ml-auto flex-row flex-wrap items-center gap-1">
          <Button
            size="sm"
            variant="ghost"
            class="h-7"
            disabled={props.pane.items.length === 0}
            onPress={() => setSelection(allPositions(props.pane.items.length))}
          >
            <Text class="text-xs font-medium">All</Text>
          </Button>
          <Button
            size="sm"
            variant="ghost"
            class="h-7"
            disabled={selected().length === 0}
            onPress={() => setSelection([])}
          >
            <Text class="text-xs font-medium">None</Text>
          </Button>
          <Button
            size="sm"
            variant="ghost"
            class="h-7"
            disabled={props.pane.items.length === 0}
            onPress={() => setSelection(invertSelection(selected(), props.pane.items.length))}
          >
            <Text class="text-xs font-medium">Invert</Text>
          </Button>
        </View>
      </View>
      <StudioItemList
        items={props.pane.items}
        selected={selected()}
        focus={props.pane.focus}
        pairMap={pairMap()}
        linkPairs={props.linkPairs}
        busy={props.busy}
        label={`Session ${props.pane.source} items`}
        emptyMessage="This captured session has no items."
        class="max-h-72"
        onStateChange={(state) => props.onSelectionChange(state.selected, state.focus)}
      />
      <StudioPanePreview item={focusedItem()} />
      <View class="flex-row flex-wrap items-center gap-1 border-t border-rule px-3 py-2">
        <Button
          size="sm"
          variant="outline"
          class="h-7"
          disabled={props.busy || selected().length === 0}
          onPress={props.onCopy}
        >
          <Icon name="Copy" size={14} tone="ink" />
          <Text class="text-xs font-medium">Copy selection</Text>
        </Button>
        <Tip text="Add this whole captured revision to the compose queue">
          <Button
            size="sm"
            variant="ghost"
            class="h-7"
            disabled={props.busy || props.pane.items.length === 0}
            onPress={props.onAddToCompose}
          >
            <Icon name="Layers" size={14} tone="ink" />
            <Text class="text-xs font-medium">Add to compose</Text>
          </Button>
        </Tip>
        <Text
          class={cn(
            "ml-auto text-[11px] leading-4 text-muted",
            selected().length === 0 && "opacity-70",
          )}
        >
          Captured panes are read-only; copy items into the draft or compose.
        </Text>
      </View>
    </View>
  );
}
