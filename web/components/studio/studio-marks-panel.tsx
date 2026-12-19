"use client";

import { Bookmark, Layers, MessageSquare, Pin } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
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
    <section className="border border-rule bg-card">
      <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
        <Pin className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Marks</h2>
        <span className="ml-auto font-mono text-[10px] text-muted">{marks.length} mark(s)</span>
      </div>
      <div className="space-y-2 p-3">
        {marksError ? <p role="alert" className="text-[10px] text-danger">{marksError}</p> : null}
        {!hasFocusedItem ? (
          <p className="text-[10px] text-muted">Focus an item to pin, bookmark, fold, or comment on it.</p>
        ) : (
          <div className="space-y-1.5">
            <div className="text-[10px] font-medium">Item #{focusPosition}</div>
            <div className="flex flex-wrap gap-1">
              {STUDIO_MARKS.filter((mark) => mark.kind !== "comment").map((mark) => {
                const activeMark = focusedMarks.some((entry) => entry.kind === mark.kind);
                return (
                  <Button
                    key={mark.kind}
                    size="sm"
                    variant={activeMark ? "primary" : "outline"}
                    aria-pressed={activeMark}
                    onClick={() => onToggleMark(mark.kind)}
                    disabled={busy}
                    title={activeMark ? `Remove ${mark.label.toLowerCase()}` : mark.description}
                  >
                    {mark.kind === "pin" ? (
                      <Pin className="h-3.5 w-3.5" />
                    ) : mark.kind === "bookmark" ? (
                      <Bookmark className="h-3.5 w-3.5" />
                    ) : (
                      <Layers className="h-3.5 w-3.5" />
                    )}
                    {mark.label}
                  </Button>
                );
              })}
            </div>
            <p className="text-[10px] text-muted">Fold marks collapse the item in the folded reading view; they never exclude it.</p>
            <form
              className="space-y-1"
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
                className="h-7"
              />
              <div className="flex flex-wrap items-center gap-1">
                <Button type="submit" size="sm" variant="outline" disabled={busy || !commentDraft.trim()}>
                  <MessageSquare className="h-3.5 w-3.5" /> Add comment
                </Button>
                {focusedMarks.some((mark) => mark.kind === "comment") ? (
                  <Button type="button" size="sm" variant="ghost" onClick={onRemoveComment} disabled={busy}>
                    Remove comment
                  </Button>
                ) : null}
              </div>
              {currentComment ? (
                <p className="break-words text-[10px] text-muted">Current: {currentComment}</p>
              ) : null}
            </form>
          </div>
        )}

        <div className="text-[10px] font-medium text-muted">Annotations on this revision</div>
        {marks.length === 0 ? (
          <p className="text-[10px] text-muted">No marks on revision {revisionLabel(revision)}.</p>
        ) : (
          <ul className="divide-y divide-rule border border-rule">
            {marks.map((mark, index) => (
              <li key={`${mark.index}-${mark.kind}-${index}`}>
                <button
                  type="button"
                  onClick={() => onFocusMark(mark.index)}
                  disabled={busy}
                  className="block w-full px-2 py-1 text-left hover:bg-surface"
                >
                  <span className="block text-[10px]">{markKindLabel(mark.kind)} on #{mark.index}</span>
                  {mark.label ? <span className="block truncate text-[9px] text-muted">{mark.label}</span> : null}
                </button>
              </li>
            ))}
          </ul>
        )}
        <Button
          size="sm"
          variant="outline"
          onClick={onKeepPinned}
          disabled={busy || pinnedMarks.length === 0}
          title="Create an unsaved revision that keeps only pinned items"
        >
          New revision from pinned items
        </Button>
        <p className="text-[10px] text-muted">
          Marks belong to revision {revisionLabel(revision)}. Editing produces a new revision, so marks do not follow
          edits; the captured source is never modified.
        </p>
      </div>
    </section>
  );
}
