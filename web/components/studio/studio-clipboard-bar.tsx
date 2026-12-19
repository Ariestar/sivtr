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
  return (
    <section className="border border-rule bg-card" aria-label="Internal clipboard">
      <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
        <Copy className="h-3.5 w-3.5 text-muted" />
        <h3 className="text-xs font-semibold">Internal clipboard</h3>
        <span className="font-mono text-[10px] text-muted">
          {entries.length} item reference(s)
        </span>
        <Button
          size="sm"
          variant="ghost"
          className="ml-auto"
          onClick={onClear}
          disabled={busy || entries.length === 0}
        >
          <Trash2 className="h-3 w-3" /> Clear
        </Button>
      </div>
      <p className="border-b border-rule px-3 py-1.5 text-[10px] text-muted">
        Lives in this page&apos;s memory only. References keep their original source, revision, index, kind, and record
        reference; nothing is written to the system clipboard, local storage, or disk.
      </p>
      {entries.length === 0 ? (
        <p className="px-3 py-3 text-[10px] text-muted">
          Empty. Select items in the draft or any session pane and choose Copy selection (or Cut in the draft) to stage
          references here.
        </p>
      ) : (
        <div className="space-y-2 px-3 py-2">
          <ul className="max-h-32 divide-y divide-rule overflow-y-auto border border-rule">
            {entries.map((entry, index) => (
              <li key={`${entry.key}-${index}`} className="flex items-start gap-2 px-2 py-1 text-[10px]">
                <span className="mt-0.5 shrink-0 font-mono text-[9px] text-muted">#{index + 1}</span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium text-ink">{entry.title}</span>
                  <span className="block truncate font-mono text-[9px] text-muted">
                    {entry.provenance.source || "—"} · origin revision {revisionLabel(entry.provenance.revision)} · index #
                    {entry.provenance.index} · {entry.provenance.kind}
                    {entry.provenance.recordRef ? ` · ${entry.provenance.recordRef}` : ""}
                  </span>
                  <span className="block truncate font-mono text-[9px] text-muted/80">
                    resolves from revision {revisionLabel(entry.revision)} position #{entry.position} of {entry.revisionItemCount}
                  </span>
                </span>
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap items-end gap-2">
            <label className="text-[10px] text-muted">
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
                className="mt-0.5 h-7 w-24"
              />
            </label>
            <span className="pb-1 font-mono text-[9px] text-muted">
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
              <ClipboardPaste className="h-3.5 w-3.5" /> Paste {entries.length} into {draftLabel} draft
            </Button>
          </div>
        </div>
      )}
    </section>
  );
}
