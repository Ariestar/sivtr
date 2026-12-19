"use client";

import { useEffect, useMemo, useState } from "react";
import { BookOpen, ChevronDown, ChevronRight, Link2, Unlink } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { StudioItem, StudioMark } from "@/lib/studio";
import {
  buildReadingEntries,
  isFoldedPosition,
  type StudioReadingEntry,
} from "@/lib/studio-editor";

export type StudioReaderProps = {
  items: StudioItem[];
  marks: StudioMark[];
  busy?: boolean;
  onFocusPosition?: (position: number) => void;
  onToggleFold?: (position: number) => void;
};

function foldedSummary(entry: StudioReadingEntry) {
  const firstLine = entry.body.replace(/\s+/g, " ").trim();
  if (!firstLine) return "No text body.";
  return firstLine.length > 140 ? `${firstLine.slice(0, 140)}…` : firstLine;
}

export function StudioReader({ items, marks, busy = false, onFocusPosition, onToggleFold }: StudioReaderProps) {
  const [expandedLocally, setExpandedLocally] = useState<Set<number>>(() => new Set());
  const entries = useMemo(() => buildReadingEntries(items, marks), [items, marks]);

  useEffect(() => {
    setExpandedLocally(new Set());
  }, [items, marks]);

  const folded = entries.filter((entry) => entry.folded).map((entry) => entry.position);

  function toggleLocal(position: number) {
    setExpandedLocally((current) => {
      const next = new Set(current);
      if (next.has(position)) next.delete(position);
      else next.add(position);
      return next;
    });
  }

  return (
    <section className="border border-rule bg-card">
      <div className="flex h-10 flex-wrap items-center gap-2 border-b border-rule px-3">
        <BookOpen className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Folded reading</h2>
        <span className="font-mono text-[10px] text-muted">
          {entries.length} item(s) · {folded.length} folded
        </span>
        <div className="ml-auto flex flex-wrap items-center gap-1">
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setExpandedLocally(new Set(folded))}
            disabled={folded.length === 0}
            title="Read all folded items without changing saved fold marks"
          >
            Expand all locally
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setExpandedLocally(new Set())}
            disabled={expandedLocally.size === 0}
            title="Follow saved fold marks again"
          >
            Restore folds
          </Button>
        </div>
      </div>
      <p className="border-b border-rule px-3 py-1.5 text-[10px] text-muted">
        Reads every item in order. Folding only changes this reading view: it never excludes items, edits the revision,
        or changes the preview.
      </p>
      <div className="max-h-[520px] divide-y divide-rule overflow-y-auto">
        {entries.length === 0 ? (
          <p className="px-3 py-6 text-xs text-muted">This revision has no items to read.</p>
        ) : (
          entries.map((entry) => {
            const hidden = isFoldedPosition(entry.position, marks, expandedLocally);
            const foldMark = entry.marks.some((mark) => mark.kind === "fold");
            const localExpanded = expandedLocally.has(entry.position);
            const pinned = entry.marks.some((mark) => mark.kind === "pin");
            const bookmarked = entry.marks.some((mark) => mark.kind === "bookmark");
            const comments = entry.marks.filter((mark) => mark.kind === "comment" && mark.label);
            return (
              <article key={entry.position} className="px-3 py-2">
                <header className="flex flex-wrap items-center gap-2 text-[10px]">
                  <span className="font-mono text-muted">#{entry.position}</span>
                  <span className="border border-rule px-1 text-[9px] uppercase text-muted">{entry.roleLabel}</span>
                  <span className="min-w-0 truncate text-[11px] font-medium text-ink">{entry.title}</span>
                  {foldMark ? (
                    <span className="border border-rule bg-surface px-1 text-[9px] uppercase text-muted">
                      {hidden ? "Folded" : "Folded · open"}
                    </span>
                  ) : null}
                  {pinned ? <span className="border border-accent/40 bg-accent/10 px-1 text-[9px] text-accent">Pinned</span> : null}
                  {bookmarked ? <span className="border border-accent/40 bg-accent/10 px-1 text-[9px] text-accent">Bookmarked</span> : null}
                  <span className="ml-auto flex items-center gap-1">
                    {onFocusPosition ? (
                      <button
                        type="button"
                        onClick={() => onFocusPosition(entry.position)}
                        className="rounded-sm px-1.5 py-0.5 text-[10px] text-muted hover:bg-surface hover:text-ink"
                      >
                        Focus
                      </button>
                    ) : null}
                    {foldMark && onToggleFold ? (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => onToggleFold(entry.position)}
                        className="rounded-sm px-1.5 py-0.5 text-[10px] text-muted hover:bg-surface hover:text-ink disabled:opacity-50"
                        title="Remove the saved fold mark from this revision"
                      >
                        Unfold mark
                      </button>
                    ) : null}
                    {foldMark ? (
                      <button
                        type="button"
                        onClick={() => toggleLocal(entry.position)}
                        aria-expanded={!hidden}
                        className="inline-flex items-center gap-1 rounded-sm border border-rule px-1.5 py-0.5 text-[10px] text-ink hover:bg-surface"
                      >
                        {hidden ? <ChevronRight className="h-3 w-3" /> : <ChevronDown className="h-3 w-3" />}
                        {hidden ? "Read" : localExpanded ? "Collapse locally" : "Open"}
                      </button>
                    ) : null}
                  </span>
                </header>
                <div className="mt-1 font-mono text-[9px] text-muted">{entry.meta}</div>
                {entry.pair.role ? (
                  <div className="mt-1 flex items-start gap-1.5 border border-rule bg-paper px-2 py-1 text-[10px]">
                    {entry.pair.pairedPositions.length > 0 ? (
                      <>
                        <Link2 className="mt-0.5 h-3 w-3 shrink-0 text-muted" />
                        <span className="text-muted">
                          {entry.pair.role === "call" ? "Tool call" : "Tool result"} paired with{" "}
                          <span className="font-mono text-ink">
                            {entry.pair.pairedPositions.map((position) => `#${position}`).join(", ")}
                          </span>{" "}
                          by call_id <span className="font-mono text-ink">{entry.pair.pairingId}</span>.
                        </span>
                      </>
                    ) : (
                      <>
                        <Unlink className="mt-0.5 h-3 w-3 shrink-0 text-muted" />
                        <span className="text-muted">{entry.pair.hint ?? "No paired call or result found."}</span>
                      </>
                    )}
                  </div>
                ) : null}
                {hidden ? (
                  <p className="mt-1.5 border border-dashed border-rule px-2 py-1 text-[11px] text-muted">
                    Folded: {foldedSummary(entry)}
                  </p>
                ) : (
                  <div className="mt-1.5 whitespace-pre-wrap break-words text-xs leading-relaxed text-ink/90">
                    {entry.body || <span className="text-muted">No readable text body for this item.</span>}
                  </div>
                )}
                {comments.length > 0 ? (
                  <ul className="mt-1.5 space-y-0.5 border-l-2 border-rule pl-2 text-[10px] text-muted">
                    {comments.map((mark, index) => (
                      <li key={`${entry.position}-comment-${index}`}>Comment: {mark.label}</li>
                    ))}
                  </ul>
                ) : null}
              </article>
            );
          })
        )}
      </div>
    </section>
  );
}
