"use client";

import { Bookmark, Layers, MessageSquare, Pin } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { PanelLabel } from "@/components/ui/panel";
import {
  STUDIO_MARKS,
  markKindLabel,
  revisionLabel,
  type StudioMark,
  type StudioMarkKind,
} from "@/lib/studio";

export type StudioMarksPanelProps = {
  marks: StudioMark[];
  marksError: string | null;
  hasFocusedItem: boolean;
  focusPosition: number;
  focusedMarks: StudioMark[];
  pinnedMarks: StudioMark[];
  commentDraft: string;
  revision: string;
  busy: boolean;
  onCommentDraftChange: (value: string) => void;
  onToggleMark: (kind: StudioMarkKind) => void;
  onAddComment: () => void;
  onRemoveComment: () => void;
  onFocusMark: (position: number) => void;
  onKeepPinned: () => void;
};

export function StudioMarksPanel({
  marks,
  marksError,
  hasFocusedItem,
  focusPosition,
  focusedMarks,
  pinnedMarks,
  commentDraft,
  revision,
  busy,
  onCommentDraftChange,
  onToggleMark,
  onAddComment,
  onRemoveComment,
  onFocusMark,
  onKeepPinned,
}: StudioMarksPanelProps) {
  const currentComment = focusedMarks.find((mark) => mark.kind === "comment")?.label;
  return (
    <div className="space-y-4">
      <h2 className="sr-only">Marks</h2>
      <div className="flex items-center justify-between gap-2">
        <PanelLabel>Annotations</PanelLabel>
        <span className="font-mono text-[11px] tabular text-muted">{marks.length} mark(s)</span>
      </div>
      {marksError ? <p role="alert" className="text-[11px] leading-5 text-danger">{marksError}</p> : null}
      {!hasFocusedItem ? (
        <p className="text-xs leading-5 text-muted">Focus an item to pin, bookmark, fold, or comment on it.</p>
      ) : (
        <div className="space-y-2.5">
          <div className="text-[13px] font-semibold text-ink">Item #{focusPosition}</div>
          <div className="flex flex-wrap gap-1.5">
            {STUDIO_MARKS.filter((mark) => mark.kind !== "comment").map((mark) => {
              const activeMark = focusedMarks.some((entry) => entry.kind === mark.kind);
              return (
                <Button
                  key={mark.kind}
                  variant="outline"
                  className={activeMark ? "border-ink bg-surface text-ink" : undefined}
                  aria-pressed={activeMark}
                  onClick={() => onToggleMark(mark.kind)}
                  disabled={busy}
                  title={activeMark ? `Remove ${mark.label.toLowerCase()}` : mark.description}
                >
                  {mark.kind === "pin" ? (
                    <Pin className="h-3.5 w-3.5" aria-hidden="true" />
                  ) : mark.kind === "bookmark" ? (
                    <Bookmark className="h-3.5 w-3.5" aria-hidden="true" />
                  ) : (
                    <Layers className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                  {mark.label}
                </Button>
              );
            })}
          </div>
          <p className="text-[11px] leading-5 text-muted">
            Fold marks collapse the item in the folded reading view; they never exclude it.
          </p>
          <form
            className="space-y-2"
            onSubmit={(event) => {
              event.preventDefault();
              onAddComment();
            }}
          >
            <Input
              value={commentDraft}
              onChange={(event) => onCommentDraftChange(event.target.value)}
              aria-label="Comment for the focused item"
              placeholder="Local comment"
              maxLength={2_000}
            />
            <div className="flex flex-wrap items-center gap-1.5">
              <Button type="submit" variant="outline" disabled={busy || !commentDraft.trim()}>
                <MessageSquare className="h-3.5 w-3.5" aria-hidden="true" /> Add comment
              </Button>
              {focusedMarks.some((mark) => mark.kind === "comment") ? (
                <Button type="button" variant="ghost" onClick={onRemoveComment} disabled={busy}>
                  Remove comment
                </Button>
              ) : null}
            </div>
            {currentComment ? (
              <p className="break-words text-[11px] leading-5 text-muted">Current: {currentComment}</p>
            ) : null}
          </form>
        </div>
      )}

      <div className="space-y-2 border-t border-rule pt-3">
        <PanelLabel>Annotations on this revision</PanelLabel>
        {marks.length === 0 ? (
          <p className="text-xs leading-5 text-muted">No marks on revision {revisionLabel(revision)}.</p>
        ) : (
          <ul className="divide-y divide-rule border-y border-rule">
            {marks.map((mark, index) => (
              <li key={`${mark.index}-${mark.kind}-${index}`}>
                <button
                  type="button"
                  onClick={() => onFocusMark(mark.index)}
                  disabled={busy}
                  className="block w-full px-2 py-2 text-left hover:bg-surface focus-visible:bg-surface focus-visible:outline-none disabled:opacity-50"
                >
                  <span className="block text-xs text-ink">{markKindLabel(mark.kind)} on #{mark.index}</span>
                  {mark.label ? <span className="block truncate font-mono text-[11px] text-muted">{mark.label}</span> : null}
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="space-y-2 border-t border-rule pt-3">
        <Button
          variant="outline"
          onClick={onKeepPinned}
          disabled={busy || pinnedMarks.length === 0}
          title="Create an unsaved revision that keeps only pinned items"
        >
          New revision from pinned items
        </Button>
        <p className="text-[11px] leading-5 text-muted">
          Marks belong to revision {revisionLabel(revision)}. Editing produces a new revision, so marks do not follow
          edits; the captured source is never modified.
        </p>
      </div>
    </div>
  );
}
