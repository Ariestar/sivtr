"use client";

import Link from "next/link";
import {
  Cloud,
  GitBranch,
  GitFork,
  Info,
  Loader2,
  Redo2,
  RefreshCw,
  Save,
  Share2,
  Undo2,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  STUDIO_DESTINATIONS,
  revisionLabel,
  type StudioDestination,
  type StudioFork,
} from "@/lib/studio";

export type StudioDraftHeaderProps = {
  source: string;
  seedRevision: string | null;
  active: StudioDestination;
  destinationRevisions: Partial<Record<StudioDestination, string>>;
  draftName: string;
  draftRevision: string;
  viewHead: string | null;
  canStep: boolean;
  canFork: boolean;
  busy: boolean;
  actionError: string | null;
  notice: string | null;
  branchResult: StudioFork | null;
  branchesOpen: boolean;
  onToggleBranches: () => void;
  onRefreshViews: () => void;
  onSelectDestination: (destination: StudioDestination) => void;
  onRenameDraft: (name: string) => void;
  onRequestSaveVersion: () => void;
  onHistoryStep: (kind: "undo" | "redo") => void;
  onRequestFork: () => void;
  onDismissError: () => void;
  onDismissNotice: () => void;
  onDismissBranchResult: () => void;
};

function destinationIcon(destination: StudioDestination) {
  if (destination === "branch") return GitBranch;
  if (destination === "cloud") return Cloud;
  return Share2;
}

export function StudioDraftHeader({
  source,
  seedRevision,
  active,
  destinationRevisions,
  draftName,
  draftRevision,
  viewHead,
  canStep,
  canFork,
  busy,
  actionError,
  notice,
  branchResult,
  branchesOpen,
  onToggleBranches,
  onRefreshViews,
  onSelectDestination,
  onRenameDraft,
  onRequestSaveVersion,
  onHistoryStep,
  onRequestFork,
  onDismissError,
  onDismissNotice,
  onDismissBranchResult,
}: StudioDraftHeaderProps) {
  return (
    <section className="border border-rule bg-card">
      <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
        <span className="text-[10px] uppercase tracking-wide text-muted">Source</span>
        <code className="min-w-0 break-all font-mono text-[11px] text-ink">{source}</code>
        <span className="font-mono text-[10px] text-muted">captured revision {revisionLabel(seedRevision)}</span>
        <div className="ml-auto flex flex-wrap items-center gap-1">
          <Button size="sm" variant="outline" onClick={onRefreshViews} disabled={busy}>
            <RefreshCw className="h-3.5 w-3.5" /> Views
          </Button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2 px-3 py-2">
        <div className="flex flex-wrap gap-1" role="tablist" aria-label="Studio destinations">
          {STUDIO_DESTINATIONS.map((destination) => {
            const Icon = destinationIcon(destination.key);
            const revision = destinationRevisions[destination.key];
            const selected = active === destination.key;
            return (
              <button
                key={destination.key}
                type="button"
                role="tab"
                aria-selected={selected}
                title={destination.description}
                onClick={() => onSelectDestination(destination.key)}
                className={`inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-[11px] font-medium transition-colors ${
                  selected
                    ? "border-ink bg-ink text-paper"
                    : "border-rule bg-card text-ink hover:bg-surface"
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {destination.label}
                <span className="font-mono text-[10px] opacity-70">
                  {revision ? revisionLabel(revision) : "—"}
                </span>
              </button>
            );
          })}
        </div>
        <label className="ml-auto flex items-center gap-1.5 text-[10px] text-muted">
          Version name
          <Input
            value={draftName}
            onChange={(event) => onRenameDraft(event.target.value)}
            aria-label="Version name"
            className="h-7 w-52"
          />
        </label>
      </div>

      <div className="flex flex-wrap items-center gap-1 border-t border-rule px-3 py-2">
        <Button size="sm" variant="primary" onClick={onRequestSaveVersion} disabled={busy}>
          <Save className="h-3.5 w-3.5" /> Save version
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={() => onHistoryStep("undo")}
          disabled={busy || !canStep}
          title={canStep ? "Move the saved view head back" : "Save the working revision before undoing"}
        >
          <Undo2 className="h-3.5 w-3.5" /> Undo
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={() => onHistoryStep("redo")}
          disabled={busy || !canStep}
          title={canStep ? "Move the saved view head forward" : "Save the working revision before redoing"}
        >
          <Redo2 className="h-3.5 w-3.5" /> Redo
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={onRequestFork}
          disabled={busy || !canFork}
          title="Create a new local archive session from the active draft revision"
        >
          <GitBranch className="h-3.5 w-3.5" /> Create local branch
        </Button>
        <Button
          size="sm"
          variant={branchesOpen ? "primary" : "outline"}
          onClick={onToggleBranches}
          aria-expanded={branchesOpen}
          aria-controls="studio-branch-board"
          title="Open the multi-parent branch graph, compare branches, merge selected turns and inspect checkpoint links"
        >
          <GitFork className="h-3.5 w-3.5" /> Branch graph
        </Button>
        {busy ? (
          <span className="inline-flex items-center gap-1 text-[10px] text-muted">
            <Loader2 className="h-3 w-3 animate-spin" /> Working…
          </span>
        ) : null}
        <span className="ml-auto font-mono text-[10px] text-muted">
          draft {revisionLabel(draftRevision)} · view head {revisionLabel(viewHead)}
        </span>
      </div>

      <p className="border-t border-rule px-3 py-1.5 text-[10px] text-muted">
        Branch, Cloud, and Share are independent drafts. Switching tabs keeps each draft&apos;s items, revision, and saved
        view head; edits only affect the active draft.
      </p>

      {actionError ? (
        <div role="alert" className="flex items-start gap-2 border-t border-danger/40 bg-danger/5 px-3 py-2 text-[11px] text-danger">
          <Info className="mt-0.5 h-3 w-3 shrink-0" />
          <span className="min-w-0 flex-1 break-words">{actionError}</span>
          <button type="button" aria-label="Dismiss error" onClick={onDismissError} className="shrink-0"><X className="h-3 w-3" /></button>
        </div>
      ) : null}
      {notice ? (
        <div className="flex items-start gap-2 border-t border-rule bg-surface px-3 py-2 text-[11px] text-muted">
          <Info className="mt-0.5 h-3 w-3 shrink-0" />
          <span className="min-w-0 flex-1 break-words">{notice}</span>
          <button type="button" aria-label="Dismiss notice" onClick={onDismissNotice} className="shrink-0"><X className="h-3 w-3" /></button>
        </div>
      ) : null}
      {branchResult ? (
        <div className="flex items-start gap-2 border-t border-rule bg-verified/10 px-3 py-2 text-[11px] text-ink">
          <GitBranch className="mt-0.5 h-3 w-3 shrink-0 text-verified" />
          <span className="min-w-0 flex-1 break-words">
            Local branch session{" "}
            <code className="break-all font-mono text-[10px]">{branchResult.session_id}</code> was created from{" "}
            <span className="font-mono text-[10px]">{revisionLabel(branchResult.revision)}</span>. It was written to the
            local archive; nothing was uploaded, shared, or sent to a provider by this action.
          </span>
          <Link
            href={`/studio?source=${encodeURIComponent(branchResult.session_id)}`}
            className="shrink-0 font-medium text-accent underline underline-offset-2"
          >
            Open branch
          </Link>
          <button type="button" aria-label="Dismiss branch result" onClick={onDismissBranchResult} className="shrink-0"><X className="h-3 w-3" /></button>
        </div>
      ) : null}
    </section>
  );
}
