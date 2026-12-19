"use client";

import { ArrowDown, ArrowUp, Layers, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  composeSummary,
  revisionLabel,
  type StudioDestination,
} from "@/lib/studio";

export type ComposePart = {
  source: string;
  revision: string;
  itemCount: number;
};

export type StudioComposeOption = {
  source: string;
  revision: string;
  itemCount: number;
};

export type StudioComposePanelProps = {
  active: StudioDestination;
  composeParts: ComposePart[];
  composeInput: string;
  onComposeInputChange: (value: string) => void;
  onAddComposeSource: () => void;
  onAddActiveRevision: () => void;
  activeDraftAvailable: boolean;
  options: StudioComposeOption[];
  onAddOption: (option: StudioComposeOption) => void;
  onMovePart: (index: number, direction: -1 | 1) => void;
  onRemovePart: (index: number) => void;
  onCompose: () => void;
  busy: boolean;
};

export function StudioComposePanel({
  active,
  composeParts,
  composeInput,
  onComposeInputChange,
  onAddComposeSource,
  onAddActiveRevision,
  activeDraftAvailable,
  options,
  onAddOption,
  onMovePart,
  onRemovePart,
  onCompose,
  busy,
}: StudioComposePanelProps) {
  const queuedRevisions = new Set(composeParts.map((part) => part.revision));
  return (
    <section className="border border-rule bg-card">
      <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
        <Layers className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Compose sessions</h2>
      </div>
      <div className="space-y-2 p-3">
        <p className="text-[10px] text-muted">
          Capture another session and concatenate revisions in order. Compose runs locally; it accepts no remote target
          and sends nothing. Adding the same revision again keeps the duplicate in the concatenation order.
        </p>
        <form
          className="flex gap-1"
          onSubmit={(event) => {
            event.preventDefault();
            onAddComposeSource();
          }}
        >
          <Input
            value={composeInput}
            onChange={(event) => onComposeInputChange(event.target.value)}
            placeholder="provider/sessionId"
            aria-label="Session to compose"
            className="h-7 font-mono text-[11px]"
          />
          <Button type="submit" size="sm" variant="outline" disabled={busy || !composeInput.trim()}>Add</Button>
        </form>
        <div className="flex flex-wrap items-center gap-1">
          <Button size="sm" variant="outline" onClick={onAddActiveRevision} disabled={busy || !activeDraftAvailable}>
            Add active draft
          </Button>
        </div>
        {options.length > 0 ? (
          <div>
            <div className="text-[10px] font-medium text-muted">Open sessions side by side</div>
            <ul className="mt-1 max-h-28 divide-y divide-rule overflow-y-auto border border-rule">
              {options.map((option) => (
                <li key={option.source} className="flex items-center gap-2 px-2 py-1.5">
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-mono text-[10px]">{option.source}</span>
                    <span className="block truncate font-mono text-[9px] text-muted">
                      {option.itemCount} item(s) · {revisionLabel(option.revision)}
                      {queuedRevisions.has(option.revision) ? " · queued" : ""}
                    </span>
                  </span>
                  <Button size="sm" variant="ghost" onClick={() => onAddOption(option)} disabled={busy}>
                    Add
                  </Button>
                </li>
              ))}
            </ul>
          </div>
        ) : null}
        {composeParts.length === 0 ? (
          <p className="text-[10px] text-muted">No revisions queued. The order below is the concatenation order.</p>
        ) : (
          <ul className="divide-y divide-rule border border-rule">
            {composeParts.map((part, index) => (
              <li key={`${part.revision}-${index}`} className="flex items-center gap-1 px-2 py-1.5">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[10px]">{part.source}</span>
                  <span className="block truncate font-mono text-[9px] text-muted">
                    {composeSummary(part.source, part.revision, part.itemCount)}
                  </span>
                </span>
                <button
                  type="button"
                  aria-label={`Move composition part ${index + 1} up`}
                  title="Move up"
                  onClick={() => onMovePart(index, -1)}
                  disabled={busy || index === 0}
                  className="rounded-sm p-0.5 text-muted hover:bg-surface hover:text-ink disabled:opacity-40"
                >
                  <ArrowUp className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  aria-label={`Move composition part ${index + 1} down`}
                  title="Move down"
                  onClick={() => onMovePart(index, 1)}
                  disabled={busy || index === composeParts.length - 1}
                  className="rounded-sm p-0.5 text-muted hover:bg-surface hover:text-ink disabled:opacity-40"
                >
                  <ArrowDown className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  aria-label={`Remove composition part ${index + 1}`}
                  title="Remove from queue"
                  onClick={() => onRemovePart(index)}
                  disabled={busy}
                  className="rounded-sm p-0.5 text-muted hover:bg-surface hover:text-ink disabled:opacity-40"
                >
                  <Trash2 className="h-3 w-3" />
                </button>
              </li>
            ))}
          </ul>
        )}
        <Button size="sm" variant="primary" onClick={onCompose} disabled={busy || composeParts.length === 0}>
          Compose into {active} draft
        </Button>
        <p className="text-[10px] text-muted">The composed result is a local draft revision until you save a version.</p>
      </div>
    </section>
  );
}
