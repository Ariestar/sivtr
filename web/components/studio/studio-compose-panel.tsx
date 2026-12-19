"use client";

import { ArrowDown, ArrowUp, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { PanelLabel } from "@/components/ui/panel";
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
    <div className="space-y-3">
      <h2 className="sr-only">Compose sessions</h2>
      <p className="text-[11px] leading-5 text-muted">
        Capture another session and concatenate revisions in order. Compose runs locally; it accepts no remote target
        and sends nothing. Adding the same revision again keeps the duplicate in the concatenation order.
      </p>
      <form
        className="flex gap-1.5"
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
          className="font-mono text-[11px]"
        />
        <Button type="submit" variant="outline" disabled={busy || !composeInput.trim()}>Add</Button>
      </form>
      <div className="flex flex-wrap items-center gap-1.5">
        <Button variant="outline" onClick={onAddActiveRevision} disabled={busy || !activeDraftAvailable}>
          Add active draft
        </Button>
      </div>
      {options.length > 0 ? (
        <div className="space-y-1.5 border-t border-rule pt-3">
          <PanelLabel>Open sessions side by side</PanelLabel>
          <ul className="max-h-28 divide-y divide-rule overflow-y-auto border-y border-rule">
            {options.map((option) => (
              <li key={option.source} className="flex items-center gap-2 py-2">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-xs text-ink">{option.source}</span>
                  <span className="block truncate font-mono text-[11px] text-muted">
                    {option.itemCount} item(s) · {revisionLabel(option.revision)}
                    {queuedRevisions.has(option.revision) ? " · queued" : ""}
                  </span>
                </span>
                <Button size="sm" variant="ghost" className="h-7" onClick={() => onAddOption(option)} disabled={busy}>
                  Add
                </Button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      <div className="space-y-1.5 border-t border-rule pt-3">
        <PanelLabel>Concatenation queue</PanelLabel>
        {composeParts.length === 0 ? (
          <p className="text-xs leading-5 text-muted">No revisions queued. The order below is the concatenation order.</p>
        ) : (
          <ul className="divide-y divide-rule border-y border-rule">
            {composeParts.map((part, index) => (
              <li key={`${part.revision}-${index}`} className="flex items-center gap-1 py-2">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-xs text-ink">{part.source}</span>
                  <span className="block truncate font-mono text-[11px] text-muted">
                    {composeSummary(part.source, part.revision, part.itemCount)}
                  </span>
                </span>
                <button
                  type="button"
                  aria-label={`Move composition part ${index + 1} up`}
                  title="Move up"
                  onClick={() => onMovePart(index, -1)}
                  disabled={busy || index === 0}
                  className="rounded-sm p-1 text-muted hover:bg-surface hover:text-ink disabled:opacity-40"
                >
                  <ArrowUp className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  aria-label={`Move composition part ${index + 1} down`}
                  title="Move down"
                  onClick={() => onMovePart(index, 1)}
                  disabled={busy || index === composeParts.length - 1}
                  className="rounded-sm p-1 text-muted hover:bg-surface hover:text-ink disabled:opacity-40"
                >
                  <ArrowDown className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  aria-label={`Remove composition part ${index + 1}`}
                  title="Remove from queue"
                  onClick={() => onRemovePart(index)}
                  disabled={busy}
                  className="rounded-sm p-1 text-muted hover:bg-surface hover:text-ink disabled:opacity-40"
                >
                  <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className="space-y-2 border-t border-rule pt-3">
        <Button variant="primary" onClick={onCompose} disabled={busy || composeParts.length === 0}>
          Compose into {active} draft
        </Button>
        <p className="text-[11px] leading-5 text-muted">
          The composed result is a local draft revision until you save a version.
        </p>
      </div>
    </div>
  );
}
