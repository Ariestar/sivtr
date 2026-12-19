"use client";

import { History, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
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
    <section className="border border-rule bg-card">
      <div className="flex h-10 items-center gap-2 border-b border-rule px-3">
        <History className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Versions</h2>
        <Button size="sm" variant="ghost" className="ml-auto" onClick={onRefreshHistory} disabled={busy}>
          <RefreshCw className="h-3 w-3" /> History
        </Button>
      </div>
      <div className="p-3">
        <div className="text-[10px] font-medium text-muted">Saved views</div>
        {viewsError ? <p role="alert" className="mt-1 text-[10px] text-danger">{viewsError}</p> : null}
        {views.length === 0 ? (
          <p className="mt-1 text-[10px] text-muted">No saved views yet. Save the active draft to create one.</p>
        ) : (
          <ul className="mt-1 divide-y divide-rule border border-rule">
            {views.map((view) => (
              <li key={view.name} className="flex items-center gap-2 px-2 py-1.5">
                <button
                  type="button"
                  onClick={() => onLoadView(view)}
                  disabled={busy}
                  className="min-w-0 flex-1 text-left"
                  title={`Load ${view.name} into the active draft`}
                >
                  <span className="block truncate text-[10px] font-medium">{view.name}</span>
                  <span className="block font-mono text-[9px] text-muted">{revisionLabel(view.revision)}</span>
                </button>
                <Button size="sm" variant="outline" onClick={() => onLoadView(view)} disabled={busy}>Load</Button>
              </li>
            ))}
          </ul>
        )}

        <div className="mt-3 text-[10px] font-medium text-muted">
          History{historyName ? ` · ${historyName}` : ""}
        </div>
        {historyError ? <p role="alert" className="mt-1 text-[10px] text-danger">{historyError}</p> : null}
        {history.length === 0 ? (
          <p className="mt-1 text-[10px] text-muted">Save a named view or load one to see its revisions.</p>
        ) : (
          <ul className="mt-1 divide-y divide-rule border border-rule">
            {history.map((entry, index) => {
              const detail = historyDetail(entry);
              return (
                <li key={`${entry.revision}-${index}`}>
                  <button
                    type="button"
                    onClick={() => onLoadRevision(entry)}
                    disabled={busy}
                    className="block w-full px-2 py-1.5 text-left hover:bg-surface"
                  >
                    <span className="block font-mono text-[10px]">{revisionLabel(entry.revision)}</span>
                    {detail ? <span className="block truncate font-mono text-[9px] text-muted">{detail}</span> : null}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        <p className="mt-2 text-[10px] text-muted">
          Loading a historical revision produces an unsaved draft. Save under a new name to fork instead of moving
          the existing view head.
        </p>

        <div className="mt-3 flex items-center gap-1">
          <div className="text-[10px] font-medium text-muted">Checkpoints</div>
          <Button size="sm" variant="ghost" className="ml-auto" onClick={onRefreshCheckpoints} disabled={busy}>
            <RefreshCw className="h-3 w-3" /> Refresh
          </Button>
        </div>
        {checkpointsError ? <p role="alert" className="mt-1 text-[10px] text-danger">{checkpointsError}</p> : null}
        <form
          className="mt-1 flex gap-1"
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
            className="h-7"
          />
          <Button type="submit" size="sm" variant="outline" disabled={busy || !checkpointName.trim()}>
            Save
          </Button>
        </form>
        {checkpoints.length === 0 ? (
          <p className="mt-1 text-[10px] text-muted">No checkpoints yet. Save one to pin the working revision.</p>
        ) : (
          <ul className="mt-1 divide-y divide-rule border border-rule">
            {checkpoints.map((checkpoint) => (
              <li key={checkpoint.name} className="flex items-center gap-2 px-2 py-1.5">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[10px] font-medium">{checkpoint.name}</span>
                  <span className="block font-mono text-[9px] text-muted">{revisionLabel(checkpoint.revision)}</span>
                </span>
                <Button size="sm" variant="outline" onClick={() => onLoadCheckpoint(checkpoint)} disabled={busy}>
                  Load
                </Button>
              </li>
            ))}
          </ul>
        )}
        <p className="mt-1 text-[10px] text-muted">
          Checkpoints pin a revision. Loading one produces an unsaved draft and never moves a view head.
        </p>

        <div className="mt-3 flex flex-wrap items-center gap-1">
          <div className="text-[10px] font-medium text-muted">Diff</div>
          <Button
            size="sm"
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
    </section>
  );
}
