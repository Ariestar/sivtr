"use client";

import {
  useEffect,
  useRef,
  useState,
  type DragEvent as ReactDragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { Bookmark, GripVertical, Layers, Link2, Pin, Unlink } from "lucide-react";
import {
  markKindLabel,
  studioItemAt,
  type StudioItem,
  type StudioMark,
} from "@/lib/studio";
import {
  addRangeSelection,
  allPositions,
  applyFocusMove,
  clampDraftFocus,
  dragDropTarget,
  expandSelectionWithPairs,
  invertSelection,
  itemDisplayTitle,
  listKeyIntent,
  normalizeSelection,
  replaceRangeSelection,
  toggleSelection,
  toggleSelectionWithPairs,
  type ToolPairInfo,
} from "@/lib/studio-editor";
import { cn } from "@/lib/utils";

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
  className?: string;
};

function isInteractiveTarget(target: EventTarget | null): boolean {
  return target instanceof HTMLElement
    && target.closest("input,button,a,textarea,select,[role='button'],[data-no-row-select]") !== null;
}

export function StudioItemList({
  items,
  selected,
  focus,
  marks = [],
  pairMap,
  foldedPositions,
  reorderable = false,
  busy = false,
  linkPairs = true,
  label,
  emptyMessage = "This revision has no items.",
  onStateChange,
  onReorder,
  onExcludeSelected,
  onAnnounce,
  className,
}: StudioItemListProps) {
  const anchorRef = useRef<number | null>(null);
  const pointerDragRef = useRef<{ anchor: number; moved: boolean } | null>(null);
  const suppressClickRef = useRef(false);
  const dragFromRef = useRef<number | null>(null);
  const [dropTarget, setDropTarget] = useState<{ position: number; side: "before" | "after" } | null>(null);
  const count = items.length;

  useEffect(() => {
    anchorRef.current = null;
    pointerDragRef.current = null;
    dragFromRef.current = null;
    setDropTarget(null);
  }, [items]);

  useEffect(() => {
    if (anchorRef.current !== null && anchorRef.current > count) anchorRef.current = null;
  }, [count]);

  useEffect(() => {
    const finish = () => {
      const drag = pointerDragRef.current;
      if (!drag) return;
      pointerDragRef.current = null;
      if (drag.moved) suppressClickRef.current = true;
    };
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
    return () => {
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
    };
  }, []);

  function normalizedRangeSelection(next: number[]) {
    const bounded = normalizeSelection(next, count);
    return linkPairs ? expandSelectionWithPairs(items, bounded) : bounded;
  }

  function commitRawSelection(next: number[], nextFocus: number, anchor?: number | null) {
    onStateChange({
      selected: normalizeSelection(next, count),
      focus: clampDraftFocus(nextFocus, count),
    });
    if (anchor !== undefined) anchorRef.current = anchor;
  }

  function commitRangeSelection(next: number[], nextFocus: number, anchor?: number | null) {
    onStateChange({
      selected: normalizedRangeSelection(next),
      focus: clampDraftFocus(nextFocus, count),
    });
    if (anchor !== undefined) anchorRef.current = anchor;
  }

  function toggledSelection(position: number) {
    return linkPairs
      ? toggleSelectionWithPairs(items, selected, position, true)
      : toggleSelection(selected, position, count);
  }

  function handleRowPointerDown(event: ReactPointerEvent<HTMLDivElement>, position: number) {
    if (event.button !== 0 || isInteractiveTarget(event.target)) return;
    event.currentTarget.parentElement?.focus({ preventScroll: true });
    suppressClickRef.current = false;
    const anchor = event.shiftKey && anchorRef.current !== null ? anchorRef.current : position;
    pointerDragRef.current = { anchor, moved: false };
    if (!event.shiftKey) anchorRef.current = position;
  }

  function handleRowPointerEnter(event: ReactPointerEvent<HTMLDivElement>, position: number) {
    if (isInteractiveTarget(event.target)) return;
    const drag = pointerDragRef.current;
    if (!drag || drag.anchor === position) return;
    if (!drag.moved) drag.moved = true;
    const range = replaceRangeSelection(drag.anchor, position, count);
    commitRangeSelection(range, position - 1);
  }

  function handleRowClick(event: ReactMouseEvent<HTMLDivElement>, position: number) {
    if (isInteractiveTarget(event.target)) return;
    if (suppressClickRef.current) {
      suppressClickRef.current = false;
      return;
    }
    const anchor = anchorRef.current ?? (focus >= 0 ? focus + 1 : position);
    if (event.shiftKey) {
      commitRangeSelection(addRangeSelection(selected, anchor, position, count), position - 1, anchor);
      return;
    }
    commitRawSelection(toggledSelection(position), position - 1, position);
  }

  function handleCheckbox(position: number) {
    const anchor = anchorRef.current ?? position;
    commitRawSelection(toggledSelection(position), position - 1, anchor);
  }

  function handleKeyDown(event: ReactKeyboardEvent<HTMLDivElement>) {
    if (event.target !== event.currentTarget && isInteractiveTarget(event.target)) return;
    const intent = listKeyIntent({
      key: event.key,
      shiftKey: event.shiftKey,
      ctrlKey: event.ctrlKey,
      metaKey: event.metaKey,
      altKey: event.altKey,
      count,
      focus,
      reorderable: reorderable && Boolean(onReorder),
      canExclude: Boolean(onExcludeSelected && selected.length > 0),
    });
    if (!intent) return;
    event.preventDefault();
    if (intent.type === "focus") {
      const state = applyFocusMove(
        { selected, focus, anchor: anchorRef.current },
        intent.focus,
        intent.extend,
        count,
      );
      onStateChange({
        selected: intent.extend ? normalizedRangeSelection(state.selected) : state.selected,
        focus: state.focus,
      });
      if (state.anchor !== null) anchorRef.current = state.anchor;
      return;
    }
    if (intent.type === "toggle") {
      commitRawSelection(toggledSelection(intent.position), intent.position - 1, anchorRef.current ?? intent.position);
      return;
    }
    if (intent.type === "all") {
      onStateChange({ selected: allPositions(count), focus });
      return;
    }
    if (intent.type === "none") {
      anchorRef.current = null;
      onStateChange({ selected: [], focus });
      return;
    }
    if (intent.type === "invert") {
      onStateChange({ selected: invertSelection(selected, count), focus });
      return;
    }
    if (intent.type === "exclude") {
      onExcludeSelected?.();
      return;
    }
    if (intent.type === "move" && onReorder) {
      const target = intent.position + intent.direction;
      onReorder(intent.position, target);
      onAnnounce?.(`Moved item ${intent.position} to position ${target}.`);
    }
  }

  function handleDragStart(event: ReactDragEvent<HTMLSpanElement>, position: number) {
    if (!reorderable || busy) {
      event.preventDefault();
      return;
    }
    dragFromRef.current = position;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", String(position));
    setDropTarget(null);
    onAnnounce?.(`Dragging item ${position}. Drop on another row or use Alt+Arrow keys to move it.`);
  }

  function handleDragEnd() {
    dragFromRef.current = null;
    setDropTarget(null);
  }

  function handleDragOver(event: ReactDragEvent<HTMLDivElement>, position: number) {
    const from = dragFromRef.current;
    if (from === null || from === position || !onReorder) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    const target = dragDropTarget(from, position);
    setDropTarget(target.side ? { position: target.to, side: target.side } : null);
  }

  function handleDrop(event: ReactDragEvent<HTMLDivElement>, position: number) {
    const from = dragFromRef.current;
    if (from === null) return;
    event.preventDefault();
    dragFromRef.current = null;
    setDropTarget(null);
    if (from === position || !onReorder) return;
    onReorder(from, position);
    onAnnounce?.(`Moved item ${from} to position ${position}.`);
  }

  if (count === 0) {
    return <p className="px-3 py-6 text-xs text-muted">{emptyMessage}</p>;
  }

  return (
    <div
      tabIndex={0}
      role="group"
      aria-label={`${label}. Arrow keys move focus, Shift+arrow extends selection, Space toggles, a selects all, i inverts, x excludes.`}
      onKeyDown={handleKeyDown}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropTarget(null);
      }}
      className={cn(
        "max-h-[560px] overflow-y-auto focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent",
        className,
      )}
    >
      {items.map((item, index) => {
        const position = index + 1;
        const isSelected = selected.includes(position);
        const focused = focus === index;
        const itemMarks = marks.filter((mark) => mark.index === position);
        const pair = pairMap?.get(position);
        const folded = foldedPositions?.has(position)
          ?? itemMarks.some((mark) => mark.kind === "fold");
        const dropping = dropTarget?.position === position ? dropTarget.side : null;
        const rowShadow = dropping === "before"
          ? "inset 0 2px 0 0 rgb(var(--accent))"
          : dropping === "after"
            ? "inset 0 -2px 0 0 rgb(var(--accent))"
            : undefined;
        return (
          <div
            key={`${position}-${item.revision}-${item.index}`}
            role="listitem"
            onClick={(event) => handleRowClick(event, position)}
            onPointerDown={(event) => handleRowPointerDown(event, position)}
            onPointerEnter={(event) => handleRowPointerEnter(event, position)}
            onDragOver={(event) => handleDragOver(event, position)}
            onDrop={(event) => handleDrop(event, position)}
            style={rowShadow ? { boxShadow: rowShadow } : undefined}
            className={cn(
              "flex cursor-pointer select-none items-start gap-2 border-b border-rule/60 px-3 py-2 text-[11px]",
              focused && "bg-surface",
              isSelected && "bg-accent/10",
            )}
          >
            {reorderable ? (
              <span
                draggable={!busy}
                data-no-row-select
                onDragStart={(event) => handleDragStart(event, position)}
                onDragEnd={handleDragEnd}
                title="Drag to reorder. Accessible alternative: Alt+Up/Down or the move buttons."
                aria-hidden="true"
                className={cn(
                  "mt-0.5 shrink-0 cursor-grab text-muted hover:text-ink",
                  busy && "cursor-not-allowed opacity-40",
                )}
              >
                <GripVertical className="h-3.5 w-3.5" />
              </span>
            ) : null}
            <input
              type="checkbox"
              checked={isSelected}
              onChange={() => handleCheckbox(position)}
              onClick={(event) => event.stopPropagation()}
              aria-label={`Select item ${position}`}
              className="mt-0.5"
            />
            <span className="w-8 shrink-0 pt-0.5 font-mono text-[10px] text-muted">#{position}</span>
            <span className="mt-0.5 shrink-0 border border-rule px-1 text-[9px] uppercase text-muted">{item.kind}</span>
            {folded ? (
              <span className="mt-0.5 shrink-0 border border-rule bg-surface px-1 text-[9px] uppercase text-muted">Folded</span>
            ) : null}
            {pair?.role ? (
              pair.pairedPositions.length > 0 ? (
                <span
                  className="mt-0.5 inline-flex shrink-0 items-center gap-0.5 border border-accent/40 bg-accent/10 px-1 text-[9px] text-accent"
                  title={`${pair.role === "call" ? "Tool call" : "Tool result"} paired by call_id ${pair.pairingId ?? ""} with #${pair.pairedPositions.join(", #")}`}
                >
                  <Link2 className="h-2.5 w-2.5" />
                  {pair.role === "call" ? "Call" : "Result"} ↔ #{pair.pairedPositions.join(", #")}
                </span>
              ) : (
                <span
                  className="mt-0.5 inline-flex shrink-0 items-center gap-0.5 border border-rule px-1 text-[9px] text-muted"
                  title={pair.hint ?? "No paired item found."}
                >
                  <Unlink className="h-2.5 w-2.5" />
                  Unpaired
                </span>
              )
            ) : null}
            {itemMarks.length > 0 ? (
              <span
                className="mt-0.5 shrink-0 border border-accent/40 bg-accent/10 px-1 text-[9px] text-accent"
                title={itemMarks
                  .map((mark) => `${markKindLabel(mark.kind)}${mark.label ? `: ${mark.label}` : ""}`)
                  .join("\n")}
              >
                {itemMarks.map((mark) => {
                  if (mark.kind === "pin") return <Pin key={mark.kind} className="h-2.5 w-2.5" />;
                  if (mark.kind === "bookmark") return <Bookmark key={mark.kind} className="h-2.5 w-2.5" />;
                  return <Layers key={mark.kind} className="h-2.5 w-2.5" />;
                })}
              </span>
            ) : null}
            <span className="min-w-0 flex-1">
              <span className="block truncate font-medium text-ink">{itemDisplayTitle(item)}</span>
              <span className="block truncate font-mono text-[10px] text-muted">
                {item.source || "—"} · origin #{item.index}
              </span>
              {pair?.hint ? (
                <span className="mt-0.5 block truncate text-[9px] text-muted" title={pair.hint}>{pair.hint}</span>
              ) : null}
            </span>
            <span className="shrink-0 font-mono text-[10px] text-muted">{studioItemAt(item)}</span>
          </div>
        );
      })}
    </div>
  );
}
