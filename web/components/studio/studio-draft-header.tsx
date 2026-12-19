"use client";

import Link from "next/link";
import {
  ArrowLeft,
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
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Panel, PanelHeader, PanelLabel } from "@/components/ui/panel";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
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

const INDEPENDENT_DRAFTS_HELP =
  "Branch, Cloud, and Share are independent drafts. Switching tabs keeps each draft's items, revision, and saved view head; edits only affect the active draft.";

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
    <Panel>
      <PanelHeader
        actions={
          <Button size="sm" variant="outline" onClick={onRefreshViews} disabled={busy}>
            <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" /> Views
          </Button>
        }
      >
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Link
            href={`/sessions/${encodeURIComponent(source)}`}
            aria-label="Back to session"
            title="Back to session"
            className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted hover:bg-surface hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
          >
            <ArrowLeft className="h-4 w-4" aria-hidden="true" />
          </Link>
          <PanelLabel className="hidden sm:inline">Source</PanelLabel>
          <code className="min-w-0 truncate font-mono text-[11px] text-ink" title={source}>
            {source || "—"}
          </code>
          <span className="hidden shrink-0 font-mono text-[11px] tabular text-muted sm:inline">
            Captured {revisionLabel(seedRevision)}
          </span>
        </div>
      </PanelHeader>

      <Tabs value={active} onValueChange={(value) => onSelectDestination(value as StudioDestination)}>
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-rule px-4">
          <TabsList aria-label="Studio destinations" className="flex border-b-0">
            {STUDIO_DESTINATIONS.map((destination) => {
              const Icon = destinationIcon(destination.key);
              return (
                <TabsTrigger
                  key={destination.key}
                  value={destination.key}
                  title={destination.description}
                  className="h-10 gap-1.5 border-r-0 border-b-2 border-b-transparent px-3 py-0 hover:bg-transparent"
                >
                  <Icon className="h-3.5 w-3.5" aria-hidden="true" />
                  {destination.label}
                </TabsTrigger>
              );
            })}
          </TabsList>
          <span
            className="inline-flex min-w-0 items-center gap-1.5 text-[11px] text-muted"
            title={INDEPENDENT_DRAFTS_HELP}
          >
            <Info className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate">Independent drafts — edits affect the active destination only</span>
          </span>
        </div>
        {STUDIO_DESTINATIONS.map((destination) => (
          <TabsContent key={destination.key} value={destination.key} forceMount className="hidden" />
        ))}
      </Tabs>

      <div className="flex flex-wrap items-center gap-1.5 px-4 py-2">
        <label className="flex items-center gap-1.5 text-[11px] text-muted">
          <span className="hidden sm:inline">Version</span>
          <Input
            value={draftName}
            onChange={(event) => onRenameDraft(event.target.value)}
            aria-label="Version name"
            className="h-7 w-44 text-xs sm:w-56"
          />
        </label>
        <Button size="sm" variant="primary" onClick={onRequestSaveVersion} disabled={busy}>
          <Save className="h-3.5 w-3.5" aria-hidden="true" /> Save version
        </Button>
        <span className="mx-0.5 h-4 w-px bg-rule" aria-hidden="true" />
        <Button
          size="sm"
          variant="outline"
          onClick={() => onHistoryStep("undo")}
          disabled={busy || !canStep}
          title={canStep ? "Move the saved view head back" : "Save the working revision before undoing"}
        >
          <Undo2 className="h-3.5 w-3.5" aria-hidden="true" /> Undo
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={() => onHistoryStep("redo")}
          disabled={busy || !canStep}
          title={canStep ? "Move the saved view head forward" : "Save the working revision before redoing"}
        >
          <Redo2 className="h-3.5 w-3.5" aria-hidden="true" /> Redo
        </Button>
        <span className="mx-0.5 h-4 w-px bg-rule" aria-hidden="true" />
        <Button
          size="sm"
          variant="outline"
          onClick={onRequestFork}
          disabled={busy || !canFork}
          title="Create a new local archive session from the active draft revision"
        >
          <GitBranch className="h-3.5 w-3.5" aria-hidden="true" /> Create local branch
        </Button>
        <Button
          size="sm"
          variant="outline"
          className={branchesOpen ? "border-ink bg-surface" : undefined}
          onClick={onToggleBranches}
          aria-expanded={branchesOpen}
          aria-controls="studio-branch-board"
          title="Open the multi-parent branch graph, compare branches, merge selected turns and inspect checkpoint links"
        >
          <GitFork className="h-3.5 w-3.5" aria-hidden="true" /> Branch graph
        </Button>
        {busy ? (
          <span className="inline-flex items-center gap-1 text-[11px] text-muted" role="status">
            <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" /> Working…
          </span>
        ) : null}
        <span className="ml-auto font-mono text-[11px] tabular text-muted">
          Draft {revisionLabel(draftRevision)} · Head {revisionLabel(viewHead)}
        </span>
      </div>

      {actionError ? (
        <div
          role="alert"
          className="flex items-start gap-2 border-t border-rule bg-danger/5 px-4 py-2 text-[11px] leading-5 text-danger"
        >
          <Badge variant="danger" className="mt-0.5">Error</Badge>
          <span className="min-w-0 flex-1 break-words">{actionError}</span>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="-my-0.5 h-6 w-6 px-0 text-danger hover:bg-danger/10"
            aria-label="Dismiss error"
            onClick={onDismissError}
          >
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </Button>
        </div>
      ) : null}
      {notice ? (
        <div className="flex items-start gap-2 border-t border-rule bg-surface/50 px-4 py-2 text-[11px] leading-5 text-muted">
          <Info className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span className="min-w-0 flex-1 break-words">{notice}</span>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="-my-0.5 h-6 w-6 px-0"
            aria-label="Dismiss notice"
            onClick={onDismissNotice}
          >
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </Button>
        </div>
      ) : null}
      {branchResult ? (
        <div className="flex flex-wrap items-start gap-2 border-t border-rule bg-verified/5 px-4 py-2 text-[11px] leading-5 text-ink">
          <Badge variant="verified" className="mt-0.5">Local branch</Badge>
          <span className="min-w-0 flex-1 break-words">
            Local branch session{" "}
            <code className="break-all font-mono text-[11px]">{branchResult.session_id}</code> was created from{" "}
            <span className="font-mono text-[11px]">{revisionLabel(branchResult.revision)}</span>. It was written to the
            local archive; nothing was uploaded, shared, or sent to a provider by this action.
          </span>
          <Link
            href={`/studio?source=${encodeURIComponent(branchResult.session_id)}`}
            className="shrink-0 font-medium text-accent underline underline-offset-2"
          >
            Open branch
          </Link>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="-my-0.5 h-6 w-6 px-0"
            aria-label="Dismiss branch result"
            onClick={onDismissBranchResult}
          >
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </Button>
        </div>
      ) : null}
    </Panel>
  );
}
