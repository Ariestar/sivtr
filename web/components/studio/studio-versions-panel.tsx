"use client";

import { RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { PanelLabel } from "@/components/ui/panel";
import {
  revisionLabel,
  type StudioCheckpoint,
  type StudioDiff,
  type StudioHistoryEntry,
  type StudioView,
} from "@/lib/studio";
import { StudioDiffView } from "@/components/studio/studio-diff-view";

export type StudioVersionsPanelProps = {
  views: StudioView[];
  viewsError: string | null;
  history: StudioHistoryEntry[];
  historyName: string | null;
  historyError: string | null;
  checkpoints: StudioCheckpoint[];
  checkpointsError: string | null;
  checkpointName: string;
  onCheckpointNameChange: (value: string) => void;
  onSaveCheckpoint: () => void;
  onRefreshHistory: () => void;
  onRefreshCheckpoints: () => void;
  onLoadView: (view: StudioView) => void;
  onLoadRevision: (entry: StudioHistoryEntry) => void;
  onLoadCheckpoint: (checkpoint: StudioCheckpoint) => void;
  diffResult: {
    left: string;
    right: string;
    changes: StudioDiff["changes"];
  } | null;
  diffStale: boolean;
  canDiff: boolean;
  diffDisabledTitle: string;
  onPreviewDiff: () => void;
  busy: boolean;
};

function historyDetail(entry: StudioHistoryEntry) {
  return Object.entries(entry)
    .filter(([key, value]) => key !== "revision" && value !== null && value !== undefined && value !== "")
    .slice(0, 4)
    .map(([key, value]) => `${key}=${typeof value === "string" ? value : JSON.stringify(value)}`)
    .join(" · ");
}

export function StudioVersionsPanel({
  views,
  viewsError,
  history,
  historyName,
  historyError,
  checkpoints,
  checkpointsError,
  checkpointName,
  onCheckpointNameChange,
  onSaveCheckpoint,
  onRefreshHistory,
  onRefreshCheckpoints,
  onLoadView,
  onLoadRevision,
  onLoadCheckpoint,
  diffResult,
  diffStale,
  canDiff,
  diffDisabledTitle,
  onPreviewDiff,
  busy,
}: StudioVersionsPanelProps) {
  return (
    <div className="space-y-4">
      <h2 className="sr-only">Versions</h2>

      <div className="space-y-2">
        <div className="flex items-center justify-between gap-2">
          <PanelLabel>Saved views</PanelLabel>
        </div>
        {viewsError ? <p role="alert" className="text-[11px] leading-5 text-danger">{viewsError}</p> : null}
        {views.length === 0 ? (
          <p className="text-xs leading-5 text-muted">No saved views yet. Save the active draft to create one.</p>
        ) : (
          <ul className="divide-y divide-rule border-y border-rule">
            {views.map((view) => (
              <li key={view.name} className="flex items-center gap-2 py-2">
                <button
                  type="button"
                  onClick={() => onLoadView(view)}
                  disabled={busy}
                  className="min-w-0 flex-1 text-left disabled:opacity-50"
                  title={`Load ${view.name} into the active draft`}
                >
                  <span className="block truncate text-xs font-medium text-ink">{view.name}</span>
                  <span className="block font-mono text-[11px] text-muted">{revisionLabel(view.revision)}</span>
                </button>
                <Button size="sm" variant="outline" className="h-7" onClick={() => onLoadView(view)} disabled={busy}>
                  Load
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="space-y-2 border-t border-rule pt-3">
        <div className="flex flex-wrap items-center gap-2">
          <PanelLabel>History</PanelLabel>
          {historyName ? <span className="min-w-0 truncate font-mono text-[11px] text-muted">{historyName}</span> : null}
          <Button size="sm" variant="ghost" className="ml-auto h-7" onClick={onRefreshHistory} disabled={busy}>
            <RefreshCw className="h-3 w-3" aria-hidden="true" /> History
          </Button>
        </div>
        {historyError ? <p role="alert" className="text-[11px] leading-5 text-danger">{historyError}</p> : null}
        {history.length === 0 ? (
          <p className="text-xs leading-5 text-muted">Save a named view or load one to see its revisions.</p>
        ) : (
          <ul className="divide-y divide-rule border-y border-rule">
            {history.map((entry, index) => {
              const detail = historyDetail(entry);
              return (
                <li key={`${entry.revision}-${index}`}>
                  <button
                    type="button"
                    onClick={() => onLoadRevision(entry)}
                    disabled={busy}
                    className="block w-full px-2 py-2 text-left hover:bg-surface focus-visible:bg-surface focus-visible:outline-none disabled:opacity-50"
                  >
                    <span className="block font-mono text-[11px] tabular text-ink">{revisionLabel(entry.revision)}</span>
                    {detail ? <span className="block truncate font-mono text-[11px] text-muted">{detail}</span> : null}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        <p className="text-[11px] leading-5 text-muted">
          Loading a historical revision produces an unsaved draft. Save under a new name to fork instead of moving the
          existing view head.
        </p>
      </div>

      <div className="space-y-2 border-t border-rule pt-3">
        <div className="flex items-center gap-2">
          <PanelLabel>Checkpoints</PanelLabel>
          <Button size="sm" variant="ghost" className="ml-auto h-7" onClick={onRefreshCheckpoints} disabled={busy}>
            <RefreshCw className="h-3 w-3" aria-hidden="true" /> Refresh
          </Button>
        </div>
        {checkpointsError ? <p role="alert" className="text-[11px] leading-5 text-danger">{checkpointsError}</p> : null}
        <form
          className="flex gap-1.5"
          onSubmit={(event) => {
            event.preventDefault();
            onSaveCheckpoint();
          }}
        >
          <Input
            value={checkpointName}
            onChange={(event) => onCheckpointNameChange(event.target.value)}
            placeholder="Checkpoint name"
            aria-label="Checkpoint name"
            maxLength={256}
          />
          <Button type="submit" variant="outline" disabled={busy || !checkpointName.trim()}>
            Save
          </Button>
        </form>
        {checkpoints.length === 0 ? (
          <p className="text-xs leading-5 text-muted">No checkpoints yet. Save one to pin the working revision.</p>
        ) : (
          <ul className="divide-y divide-rule border-y border-rule">
            {checkpoints.map((checkpoint) => (
              <li key={checkpoint.name} className="flex items-center gap-2 py-2">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-xs font-medium text-ink">{checkpoint.name}</span>
                  <span className="block font-mono text-[11px] text-muted">{revisionLabel(checkpoint.revision)}</span>
                </span>
                <Button size="sm" variant="outline" className="h-7" onClick={() => onLoadCheckpoint(checkpoint)} disabled={busy}>
                  Load
                </Button>
              </li>
            ))}
          </ul>
        )}
        <p className="text-[11px] leading-5 text-muted">
          Checkpoints pin a revision. Loading one produces an unsaved draft and never moves a view head.
        </p>
      </div>

      <div className="space-y-2 border-t border-rule pt-3">
        <div className="flex flex-wrap items-center gap-2">
          <PanelLabel>Diff</PanelLabel>
          <Button
            variant="outline"
            className="ml-auto"
            onClick={onPreviewDiff}
            disabled={busy || !canDiff}
            title={diffDisabledTitle}
          >
            Diff vs saved head
          </Button>
        </div>
        {diffResult ? (
          <StudioDiffView
            left={diffResult.left}
            right={diffResult.right}
            changes={diffResult.changes}
            stale={diffStale}
          />
        ) : null}
      </div>
    </div>
  );
}
