"use client";

import { ClipboardPaste, Copy, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { revisionLabel } from "@/lib/studio";
import type { StudioClipboardEntry } from "@/lib/studio-editor";

export type StudioClipboardBarProps = {
  entries: StudioClipboardEntry[];
  draftLabel: string;
  draftItemCount: number;
  pasteAt: number;
  busy: boolean;
  onPasteAtChange: (value: number) => void;
  onPaste: () => void;
  onClear: () => void;
};

const MEMORY_ONLY_COPY =
  "Lives in this page's memory only. References keep their original source, revision, index, kind, and record reference; nothing is written to the system clipboard, local storage, or disk.";

export function StudioClipboardBar({
  entries,
  draftLabel,
  draftItemCount,
  pasteAt,
  busy,
  onPasteAtChange,
  onPaste,
  onClear,
}: StudioClipboardBarProps) {
  const maxPosition = draftItemCount + 1;
  if (entries.length === 0) {
    return (
      <section aria-label="Internal clipboard" className="border-t border-rule">
        <div className="flex flex-wrap items-center gap-2 px-4 py-2.5 text-[11px] leading-5 text-muted">
          <Copy className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <h3 className="text-xs font-semibold text-ink">Internal clipboard</h3>
          <span className="font-mono tabular">0 item references</span>
          <span
            className="min-w-0 flex-1 basis-64 truncate"
            title={`Empty. Select items in the draft or any session pane and choose Copy selection (or Cut in the draft) to stage references here. ${MEMORY_ONLY_COPY}`}
          >
            Empty. Select items in the draft or a session pane and choose Copy selection (or Cut in the draft) to stage
            references here.
          </span>
          <Button size="sm" variant="ghost" className="ml-auto h-7" onClick={onClear} disabled={busy}>
            <Trash2 className="h-3 w-3" aria-hidden="true" /> Clear
          </Button>
        </div>
      </section>
    );
  }

  return (
    <section aria-label="Internal clipboard" className="border-t border-rule">
      <div className="space-y-2 px-4 py-3">
        <div className="flex flex-wrap items-center gap-2">
          <Copy className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
          <h3 className="text-xs font-semibold text-ink">Internal clipboard</h3>
          <span className="font-mono text-[11px] tabular text-muted">{entries.length} item reference(s)</span>
          <Button size="sm" variant="ghost" className="ml-auto h-7" onClick={onClear} disabled={busy}>
            <Trash2 className="h-3 w-3" aria-hidden="true" /> Clear
          </Button>
        </div>
        <p className="text-[11px] leading-5 text-muted">{MEMORY_ONLY_COPY}</p>
        <ul className="max-h-32 divide-y divide-rule overflow-y-auto border-y border-rule">
          {entries.map((entry, index) => (
            <li key={`${entry.key}-${index}`} className="flex items-start gap-2 py-1.5 text-[11px]">
              <span className="mt-0.5 shrink-0 font-mono text-[11px] tabular text-muted">#{index + 1}</span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-xs font-medium text-ink">{entry.title}</span>
                <span className="block truncate font-mono text-[11px] text-muted">
                  {entry.provenance.source || "—"} · origin revision {revisionLabel(entry.provenance.revision)} · index #
                  {entry.provenance.index} · {entry.provenance.kind}
                  {entry.provenance.recordRef ? ` · ${entry.provenance.recordRef}` : ""}
                </span>
                <span className="block truncate font-mono text-[11px] text-muted/80">
                  resolves from revision {revisionLabel(entry.revision)} position #{entry.position} of {entry.revisionItemCount}
                </span>
              </span>
            </li>
          ))}
        </ul>
        <div className="flex flex-wrap items-end gap-2">
          <label className="text-[11px] text-muted">
            Insert at position
            <Input
              type="number"
              min={1}
              max={maxPosition}
              step={1}
              value={pasteAt}
              onChange={(event) => {
                const next = Number(event.target.value);
                if (Number.isSafeInteger(next)) onPasteAtChange(next);
              }}
              aria-label="Paste insertion position"
              className="mt-1 h-8 w-24 font-mono text-[11px]"
            />
          </label>
          <span className="pb-2 font-mono text-[11px] text-muted">
            1 = before first · {maxPosition} = append
          </span>
          <Button
            size="sm"
            variant="primary"
            className="ml-auto"
            onClick={onPaste}
            disabled={busy || entries.length === 0 || pasteAt < 1 || pasteAt > maxPosition}
            title="Insert the clipboard references into the active draft using local edit and compose only"
          >
            <ClipboardPaste className="h-3.5 w-3.5" aria-hidden="true" /> Paste {entries.length} into {draftLabel} draft
          </Button>
        </div>
      </div>
    </section>
  );
}
