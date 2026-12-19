import { computed, linkedSignal, Scroll, Text, View } from "nsh";
import type { StudioItem, StudioMark } from "../lib/studio";
import {
  buildReadingEntries,
  type StudioReadingEntry,
} from "../lib/studio-editor";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Tip } from "./studio-parts";

export type StudioReaderProps = {
  items: StudioItem[];
  marks: StudioMark[];
  busy?: boolean;
  onFocusPosition?: (position: number) => void;
  onToggleFold?: (position: number) => void;
};

function foldedSummary(entry: StudioReadingEntry): string {
  const firstLine = entry.body.replace(/\s+/g, " ").trim();
  if (!firstLine) return "No text body.";
  return firstLine.length > 140 ? `${firstLine.slice(0, 140)}…` : firstLine;
}

function ReaderEntryRow(props: {
  entry: StudioReadingEntry;
  locallyExpanded: boolean;
  busy: boolean;
  onFocusPosition?: (position: number) => void;
  onToggleFold?: (position: number) => void;
  onToggleLocal: (position: number) => void;
}) {
  const foldMark = () => props.entry.marks.some((mark) => mark.kind === "fold");
  const hidden = () => foldMark() && !props.locallyExpanded;
  const pinned = () => props.entry.marks.some((mark) => mark.kind === "pin");
  const bookmarked = () => props.entry.marks.some((mark) => mark.kind === "bookmark");
  const comments = () => props.entry.marks.filter((mark) => mark.kind === "comment" && mark.label);

  return (
    <View class="gap-1.5 border-b border-rule py-3 last:border-b-0" testID={`reader-item-${props.entry.position}`}>
      <View class="flex-row flex-wrap items-center gap-2">
        <Text class="font-mono text-[11px] tabular-nums text-muted">{`#${props.entry.position}`}</Text>
        <Badge>
          <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-muted">
            {props.entry.roleLabel}
          </Text>
        </Badge>
        <Text class="min-w-0 flex-1 shrink truncate text-xs font-medium text-ink">{props.entry.title}</Text>
        <If when={foldMark()}>
          <Badge>
            <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-muted">
              {hidden() ? "Folded" : "Folded · open"}
            </Text>
          </Badge>
        </If>
        <If when={pinned()}>
          <Badge class="border-accent/40 bg-accent/10">
            <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-accent">Pinned</Text>
          </Badge>
        </If>
        <If when={bookmarked()}>
          <Badge class="border-accent/40 bg-accent/10">
            <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em] text-accent">Bookmarked</Text>
          </Badge>
        </If>
        <View class="ml-auto flex-row flex-wrap items-center gap-1">
          <If when={props.onFocusPosition}>
            <Button
              size="sm"
              variant="ghost"
              class="h-7 px-2"
              onPress={() => props.onFocusPosition?.(props.entry.position)}
            >
              <Text class="text-xs font-medium">Focus</Text>
            </Button>
          </If>
          <If when={foldMark() && props.onToggleFold}>
            <Tip text="Remove the saved fold mark from this revision">
              <Button
                size="sm"
                variant="ghost"
                class="h-7 px-2"
                disabled={props.busy}
                onPress={() => props.onToggleFold?.(props.entry.position)}
              >
                <Text class="text-xs font-medium">Unfold mark</Text>
              </Button>
            </Tip>
          </If>
          <If when={foldMark()}>
            <Button
              size="sm"
              variant="outline"
              class="h-7 px-2"
              onPress={() => props.onToggleLocal(props.entry.position)}
            >
              <Icon name={hidden() ? "ChevronRight" : "ChevronDown"} size={12} tone="ink" />
              <Text class="text-xs font-medium">
                {hidden() ? "Read" : props.locallyExpanded ? "Collapse locally" : "Open"}
              </Text>
            </Button>
          </If>
        </View>
      </View>
      <Text class="font-mono text-[11px] text-muted">{props.entry.meta}</Text>
      <If when={props.entry.pair.role}>
        <View class="flex-row items-start gap-1.5 rounded-sm bg-surface px-2.5 py-1.5">
          <If
            when={props.entry.pair.pairedPositions.length > 0}
            else={
              <View class="flex-row items-start gap-1.5">
                <Icon name="Unlink" size={12} tone="muted" class="mt-0.5" />
                <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">
                  {props.entry.pair.hint ?? "No paired call or result found."}
                </Text>
              </View>
            }
          >
            <View class="flex-row items-start gap-1.5">
              <Icon name="Link2" size={12} tone="muted" class="mt-0.5" />
              <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">
                {`${props.entry.pair.role === "call" ? "Tool call" : "Tool result"} paired with `}
                <Text class="font-mono text-ink">
                  {props.entry.pair.pairedPositions.map((position) => `#${position}`).join(", ")}
                </Text>
                {" by call_id "}
                <Text class="font-mono text-ink">{props.entry.pair.pairingId}</Text>
                {"."}
              </Text>
            </View>
          </If>
        </View>
      </If>
      <If when={hidden()}>
        <View class="rounded-sm bg-surface px-2.5 py-1.5">
          <Text class="text-[11px] leading-5 text-muted">
            {`Folded: ${foldedSummary(props.entry)}`}
          </Text>
        </View>
      </If>
      <If when={!hidden()}>
        <If
          when={props.entry.body}
          else={<Text class="text-xs text-muted">No readable text body for this item.</Text>}
        >
          <Text class="text-xs leading-relaxed text-ink/90">
            {props.entry.body}
          </Text>
        </If>
      </If>
      <If when={comments().length > 0}>
        <View class="gap-0.5 border-l-2 border-rule pl-2">
          <Each of={comments()} key={(mark, index) => `${mark.index}-${mark.kind}-${index}`}>
            {(mark) => (
              <Text class="text-[11px] leading-5 text-muted">{`Comment: ${mark().label}`}</Text>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

export function StudioReader(props: StudioReaderProps) {
  const expandedLocally = linkedSignal<number[]>(() => {
    props.items;
    props.marks;
    return [];
  });
  const entries = computed(() => buildReadingEntries(props.items, props.marks));
  const folded = computed(() => entries().filter((entry) => entry.folded).map((entry) => entry.position));

  function toggleLocal(position: number) {
    expandedLocally.update((current) =>
      current.includes(position)
        ? current.filter((entry) => entry !== position)
        : [...current, position],
    );
  }

  return (
    <View class="gap-3" testID="studio-reader">
      <View class="flex-row flex-wrap items-center gap-2">
        <View class="flex-row items-center gap-1.5">
          <Icon name="BookOpen" size={14} tone="muted" />
          <Text class="font-mono text-[11px] tabular-nums text-muted">
            {`${entries().length} item(s) · ${folded().length} folded`}
          </Text>
        </View>
        <View class="ml-auto flex-row flex-wrap items-center gap-1">
          <Tip text="Read all folded items without changing saved fold marks">
            <Button
              size="sm"
              variant="ghost"
              class="h-7"
              disabled={folded().length === 0}
              onPress={() => expandedLocally.set([...folded()])}
            >
              <Text class="text-xs font-medium">Expand all locally</Text>
            </Button>
          </Tip>
          <Tip text="Follow saved fold marks again">
            <Button
              size="sm"
              variant="ghost"
              class="h-7"
              disabled={expandedLocally().length === 0}
              onPress={() => expandedLocally.set([])}
            >
              <Text class="text-xs font-medium">Restore folds</Text>
            </Button>
          </Tip>
        </View>
      </View>
      <Text class="text-[11px] leading-5 text-muted">
        Reads every item in order. Folding only changes this reading view: it never excludes items, edits the revision,
        or changes the preview.
      </Text>
      <Scroll class="max-h-[520px] shrink-0 border-y border-rule" contentClass="grow">
        <If
          when={entries().length > 0}
          else={
            <View class="px-3 py-6">
              <Text class="text-center text-xs text-muted">This revision has no items to read.</Text>
            </View>
          }
        >
          <Each of={entries()} key={(entry) => entry.position}>
            {(entry) => (
              <ReaderEntryRow
                entry={entry()}
                locallyExpanded={expandedLocally().includes(entry().position)}
                busy={props.busy ?? false}
                onFocusPosition={props.onFocusPosition}
                onToggleFold={props.onToggleFold}
                onToggleLocal={toggleLocal}
              />
            )}
          </Each>
        </If>
      </Scroll>
    </View>
  );
}
