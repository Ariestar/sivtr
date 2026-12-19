"use client";

import { useMemo } from "react";
import { Copy, Eye, Layers, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  revisionLabel,
  studioItemBody,
  type StudioItem,
} from "@/lib/studio";
import {
  allPositions,
  buildToolPairMap,
  invertSelection,
  itemDisplayTitle,
  normalizeSelection,
} from "@/lib/studio-editor";
import { StudioItemList } from "@/components/studio/studio-item-list";
import { cn } from "@/lib/utils";

export type StudioSourcePane = {
  source: string;
  revision: string;
  items: StudioItem[];
  selected: number[];
  focus: number;
};

const PANE_PREVIEW_LIMIT = 1_600;

function panePreviewText(item: StudioItem) {
  const body = studioItemBody(item);
  if (!body) return "No text projection for this item; add it to the draft to inspect its raw value.";
  return body.length > PANE_PREVIEW_LIMIT ? `${body.slice(0, PANE_PREVIEW_LIMIT)}\n… [truncated for preview]` : body;
}

export function StudioPanePreview({ item }: { item: StudioItem | null }) {
  if (!item) {
    return (
      <p className="border-t border-rule px-3 py-3 text-[11px] leading-5 text-muted">
        Select or focus an item in this pane to preview its text beside the other sessions.
      </p>
    );
  }
  return (
    <div className="border-t border-rule">
      <div className="flex flex-wrap items-center gap-2 border-b border-rule/70 bg-surface/40 px-3 py-1.5 text-[11px]">
        <Eye className="h-3 w-3 shrink-0 text-muted" aria-hidden="true" />
        <span className="min-w-0 truncate text-xs font-medium text-ink">{itemDisplayTitle(item)}</span>
        <span className="ml-auto shrink-0 font-mono text-[11px] text-muted">
          {item.kind} · origin #{item.index}
        </span>
      </div>
      <pre className="max-h-40 overflow-auto whitespace-pre-wrap break-words bg-surface/30 px-3 py-2 font-mono text-[11px] leading-5 text-ink/85">
        {panePreviewText(item)}
      </pre>
    </div>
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

export function StudioSourcePaneCard({
  pane,
  linkPairs,
  busy,
  className,
  onSelectionChange,
  onRemove,
  onCopy,
  onAddToCompose,
}: StudioSourcePaneCardProps) {
  const pairMap = useMemo(() => buildToolPairMap(pane.items), [pane.items]);
  const focusedItem = pane.focus >= 0 && pane.focus < pane.items.length ? pane.items[pane.focus] : null;
  const selected = normalizeSelection(pane.selected, pane.items.length);

  function setSelection(next: number[]) {
    onSelectionChange(normalizeSelection(next, pane.items.length), pane.focus);
  }

  return (
    <section className={cn("min-w-0 bg-card", className)} aria-label={`Session pane ${pane.source}`}>
      <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
        <Badge>Session</Badge>
        <code className="min-w-0 flex-1 truncate font-mono text-[11px] text-ink" title={pane.source}>
          {pane.source}
        </code>
        <span className="font-mono text-[11px] tabular text-muted">{revisionLabel(pane.revision)}</span>
        <button
          type="button"
          onClick={onRemove}
          disabled={busy}
          aria-label={`Close session pane ${pane.source}`}
          title="Close this session pane; captured revisions stay untouched"
          className="rounded-sm p-1 text-muted hover:bg-surface hover:text-ink disabled:opacity-50"
        >
          <X className="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </div>
      <div className="flex flex-wrap items-center gap-1 border-b border-rule bg-surface/40 px-3 py-1.5 text-[11px]">
        <span className="font-mono text-[11px] tabular text-muted">
          {pane.items.length} item(s) · {selected.length} selected
        </span>
        <div className="ml-auto flex flex-wrap items-center gap-1">
          <Button size="sm" variant="ghost" className="h-7" onClick={() => setSelection(allPositions(pane.items.length))} disabled={pane.items.length === 0}>
            All
          </Button>
          <Button size="sm" variant="ghost" className="h-7" onClick={() => setSelection([])} disabled={selected.length === 0}>
            None
          </Button>
          <Button size="sm" variant="ghost" className="h-7" onClick={() => setSelection(invertSelection(selected, pane.items.length))} disabled={pane.items.length === 0}>
            Invert
          </Button>
        </div>
      </div>
      <StudioItemList
        items={pane.items}
        selected={selected}
        focus={pane.focus}
        pairMap={pairMap}
        linkPairs={linkPairs}
        busy={busy}
        label={`Session ${pane.source} items`}
        emptyMessage="This captured session has no items."
        className="max-h-72"
        onStateChange={(state) => onSelectionChange(state.selected, state.focus)}
      />
      <StudioPanePreview item={focusedItem} />
      <div className="flex flex-wrap items-center gap-1 border-t border-rule px-3 py-2">
        <Button size="sm" variant="outline" className="h-7" onClick={onCopy} disabled={busy || selected.length === 0}>
          <Copy className="h-3.5 w-3.5" aria-hidden="true" /> Copy selection
        </Button>
        <Button
          size="sm"
          variant="ghost"
          className="h-7"
          onClick={onAddToCompose}
          disabled={busy || pane.items.length === 0}
          title="Add this whole captured revision to the compose queue"
        >
          <Layers className="h-3.5 w-3.5" aria-hidden="true" /> Add to compose
        </Button>
        <span className={cn("ml-auto text-[11px] leading-4 text-muted", selected.length === 0 && "opacity-70")}>
          Captured panes are read-only; copy items into the draft or compose.
        </span>
      </div>
    </section>
  );
}
