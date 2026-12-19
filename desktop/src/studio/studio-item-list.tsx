import { effect, keymap, linkedSignal, Scroll, signal, Text, View, type ScrollRef } from "nsh";
import type { KeyEvent, MouseEvent as NshMouseEvent, PressEvent } from "nsh";
import {
  markKindLabel,
  studioItemAt,
  type StudioItem,
  type StudioMark,
} from "../lib/studio";
import {
  addRangeSelection,
  allPositions,
  applyFocusMove,
  clampDraftFocus,
  expandSelectionWithPairs,
  invertSelection,
  itemDisplayTitle,
  listKeyIntent,
  normalizeSelection,
  replaceRangeSelection,
  toggleSelection,
  toggleSelectionWithPairs,
  type ToolPairInfo,
} from "../lib/studio-editor";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Icon, type IconName } from "../ui/icon";
import { CheckBox, Tip } from "./studio-parts";

export type StudioItemListProps = {
  items: StudioItem[];
  selected: number[];
  focus: number;
  marks?: StudioMark[];
  pairMap?: Map<number, ToolPairInfo>;
  foldedPositions?: ReadonlySet<number>;
  reorderable?: boolean;
  busy?: boolean;
  linkPairs?: boolean;
  label: string;
  emptyMessage?: string;
  onStateChange: (state: { selected: number[]; focus: number }) => void;
  onReorder?: (fromPosition: number, toPosition: number) => void;
  onExcludeSelected?: () => void;
  onAnnounce?: (message: string) => void;
  class?: string;
};

type ItemDragValue = { __studioItemDrag: true; from: number };

function isItemDragValue(value: unknown): value is ItemDragValue {
  if (value === null || typeof value !== "object") return false;
  const record = value as Record<string, unknown>;
  return record.__studioItemDrag === true && typeof record.from === "number";
}

function markIcon(kind: StudioMark["kind"]): IconName {
  if (kind === "pin") return "Pin";
  if (kind === "bookmark") return "Bookmark";
  return "Layers";
}

const LIST_CAPTURE_KEYS = [
  "up",
  "down",
  "home",
  "end",
  "space",
  "escape",
  "a",
  "i",
  "x",
  "j",
  "k",
  "alt+up",
  "alt+down",
  "delete",
  "backspace",
];

export function StudioItemList(props: StudioItemListProps) {
  // Anchors and pointer drags are handler-only state; dropTarget drives the
  // visible insertion bar and is a signal so the list rows react to it.
  let anchorRef: number | null = null;
  let pointerDrag: { anchor: number; moved: boolean } | null = null;
  let suppressClick = false;
  let listRef: ScrollRef | null = null;
  const listFocused = signal(false);
  const dropTarget = linkedSignal<{ position: number; side: "before" | "after" } | null>(() => {
    props.items;
    return null;
  });

  const count = () => props.items.length;
  const selectedNow = () => normalizeSelection(props.selected, count());
  const marksNow = () => props.marks ?? [];
  const pairNow = (position: number) => props.pairMap?.get(position);

  effect(() => {
    props.items;
    anchorRef = null;
    pointerDrag = null;
    suppressClick = false;
  });

  function foldedAt(position: number, marks: StudioMark[]): boolean {
    if (props.foldedPositions) return props.foldedPositions.has(position);
    return marks.some((mark) => mark.kind === "fold");
  }

  function normalizedRangeSelection(next: number[]): number[] {
    const bounded = normalizeSelection(next, count());
    return props.linkPairs !== false ? expandSelectionWithPairs(props.items, bounded) : bounded;
  }

  function commitRawSelection(next: number[], nextFocus: number, anchor?: number | null) {
    props.onStateChange({
      selected: normalizeSelection(next, count()),
      focus: clampDraftFocus(nextFocus, count()),
    });
    if (anchor !== undefined) anchorRef = anchor;
  }

  function commitRangeSelection(next: number[], nextFocus: number, anchor?: number | null) {
    props.onStateChange({
      selected: normalizedRangeSelection(next),
      focus: clampDraftFocus(nextFocus, count()),
    });
    if (anchor !== undefined) anchorRef = anchor;
  }

  function toggledSelection(position: number): number[] {
    return props.linkPairs !== false
      ? toggleSelectionWithPairs(props.items, props.selected, position, true)
      : toggleSelection(props.selected, position, count());
  }

  function handleRowPressDown(position: number, event: PressEvent) {
    suppressClick = false;
    const anchor = event.modifiers.shift && anchorRef !== null ? anchorRef : position;
    pointerDrag = { anchor, moved: false };
    if (!event.modifiers.shift) anchorRef = position;
    // Match the console list: pressing a row focuses the list container so the
    // keyboard shortcuts (arrows, Space, a/i/x, Alt+arrows) act on it.
    listRef?.focus();
  }

  function handleRowPress(event: PressEvent, position: number) {
    // Release may report press-up before or after press; handle both orders.
    if (pointerDrag) {
      const moved = pointerDrag.moved;
      pointerDrag = null;
      if (moved) return;
    }
    if (suppressClick) {
      suppressClick = false;
      return;
    }
    const anchor = anchorRef ?? (props.focus >= 0 ? props.focus + 1 : position);
    if (event.modifiers.shift) {
      commitRangeSelection(addRangeSelection(props.selected, anchor, position, count()), position - 1, anchor);
      return;
    }
    commitRawSelection(toggledSelection(position), position - 1, position);
  }

  function handleRowPressUp() {
    if (!pointerDrag) return;
    const moved = pointerDrag.moved;
    pointerDrag = null;
    if (moved) suppressClick = true;
  }

  function handleRowMouseEnter(position: number, event: NshMouseEvent) {
    if (event.pressedButton !== "left") return;
    const drag = pointerDrag;
    if (!drag || drag.anchor === position) return;
    drag.moved = true;
    const range = replaceRangeSelection(drag.anchor, position, count());
    commitRangeSelection(range, position - 1);
  }

  function handleCheckbox(position: number) {
    const anchor = anchorRef ?? position;
    commitRawSelection(toggledSelection(position), position - 1, anchor);
  }

  function applyListKey(
    key: string,
    modifiers: { shiftKey?: boolean; ctrlKey?: boolean; metaKey?: boolean; altKey?: boolean } = {},
  ) {
    const intent = listKeyIntent({
      key,
      shiftKey: modifiers.shiftKey ?? false,
      ctrlKey: modifiers.ctrlKey ?? false,
      metaKey: modifiers.metaKey ?? false,
      altKey: modifiers.altKey ?? false,
      count: count(),
      focus: props.focus,
      reorderable: Boolean(props.reorderable && props.onReorder),
      canExclude: Boolean(props.onExcludeSelected && props.selected.length > 0),
    });
    if (!intent) return;
    if (intent.type === "focus") {
      const state = applyFocusMove(
        { selected: selectedNow(), focus: props.focus, anchor: anchorRef },
        intent.focus,
        intent.extend,
        count(),
      );
      props.onStateChange({
        selected: intent.extend ? normalizedRangeSelection(state.selected) : state.selected,
        focus: state.focus,
      });
      if (state.anchor !== null) anchorRef = state.anchor;
      return;
    }
    if (intent.type === "toggle") {
      commitRawSelection(toggledSelection(intent.position), intent.position - 1, anchorRef ?? intent.position);
      return;
    }
    if (intent.type === "all") {
      props.onStateChange({ selected: allPositions(count()), focus: props.focus });
      return;
    }
    if (intent.type === "none") {
      anchorRef = null;
      props.onStateChange({ selected: [], focus: props.focus });
      return;
    }
    if (intent.type === "invert") {
      props.onStateChange({ selected: invertSelection(props.selected, count()), focus: props.focus });
      return;
    }
    if (intent.type === "exclude") {
      props.onExcludeSelected?.();
      return;
    }
    if (intent.type === "move" && props.onReorder) {
      const target = intent.position + intent.direction;
      props.onReorder(intent.position, target);
      props.onAnnounce?.(`Moved item ${intent.position} to position ${target}.`);
    }
  }

  function handleKeyDown(event: KeyEvent) {
    if (event.defaultPrevented) return;
    applyListKey(event.key, {
      shiftKey: event.modifiers.shift,
      ctrlKey: event.modifiers.control,
      metaKey: event.modifiers.platform,
      altKey: event.modifiers.alt,
    });
  }

  // List keyboard shortcuts go through the app keymap while the list has
  // keyboard focus, so they work on every NSH host (not only DOM key events).
  effect(() => {
    if (!listFocused()) return;
    const press = (key: string, modifiers: { shiftKey?: boolean; altKey?: boolean } = {}) => () =>
      applyListKey(key, modifiers);
    const unbind = keymap.bind(
      {
        "down": press("ArrowDown"),
        "j": press("j"),
        "shift+down": press("ArrowDown", { shiftKey: true }),
        "shift+j": press("j", { shiftKey: true }),
        "up": press("ArrowUp"),
        "k": press("k"),
        "shift+up": press("ArrowUp", { shiftKey: true }),
        "shift+k": press("k", { shiftKey: true }),
        "home": press("Home"),
        "end": press("End"),
        "shift+home": press("Home", { shiftKey: true }),
        "shift+end": press("End", { shiftKey: true }),
        "space": press(" "),
        "escape": press("Escape"),
        "a": press("a"),
        "i": press("i"),
        "x": press("x"),
        "delete": press("Delete"),
        "backspace": press("Backspace"),
        "alt+up": press("ArrowUp", { altKey: true }),
        "alt+down": press("ArrowDown", { altKey: true }),
      },
      { when: "notEditing", forFocus: true },
    );
    return () => unbind();
  });

  function handleDragOver(position: number, event: { value: unknown; y: number; height: number }) {
    if (!props.onReorder || !isItemDragValue(event.value)) return;
    const from = event.value.from;
    if (from === position) {
      dropTarget.set(null);
      return;
    }
    const side: "before" | "after" = from < position ? "after" : "before";
    dropTarget.set({ position, side });
  }

  function handleDrop(position: number, value: unknown) {
    dropTarget.set(null);
    if (!props.onReorder || !isItemDragValue(value)) return;
    const from = value.from;
    if (from === position) return;
    props.onReorder(from, position);
    props.onAnnounce?.(`Moved item ${from} to position ${position}.`);
  }

  const droppingSide = (position: number): "before" | "after" | null => {
    const target = dropTarget();
    return target && target.position === position ? target.side : null;
  };

  return (
    <If when={count() > 0} else={<Text class="px-3 py-6 text-xs text-muted">{props.emptyMessage ?? "This revision has no items."}</Text>}>
      <Scroll
        ref={(node: ScrollRef) => {
          listRef = node;
        }}
        testID="studio-item-list-scroll"
        focusable={true}
        role="group"
        accessibilityLabel={`${props.label}. Arrow keys move focus, Shift+arrow extends selection, Space toggles, a selects all, i inverts, x excludes.`}
        captureKeys={LIST_CAPTURE_KEYS}
        onKeyDown={handleKeyDown}
        onFocus={() => listFocused.set(true)}
        onBlur={() => listFocused.set(false)}
        onPress={() => {
          listRef?.focus();
        }}
        class={cn("min-h-0 focus-visible:ring-2 focus-visible:ring-accent", props.class)}
        contentClass="grow"
      >
        <Each of={props.items} key={(item, index) => `${index + 1}-${item.revision}-${item.index}`}>
          {(item, index) => {
            const position = () => index() + 1;
            const itemMarks = () => marksNow().filter((mark) => mark.index === position());
            const pair = () => pairNow(position());
            const isSelected = () => selectedNow().includes(position());
            const focused = () => props.focus === index();
            const folded = () => foldedAt(position(), itemMarks());
            const canReorder = () => Boolean(props.reorderable);
            const dragValue = (): ItemDragValue | undefined =>
              props.reorderable && !props.busy
                ? { __studioItemDrag: true, from: position() }
                : undefined;
            return (
              <View
                class={cn(
                  "flex-col border-b border-rule/60 last:border-b-0",
                  isSelected() && "bg-accent/10",
                )}
                canDrop={(value) => Boolean(props.onReorder) && isItemDragValue(value)}
                onDragOver={(event) => handleDragOver(position(), event)}
                onDragLeave={() => {
                  if (dropTarget()?.position === position()) dropTarget.set(null);
                }}
                onDrop={(event) => handleDrop(position(), event.value)}
              >
                <If when={droppingSide(position()) === "before"}>
                  <View class="h-[2px] w-full shrink-0 bg-accent" />
                </If>
                <View
                  class={cn(
                    "flex-row items-start gap-2 px-3 py-2",
                    focused() && "bg-surface",
                  )}
                  accessibilityState={{ selected: isSelected() }}
                >
                  <If when={canReorder()}>
                    <Tip
                      text="Drag to reorder. Accessible alternative: Alt+Up/Down or the move buttons."
                      class="mt-0.5 shrink-0 flex-row items-center"
                    >
                      <View
                        accessibilityElementsHidden={true}
                        dragValue={dragValue()}
                        class={cn(
                          "items-center justify-center rounded-sm",
                          props.busy ? "opacity-40" : "hover:bg-surface active:opacity-70",
                        )}
                      >
                        <Icon name="GripVertical" size={14} tone="muted" />
                      </View>
                    </Tip>
                  </If>
                  <CheckBox
                    checked={isSelected()}
                    label={`Select item ${position()}`}
                    testID={`studio-item-check-${position()}`}
                    onChange={() => handleCheckbox(position())}
                    class="mt-0.5"
                  />
                  <View
                    testID={`studio-item-${position()}`}
                    accessibilityLabel={`Item ${position()}: ${itemDisplayTitle(item())}`}
                    focusable={true}
                    class="min-w-0 flex-1 shrink flex-row items-start gap-2"
                    onPressDown={(event) => handleRowPressDown(position(), event)}
                    onPress={(event) => handleRowPress(event, position())}
                    onPressUp={handleRowPressUp}
                    onKeyDown={handleKeyDown}
                    onMouseEnter={(event) => handleRowMouseEnter(position(), event)}
                  >
                    <Text class="w-8 shrink-0 pt-0.5 font-mono text-[11px] tabular-nums text-muted">
                      {`#${position()}`}
                    </Text>
                    <View class="mt-0.5 shrink-0 flex-row items-center">
                      <Badge label={item().kind} />
                    </View>
                    <If when={folded()}>
                      <View class="mt-0.5 shrink-0 flex-row items-center">
                        <Badge label="Folded" />
                      </View>
                    </If>
                    <If when={pair()?.role}>
                      <If
                        when={(pair()?.pairedPositions.length ?? 0) > 0}
                        else={
                          <Tip text={pair()?.hint ?? "No paired item found."}>
                            <Badge class="mt-0.5 gap-0.5">
                              <Icon name="Unlink" size={10} tone="muted" />
                              <Text class="font-mono text-[11px] leading-4 text-muted">Unpaired</Text>
                            </Badge>
                          </Tip>
                        }
                      >
                        <Tip
                          text={`${pair()?.role === "call" ? "Tool call" : "Tool result"} paired by call_id ${pair()?.pairingId ?? ""} with #${(pair()?.pairedPositions ?? []).join(", #")}`}
                        >
                          <Badge class="mt-0.5 gap-0.5 border-accent/40 bg-accent/10">
                            <Icon name="Link2" size={10} tone="ink" />
                            <Text class="font-mono text-[11px] leading-4 text-ink">
                              {`${pair()?.role === "call" ? "Call" : "Result"} ↔ #${(pair()?.pairedPositions ?? []).join(", #")}`}
                            </Text>
                          </Badge>
                        </Tip>
                      </If>
                    </If>
                    <If when={itemMarks().length > 0}>
                      <Tip
                        text={itemMarks()
                          .map((mark) => `${markKindLabel(mark.kind)}${mark.label ? `: ${mark.label}` : ""}`)
                          .join("\n")}
                      >
                        <Badge class="mt-0.5 gap-0.5 border-accent/40 bg-accent/10">
                          <View class="flex-row items-center gap-0.5">
                            <Each of={itemMarks()} key={(mark) => mark.kind}>
                              {(mark) => <Icon name={markIcon(mark().kind)} size={10} tone="ink" />}
                            </Each>
                          </View>
                        </Badge>
                      </Tip>
                    </If>
                    <View class="min-w-0 flex-1 shrink gap-0.5">
                      <Text class="truncate text-[13px] font-medium text-ink">{itemDisplayTitle(item())}</Text>
                      <Text class="truncate font-mono text-[11px] text-muted">
                        {`${item().source || "—"} · origin #${item().index}`}
                      </Text>
                      <If when={pair()?.hint}>
                        <Tip text={pair()?.hint ?? ""} class="min-w-0 flex-row">
                          <Text class="min-w-0 shrink truncate text-[11px] text-muted">
                            {pair()?.hint}
                          </Text>
                        </Tip>
                      </If>
                    </View>
                    <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted">
                      {studioItemAt(item())}
                    </Text>
                  </View>
                </View>
                <If when={droppingSide(position()) === "after"}>
                  <View class="h-[2px] w-full shrink-0 bg-accent" />
                </If>
              </View>
            );
          }}
        </Each>
      </Scroll>
    </If>
  );
}
